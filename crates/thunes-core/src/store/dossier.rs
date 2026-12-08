//! Assembles the « Dossier pour mes proches » (file for my loved ones) from the vault.

use std::collections::HashMap;

use chrono::NaiveDate;

use super::Store;
use super::documents::DocumentInfo;
use crate::dossier::{
    AccountLine, ContractLine, DocRef, DonationLine, Dossier, DossierInput, LoanLine, Missing,
    PersonLine, PropertyLine, SealedDoc, kind_label,
};
use crate::error::{Error, Result};
use crate::model::AccountKind;
use crate::people::{Owner, Person, Relation, Right};
use crate::realestate::Usage;

const KEY: &str = "dossier";
/// Beyond this, remind the user to regenerate the file for their loved ones.
const STALE_DAYS: i64 = 365;

pub(super) fn relation_label(r: Relation) -> &'static str {
    match r {
        Relation::Moi => "Moi",
        Relation::Conjoint => "Conjoint(e)",
        Relation::Enfant => "Enfant",
        Relation::Parent => "Parent",
        Relation::FrereSoeur => "Frère ou sœur",
        Relation::PetitEnfant => "Petit-enfant",
        Relation::NeveuNiece => "Neveu ou nièce",
        Relation::Autre => "Autre",
    }
}

pub(super) fn usage_label(u: Usage) -> &'static str {
    match u.as_str() {
        "residence_principale" => "Résidence principale",
        "residence_secondaire" => "Résidence secondaire",
        "locatif" => "Bien loué",
        "occupe_par_un_proche" => "Occupé par un proche",
        _ => "Bien",
    }
}

fn donation_label(kind: &str) -> &'static str {
    match kind {
        "donation_partage" => "Donation-partage",
        "donation_simple" => "Donation",
        "don_manuel" => "Don manuel",
        "don_familial_argent" => "Don familial d'argent",
        "don_logement" => "Don pour un logement",
        "present_usage" => "Présent d'usage",
        _ => "Donation",
    }
}

pub(super) fn right_suffix(r: Right) -> &'static str {
    match r {
        Right::PleinePropriete => "",
        Right::Usufruit => " en usufruit",
        Right::NuePropriete => " en nue-propriété",
    }
}

fn pct(bp: u32) -> String {
    let p = bp as f64 / 100.0;
    if (p - p.round()).abs() < 0.005 {
        format!("{} %", p.round() as i64)
    } else {
        format!("{p:.2} %").replace('.', ",")
    }
}

pub(super) fn owners_text(owners: &[Owner], names: &HashMap<i64, String>) -> String {
    let parts: Vec<String> = owners
        .iter()
        .map(|o| {
            format!(
                "{} {}{}",
                names
                    .get(&o.person_id)
                    .cloned()
                    .unwrap_or_else(|| "?".into()),
                pct(o.share_bp),
                right_suffix(o.right)
            )
        })
        .collect();
    let total: u32 = owners
        .iter()
        .filter(|o| o.right != Right::Usufruit)
        .map(|o| o.share_bp)
        .sum();
    let mut s = parts.join(", ");
    if total < 10_000
        && !owners.is_empty()
        && owners.iter().all(|o| o.right == Right::PleinePropriete)
    {
        s.push_str(&format!(" (reste {} à un tiers)", pct(10_000 - total)));
    }
    s
}

fn doc_ref(d: &DocumentInfo) -> DocRef {
    DocRef {
        id: d.id,
        title: d.title.clone(),
        kind: d.kind.label().into(),
        file_name: d.file_name.clone(),
        size: d.size,
    }
}

impl Store {
    pub fn dossier_input(&self) -> Result<DossierInput> {
        Ok(self
            .get_setting(KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    pub fn save_dossier_input(&self, input: &DossierInput) -> Result<DossierInput> {
        // The date of the last encrypted file is only set by `seal_dossier`.
        let mut clean = input.clone().cleaned();
        clean.sealed_on = self.dossier_input()?.sealed_on;
        let json = serde_json::to_string(&clean).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(KEY, &json)?;
        Ok(clean)
    }

    /// The file as the loved ones will read it, with what it is missing.
    pub fn dossier(&self, today: NaiveDate) -> Result<Dossier> {
        let input = self.dossier_input()?;
        let persons: Vec<Person> = self.list_persons()?;
        let names: HashMap<i64, String> = persons.iter().map(|p| (p.id, p.name.clone())).collect();
        let me = self.me()?;
        let ownership = self.ownership()?;
        let meta = self.finance_profile()?.accounts;
        let docs: Vec<DocumentInfo> = self
            .list_documents()?
            .into_iter()
            .filter(|d| d.in_dossier)
            .collect();
        let mut by_account: HashMap<i64, Vec<DocRef>> = HashMap::new();
        let mut personal = Vec::new();
        for d in &docs {
            match d.account_id {
                Some(a) => by_account.entry(a).or_default().push(doc_ref(d)),
                None => personal.push(doc_ref(d)),
            }
        }
        let contracts_by_account: HashMap<i64, crate::life_insurance::Contract> = self
            .life_contracts()?
            .into_iter()
            .map(|c| (c.account_id, c))
            .collect();
        let properties: HashMap<i64, crate::realestate::Property> = self
            .list_properties()?
            .into_iter()
            .map(|p| (p.account_id, p))
            .collect();

        let mut accounts = Vec::new();
        let mut contracts = Vec::new();
        let mut props = Vec::new();
        let mut debts = Vec::new();
        let mut missing = Vec::new();
        for a in self.list_accounts()?.into_iter().filter(|a| !a.archived) {
            let latest = self.latest_value(a.id)?;
            let owners = owners_text(&ownership.owners_of(a.id), &names);
            let documents = by_account.remove(&a.id).unwrap_or_default();
            match a.kind {
                AccountKind::AssuranceVie | AccountKind::Per => {
                    let c = contracts_by_account.get(&a.id);
                    let insured_id = c.map(|c| c.insured_id).unwrap_or(me);
                    let mut insured = names.get(&insured_id).cloned().unwrap_or_default();
                    if let Some(co) = c.and_then(|c| c.co_insured_id) {
                        insured.push_str(&format!(
                            " et {}",
                            names.get(&co).cloned().unwrap_or_default()
                        ));
                        if c.map(|c| c.unwind) == Some(crate::life_insurance::Unwind::SecondDeces) {
                            insured.push_str(" (versé au second décès)");
                        }
                    }
                    let mut lines = Vec::new();
                    if let Some(c) = c {
                        let mut ranks: Vec<u8> = c.beneficiaries.iter().map(|b| b.rank).collect();
                        ranks.sort();
                        ranks.dedup();
                        for (i, r) in ranks.iter().enumerate() {
                            let who: Vec<String> = c
                                .beneficiaries
                                .iter()
                                .filter(|b| b.rank == *r)
                                .map(|b| {
                                    let n = b
                                        .person_id
                                        .and_then(|p| names.get(&p).cloned())
                                        .unwrap_or_else(|| b.label.clone());
                                    format!("{n} ({}{})", pct(b.share_bp), right_suffix(b.right))
                                })
                                .collect();
                            let prefix = if i == 0 {
                                "1. ".to_string()
                            } else {
                                "À défaut : ".to_string()
                            };
                            lines.push(format!("{prefix}{}", who.join(", ")));
                        }
                    }
                    if lines.is_empty() && c.is_none_or(|c| c.clause_text.trim().is_empty()) {
                        missing.push(Missing {
                            text: format!("Indique les bénéficiaires de « {} » : c'est la première question que tes proches se poseront.", a.name),
                            action: format!("clause:{}", a.id),
                        });
                    }
                    contracts.push(ContractLine {
                        account_id: a.id,
                        name: a.name.clone(),
                        insurer: a.institution.clone(),
                        kind: kind_label(a.kind).into(),
                        value_cents: latest.map(|l| l.1),
                        value_date: latest.map(|l| l.0),
                        insured,
                        beneficiaries: lines,
                        clause_text: c.map(|c| c.clause_text.clone()).unwrap_or_default(),
                        reviewed_on: c.and_then(|c| c.reviewed_on),
                        documents,
                    });
                }
                AccountKind::Immobilier => {
                    let p = properties.get(&a.id);
                    let loans = p
                        .map(|p| {
                            p.loans
                                .iter()
                                .filter(|l| l.remaining_cents(today) > 0)
                                .map(|l| LoanLine {
                                    label: if l.label.trim().is_empty() {
                                        "Prêt".into()
                                    } else {
                                        l.label.clone()
                                    },
                                    remaining_cents: l.remaining_cents(today),
                                    end_date: l.end_date(),
                                    insurance: match &l.insurance {
                                        None => "non indiquée".into(),
                                        Some(i) if i.borrowers.is_empty() => format!(
                                            "{} 100 %",
                                            names.get(&me).cloned().unwrap_or_default()
                                        ),
                                        Some(i) => i
                                            .borrowers
                                            .iter()
                                            .map(|b| {
                                                let n = b
                                                    .person_id
                                                    .and_then(|p| names.get(&p).cloned())
                                                    .unwrap_or_else(|| "co-emprunteur".into());
                                                format!("{n} {} %", b.quota_pct.round() as i64)
                                            })
                                            .collect::<Vec<_>>()
                                            .join(", "),
                                    },
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    props.push(PropertyLine {
                        account_id: a.id,
                        name: a.name.clone(),
                        address: p.map(|p| p.address.clone()).unwrap_or_default(),
                        usage: p.map(|p| usage_label(p.usage)).unwrap_or("Bien").into(),
                        value_cents: latest.map(|l| l.1),
                        value_date: latest.map(|l| l.0),
                        owners,
                        loans,
                        documents,
                    });
                }
                kind => {
                    let line = AccountLine {
                        id: a.id,
                        name: a.name.clone(),
                        institution: a.institution.clone(),
                        kind: kind_label(kind).into(),
                        value_cents: latest.map(|l| l.1),
                        value_date: latest.map(|l| l.0),
                        owners,
                        opened_on: meta.get(&a.id).and_then(|m| m.opened_on),
                        automatic: a.link_id.is_some(),
                        documents,
                    };
                    if kind == AccountKind::Credit {
                        debts.push(line)
                    } else {
                        accounts.push(line)
                    }
                }
            }
        }
        accounts.sort_by(|a, b| {
            a.institution
                .to_lowercase()
                .cmp(&b.institution.to_lowercase())
                .then(a.name.cmp(&b.name))
        });
        // Documents of an archived account: with the personal papers, so nothing is lost.
        for (_, d) in by_account {
            personal.extend(d);
        }

        let donations = self
            .list_donations()?
            .into_iter()
            .map(|g| DonationLine {
                date: g.date,
                donor: names.get(&g.donor_id).cloned().unwrap_or_default(),
                donee: names.get(&g.donee_id).cloned().unwrap_or_default(),
                kind: donation_label(g.kind.as_str()).into(),
                value_cents: g.value_cents,
            })
            .collect();

        let couple = self.couple_union()?.map(|u| {
            match u.as_str() {
                "marie_communaute" => "Mariés sous le régime de la communauté",
                "marie_separation" => "Mariés sous séparation de biens",
                "pacse" => "Pacsés",
                _ => "En concubinage (sans mariage ni PACS)",
            }
            .to_string()
        });

        let owner_name = names.get(&me).cloned().unwrap_or_default();
        let persons_lines = persons
            .iter()
            .filter(|p| !p.archived && p.id != me && p.death_date.is_none())
            .map(|p| PersonLine {
                name: p.name.clone(),
                relation: relation_label(p.relation).into(),
                birth_date: p.birth_date,
            })
            .collect();

        // What is missing, from most to least useful.
        use crate::dossier::ContactRole;
        if !input
            .contacts
            .iter()
            .any(|c| c.role == ContactRole::Notaire)
        {
            missing.push(Missing {
                text: "Ajoute le notaire de la famille, s'il y en a un.".into(),
                action: "contacts".into(),
            });
        }
        if input.wishes.will.trim().is_empty() {
            missing.push(Missing {
                text: "Dis si tu as un testament, et où se trouve l'original.".into(),
                action: "wishes:will".into(),
            });
        }
        if input.wishes.originals.trim().is_empty() {
            missing.push(Missing {
                text: "Indique où sont rangés les papiers originaux (actes, livret de famille…)."
                    .into(),
                action: "wishes:originals".into(),
            });
        }
        if docs.is_empty() {
            missing.push(Missing {
                text: "Joins les documents importants : contrats, actes, offres de prêt.".into(),
                action: "documents".into(),
            });
        }
        match input.sealed_on {
            None => missing.push(Missing { text: "Crée le fichier chiffré et confie-le à tes proches, avec son mot de passe à part.".into(), action: "seal".into() }),
            Some(d) if (today - d).num_days() > STALE_DAYS => missing.push(Missing {
                text: format!("Le fichier remis à tes proches date du {} : refais-le pour qu'il soit à jour.", crate::dossier::date_fr(d)),
                action: "seal".into(),
            }),
            _ => {}
        }

        Ok(Dossier {
            generated_on: today,
            owner_name,
            couple,
            persons: persons_lines,
            accounts,
            contracts,
            properties: props,
            debts,
            donations,
            contacts: input.contacts,
            wishes: input.wishes,
            personal_documents: personal,
            document_count: docs.len(),
            document_bytes: docs.iter().map(|d| d.size).sum(),
            password_hint: input.password_hint,
            sealed_on: input.sealed_on,
            missing,
        })
    }

    /// The encrypted file for the loved ones (a self-contained HTML page), with the
    /// attached documents if they don't exceed the limit. Also returns the number
    /// of attached documents.
    pub fn seal_dossier(
        &self,
        today: NaiveDate,
        password: &str,
        with_documents: bool,
    ) -> Result<(String, usize)> {
        let d = self.dossier(today)?;
        let html = crate::dossier::render_html(&d, true);
        let mut docs = Vec::new();
        if with_documents {
            if d.document_bytes as usize > crate::dossier::EXPORT_DOCS_MAX_BYTES {
                return Err(Error::Invalid(format!(
                    "les documents pèsent plus de {} Mo : retire-en du dossier, ou crée le fichier sans documents",
                    crate::dossier::EXPORT_DOCS_MAX_BYTES / (1024 * 1024)
                )));
            }
            for info in self.list_documents()?.into_iter().filter(|x| x.in_dossier) {
                docs.push(SealedDoc {
                    id: info.id,
                    file_name: info.file_name.clone(),
                    mime: info.mime.clone(),
                    bytes: self.document_content(info.id)?,
                });
            }
        }
        let file = crate::dossier::seal(
            &html,
            &docs,
            password,
            &d.password_hint,
            &d.owner_name,
            today,
        )?;
        let mut input = self.dossier_input()?;
        input.sealed_on = Some(today);
        let json = serde_json::to_string(&input).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(KEY, &json)?;
        Ok((file, docs.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dossier::{Contact, ContactRole, Wishes};
    use crate::model::NewAccount;
    use crate::store::NewDocument;

    #[test]
    fn dossier_gathers_accounts_contracts_documents_and_missing() {
        let s = Store::in_memory().unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let livret = s
            .create_account(&NewAccount {
                name: "Livret A".into(),
                institution: "BoursoBank".into(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        s.set_valuation(livret.id, today, 10_000_00, "manual")
            .unwrap();
        let av = s
            .create_account(&NewAccount {
                name: "Yomoni Vie".into(),
                institution: "Suravenir".into(),
                kind: AccountKind::AssuranceVie,
            })
            .unwrap();
        s.create_account(&NewAccount {
            name: "Prêt auto".into(),
            institution: "Cetelem".into(),
            kind: AccountKind::Credit,
        })
        .unwrap();
        s.add_document(
            &NewDocument {
                file_name: "cg.pdf".into(),
                mime: None,
                account_id: Some(av.id),
                title: String::new(),
                kind: None,
            },
            b"pdf",
        )
        .unwrap();
        s.add_document(
            &NewDocument {
                file_name: "testament.pdf".into(),
                mime: None,
                account_id: None,
                title: String::new(),
                kind: None,
            },
            b"t",
        )
        .unwrap();

        let d = s.dossier(today).unwrap();
        assert_eq!(d.accounts.len(), 1);
        assert_eq!(d.accounts[0].value_cents, Some(10_000_00));
        assert_eq!(d.accounts[0].owners, "Moi 100 %");
        assert_eq!(d.contracts.len(), 1);
        assert_eq!(d.contracts[0].documents.len(), 1);
        assert_eq!(d.debts.len(), 1);
        assert_eq!(d.personal_documents.len(), 1);
        assert_eq!(d.document_count, 2);
        assert!(
            d.missing
                .iter()
                .any(|m| m.action == format!("clause:{}", av.id))
        );
        assert!(d.missing.iter().any(|m| m.action == "contacts"));
        assert!(d.missing.iter().any(|m| m.action == "seal"));

        s.save_dossier_input(&DossierInput {
            contacts: vec![
                Contact {
                    role: ContactRole::Notaire,
                    name: " Me Durand ".into(),
                    ..Default::default()
                },
                Contact::default(),
            ],
            wishes: Wishes {
                will: "Chez Me Durand".into(),
                originals: "Armoire bureau".into(),
                ..Default::default()
            },
            password_hint: "".into(),
            sealed_on: Some(NaiveDate::MIN), // ignored: only set when the file is created
        })
        .unwrap();
        let input = s.dossier_input().unwrap();
        assert_eq!(input.contacts.len(), 1);
        assert_eq!(input.contacts[0].name, "Me Durand");
        assert_eq!(input.sealed_on, None);

        let (file, n) = s.seal_dossier(today, "mot de passe proches", true).unwrap();
        assert_eq!(n, 2);
        let (html, docs) = crate::dossier::unseal(&file, "mot de passe proches").unwrap();
        assert!(html.contains("Me Durand"));
        assert!(html.contains("Yomoni Vie"));
        assert_eq!(docs.len(), 2);
        let d = s.dossier(today).unwrap();
        assert_eq!(d.sealed_on, Some(today));
        assert!(
            d.missing
                .iter()
                .all(|m| m.action != "seal" && m.action != "contacts" && m.action != "wishes:will")
        );
    }
}
