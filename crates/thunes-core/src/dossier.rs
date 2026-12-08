//! "Dossier pour mes proches" (file for my loved ones): everything that needs
//! to be found if one is no longer there (accounts, contracts and their
//! beneficiaries, loans and borrower insurance, contacts, instructions,
//! documents), in a single page anyone can read, printable, or handed over as
//! an encrypted file that opens in a plain browser with a password.
//!
//! This module does not read the database: `Store::dossier` gathers the data,
//! [`render_html`] turns it into a page, [`seal`] encrypts it.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::model::{AccountKind, Cents};

/// PBKDF2-SHA256 iterations of the encrypted file (OWASP 2023+ recommendation).
pub const PBKDF2_ITERATIONS: u32 = 600_000;
/// Minimum length of the password of the file for loved ones.
pub const MIN_PASSWORD_LEN: usize = 8;
/// Beyond this, documents are no longer attached to the file (a browser
/// struggles to decrypt several hundred MB in one go).
pub const EXPORT_DOCS_MAX_BYTES: usize = 150 * 1024 * 1024;
/// 2026 ceiling of funeral costs payable from the deceased's accounts.
pub const FUNERAL_WITHDRAWAL_2026: &str = "5 965 €";
/// 2026 ceiling of bank estate-settlement fees (1 % of the assets, at most).
pub const BANK_SUCCESSION_FEES_CAP_2026: &str = "857 €";
/// Official source of the two ceilings above (checked on 06/12/2026).
pub const DEATH_BANK_SOURCE: &str =
    "https://www.service-public.gouv.fr/particuliers/actualites/A14406";

// ------------------------------------------------------------------ user input

/// Whom to call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactRole {
    #[serde(rename = "notaire")]
    Notary,
    #[serde(rename = "banquier")]
    Banker,
    #[serde(rename = "conseiller_patrimoine")]
    WealthAdvisor,
    #[serde(rename = "assureur")]
    Insurer,
    #[serde(rename = "comptable")]
    Accountant,
    #[serde(rename = "avocat")]
    Lawyer,
    #[serde(rename = "employeur")]
    Employer,
    #[serde(rename = "medecin")]
    Doctor,
    #[serde(rename = "proche")]
    TrustedRelative,
    #[default]
    #[serde(rename = "autre")]
    Other,
}

impl ContactRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Notary => "Notaire",
            Self::Banker => "Banquier",
            Self::WealthAdvisor => "Conseiller en patrimoine",
            Self::Insurer => "Assureur",
            Self::Accountant => "Expert-comptable",
            Self::Lawyer => "Avocat",
            Self::Employer => "Employeur",
            Self::Doctor => "Médecin",
            Self::TrustedRelative => "Proche de confiance",
            Self::Other => "Autre",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Contact {
    #[serde(default)]
    pub role: ContactRole,
    #[serde(default)]
    pub name: String,
    /// Notary's office, bank, branch…
    #[serde(default)]
    pub organisation: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub note: String,
}

impl Contact {
    fn is_empty(&self) -> bool {
        self.name.trim().is_empty()
            && self.organisation.trim().is_empty()
            && self.phone.trim().is_empty()
            && self.email.trim().is_empty()
    }
}

/// Free-text instructions. Each field has a help question in the UI.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Wishes {
    /// A note for your loved ones.
    #[serde(default)]
    pub message: String,
    /// Will: do you have one, where the original is, which notary.
    #[serde(default)]
    pub will: String,
    /// Funeral: wishes, funeral plan, organ donation.
    #[serde(default)]
    pub funeral: String,
    /// Where the originals are: deeds, livret de famille (family record book), bank safe deposit box…
    #[serde(default)]
    pub originals: String,
    /// Online accounts: where to find the credentials (never plaintext passwords).
    #[serde(default)]
    pub digital: String,
    /// What must be done or paid quickly: subscriptions to cancel, rent, pets…
    #[serde(default)]
    pub urgent: String,
    #[serde(default)]
    pub other: String,
}

impl Wishes {
    pub fn is_empty(&self) -> bool {
        [
            &self.message,
            &self.will,
            &self.funeral,
            &self.originals,
            &self.digital,
            &self.urgent,
            &self.other,
        ]
        .iter()
        .all(|s| s.trim().is_empty())
    }
}

/// What is entered for the dossier (stored, encrypted, in the vault).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DossierInput {
    #[serde(default)]
    pub contacts: Vec<Contact>,
    #[serde(default)]
    pub wishes: Wishes,
    /// Password hint of the encrypted file, shown before opening it.
    #[serde(default)]
    pub password_hint: String,
    /// Last encrypted file created (to remind the user to redo it).
    #[serde(default)]
    pub sealed_on: Option<NaiveDate>,
}

impl DossierInput {
    /// Removes empty contacts and extra whitespace.
    pub fn cleaned(mut self) -> Self {
        self.contacts.retain(|c| !c.is_empty());
        for c in &mut self.contacts {
            for f in [
                &mut c.name,
                &mut c.organisation,
                &mut c.phone,
                &mut c.email,
                &mut c.note,
            ] {
                *f = f.trim().to_string();
            }
        }
        self.password_hint = self.password_hint.trim().to_string();
        self
    }
}

// ------------------------------------------------------------------ assembled dossier

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonLine {
    pub name: String,
    pub relation: String,
    pub birth_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocRef {
    pub id: i64,
    pub title: String,
    pub kind: String,
    pub file_name: String,
    pub size: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountLine {
    pub id: i64,
    pub name: String,
    pub institution: String,
    pub kind: String,
    pub value_cents: Option<Cents>,
    pub value_date: Option<NaiveDate>,
    /// "Robin 50 %, Julie 50 %".
    pub owners: String,
    pub opened_on: Option<NaiveDate>,
    /// Tracked by an automatic connection (bank, Coinbase…).
    pub automatic: bool,
    pub documents: Vec<DocRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContractLine {
    pub account_id: i64,
    pub name: String,
    pub insurer: String,
    pub kind: String,
    pub value_cents: Option<Cents>,
    pub value_date: Option<NaiveDate>,
    /// Insured person(s): "Robin" or "Robin et Julie (versé au second décès)".
    pub insured: String,
    /// One line per rank: "1. Julie (100 %)", "À défaut : Léa (50 %), Tom (50 %)".
    pub beneficiaries: Vec<String>,
    pub clause_text: String,
    pub reviewed_on: Option<NaiveDate>,
    pub documents: Vec<DocRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoanLine {
    pub label: String,
    pub remaining_cents: Cents,
    pub end_date: NaiveDate,
    /// "Robin 100 %, Julie 100 %" or a sentence if nothing is specified.
    pub insurance: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PropertyLine {
    pub account_id: i64,
    pub name: String,
    pub address: String,
    pub usage: String,
    pub value_cents: Option<Cents>,
    pub value_date: Option<NaiveDate>,
    pub owners: String,
    pub loans: Vec<LoanLine>,
    pub documents: Vec<DocRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DonationLine {
    pub date: NaiveDate,
    pub donor: String,
    pub donee: String,
    pub kind: String,
    pub value_cents: Cents,
}

/// What is missing for the dossier to be truly useful, with where to fill it in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Missing {
    pub text: String,
    /// `contacts`, `wishes:<field>`, `clause:<account>`, `documents`, `seal`.
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dossier {
    pub generated_on: NaiveDate,
    pub owner_name: String,
    pub couple: Option<String>,
    pub persons: Vec<PersonLine>,
    pub accounts: Vec<AccountLine>,
    pub contracts: Vec<ContractLine>,
    pub properties: Vec<PropertyLine>,
    /// Non-real-estate loans ("Crédit / dette" accounts).
    pub debts: Vec<AccountLine>,
    pub donations: Vec<DonationLine>,
    pub contacts: Vec<Contact>,
    pub wishes: Wishes,
    /// Personal documents (not tied to an account) attached to the dossier.
    pub personal_documents: Vec<DocRef>,
    /// Count and size of all attached documents.
    pub document_count: usize,
    pub document_bytes: i64,
    pub password_hint: String,
    pub sealed_on: Option<NaiveDate>,
    pub missing: Vec<Missing>,
}

// ------------------------------------------------------------------ labels

pub fn kind_label(k: AccountKind) -> &'static str {
    match k {
        AccountKind::CurrentAccount => "Compte courant",
        AccountKind::LivretA => "Livret A",
        AccountKind::Ldds => "LDDS",
        AccountKind::Lep => "LEP",
        AccountKind::LivretJeune => "Livret Jeune",
        AccountKind::Pel => "PEL",
        AccountKind::Cel => "CEL",
        AccountKind::OtherSavingsAccount => "Livret",
        AccountKind::Pea => "PEA",
        AccountKind::PeaPme => "PEA-PME",
        AccountKind::Cto => "Compte-titres",
        AccountKind::LifeInsurance => "Assurance vie",
        AccountKind::Per => "PER",
        AccountKind::EmployeeSavings => "Épargne salariale",
        AccountKind::Crypto => "Cryptomonnaies",
        AccountKind::RealEstate => "Immobilier",
        AccountKind::Scpi => "SCPI",
        AccountKind::PreciousMetals => "Or et métaux",
        AccountKind::Other => "Autre",
        AccountKind::Credit => "Crédit",
    }
}

/// Amount "12 345,67 €" (narrow no-break spaces, as in French).
pub fn euros(c: Cents) -> String {
    let neg = c < 0;
    let a = c.unsigned_abs();
    let (e, cents) = (a / 100, a % 100);
    let digits = e.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('\u{202f}');
        }
        grouped.push(ch);
    }
    let sign = if neg { "−" } else { "" };
    if cents == 0 {
        format!("{sign}{grouped}\u{a0}€")
    } else {
        format!("{sign}{grouped},{cents:02}\u{a0}€")
    }
}

pub fn format_date_fr(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

fn size_label(b: i64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} Mo", b as f64 / (1024.0 * 1024.0)).replace('.', ",")
    } else {
        format!("{} ko", (b + 1023) / 1024)
    }
}

// ------------------------------------------------------------------ HTML page

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// The account name already states its type ("Livret A", "Assurance vie Léa"): don't repeat it.
fn same_name(name: &str, kind: &str) -> bool {
    name.trim().to_lowercase().starts_with(&kind.to_lowercase())
}

/// Free text: escaped, line breaks kept.
fn para(s: &str) -> String {
    esc(s.trim()).replace('\n', "<br>")
}

fn value_cell(v: Option<Cents>, d: Option<NaiveDate>) -> String {
    match (v, d) {
        (Some(v), Some(d)) => format!("{}<br><small>au {}</small>", euros(v), format_date_fr(d)),
        (Some(v), None) => euros(v),
        _ => "<small>non renseignée</small>".into(),
    }
}

fn docs_html(docs: &[DocRef], linked: bool) -> String {
    if docs.is_empty() {
        return String::new();
    }
    let items: Vec<String> = docs
        .iter()
        .map(|d| {
            let label = format!(
                "{} <small>({}, {})</small>",
                esc(&d.title),
                esc(&d.kind),
                size_label(d.size)
            );
            if linked {
                format!(
                    r##"<a class="doc" data-doc="{}" href="#">📎 {label}</a>"##,
                    d.id
                )
            } else {
                format!(r#"<span class="doc">📎 {label}</span>"#)
            }
        })
        .collect();
    format!(r#"<div class="docs">{}</div>"#, items.join(" "))
}

const STYLE: &str = r#"
:root{color-scheme:light}
*{box-sizing:border-box}
body{font:15px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,Ubuntu,sans-serif;color:#1d2433;background:#f5f6f8;margin:0}
main{max-width:860px;margin:0 auto;padding:32px 28px 64px;background:#fff;min-height:100vh}
h1{font-size:26px;margin:0 0 4px}
h2{font-size:18px;margin:32px 0 10px;padding-bottom:6px;border-bottom:2px solid #2f7d6d;color:#1f5b4f;break-after:avoid}
h3{font-size:15px;margin:16px 0 6px}
.lead{color:#5b6475;margin:0 0 18px}
.box{border:1px solid #d9dde5;border-radius:10px;padding:12px 16px;margin:10px 0;break-inside:avoid}
.box.note{background:#f1f8f6;border-color:#bfe0d7}
.box.warn{background:#fff8ec;border-color:#f0d9a8}
table{width:100%;border-collapse:collapse;margin:6px 0 4px}
th,td{text-align:left;vertical-align:top;padding:7px 8px;border-bottom:1px solid #e6e9ef}
th{font-size:12px;text-transform:uppercase;letter-spacing:.03em;color:#5b6475;font-weight:600}
td.num{text-align:right;white-space:nowrap}
tr{break-inside:avoid}
small{color:#6b7385}
ol.steps{padding-left:22px}ol.steps li{margin:6px 0}
.docs{margin-top:4px}.doc{display:inline-block;margin:2px 8px 2px 0;font-size:13px}
a.doc{color:#1f5b4f}
.ben{margin:2px 0}
.clause{white-space:pre-wrap;font-style:italic;color:#3b4252;margin-top:6px}
.toolbar{position:sticky;top:0;display:flex;gap:8px;justify-content:flex-end;padding:8px 0;background:#fff}
.toolbar button{font:inherit;padding:6px 14px;border-radius:8px;border:1px solid #2f7d6d;background:#2f7d6d;color:#fff;cursor:pointer}
.empty{color:#6b7385;font-style:italic}
footer{margin-top:40px;color:#6b7385;font-size:12px}
@media print{body{background:#fff}main{padding:0;max-width:none}.toolbar{display:none}h2{margin-top:22px}a.doc{color:inherit;text-decoration:none}}
"#;

/// The page readable by loved ones. `linked`: documents are links (encrypted
/// file, which contains them); otherwise a plain list (printing).
pub fn render_html(d: &Dossier, linked: bool) -> String {
    let mut h = String::new();
    let title = if d.owner_name.trim().is_empty() {
        "Dossier pour mes proches".to_string()
    } else {
        format!("Dossier de {} pour ses proches", d.owner_name.trim())
    };
    h.push_str(&format!(
        "<!DOCTYPE html><html lang=\"fr\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title><style>{STYLE}</style></head><body><main>",
        esc(&title)
    ));
    h.push_str(r#"<div class="toolbar"><button type="button" onclick="window.print()">Imprimer</button></div>"#);
    h.push_str(&format!("<h1>{}</h1>", esc(&title)));
    h.push_str(&format!(
        "<p class=\"lead\">Mis à jour le {}. Ce document rassemble ce qu'il faut savoir pour retrouver les comptes, les contrats et les papiers. Les montants sont indicatifs : la banque, l'assureur et le notaire font foi.</p>",
        format_date_fr(d.generated_on)
    ));

    if !d.wishes.message.trim().is_empty() {
        h.push_str(&format!(
            "<div class=\"box note\"><h3>Un mot pour vous</h3><p>{}</p></div>",
            para(&d.wishes.message)
        ));
    }

    // First steps: general, but adapted to what the dossier contains.
    h.push_str("<h2>Les premières démarches</h2><ol class=\"steps\">");
    let notary = d.contacts.iter().find(|c| c.role == ContactRole::Notary);
    h.push_str(&match notary {
        Some(n) => format!(
            "<li><b>Contacter le notaire</b> : {}{}. Il est indispensable s'il y a un bien immobilier, un testament, une donation ou plus de 5 000 € d'avoirs ; il établit l'acte de notoriété et la déclaration de succession (à déposer dans les 6 mois).</li>",
            esc(&n.name),
            if n.phone.is_empty() { String::new() } else { format!(", {}", esc(&n.phone)) }
        ),
        None => "<li><b>Contacter un notaire</b> : il est indispensable s'il y a un bien immobilier, un testament, une donation ou plus de 5 000 € d'avoirs. Il établit l'acte de notoriété et la déclaration de succession (à déposer dans les 6 mois).</li>".into(),
    });
    let banks: Vec<String> = {
        let mut b: Vec<String> = d
            .accounts
            .iter()
            .chain(d.debts.iter())
            .map(|a| a.institution.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        b.sort();
        b.dedup();
        b
    };
    h.push_str(&format!(
        "<li><b>Prévenir les banques et plateformes</b>{} avec un acte de décès. Les comptes personnels sont bloqués ; un compte joint continue de fonctionner pour le cotitulaire. Les frais d'obsèques peuvent être payés sur les comptes, sur facture, jusqu'à {FUNERAL_WITHDRAWAL_2026} (2026). Les frais bancaires de succession sont plafonnés à 1 % des avoirs et {BANK_SUCCESSION_FEES_CAP_2026} (<a href=\"{DEATH_BANK_SOURCE}\">source : service-public.gouv.fr</a>).</li>",
        if banks.is_empty() { String::new() } else { format!(" ({})", esc(&banks.join(", "))) }
    ));
    if !d.contracts.is_empty() {
        h.push_str("<li><b>Prévenir les assureurs</b> des contrats d'assurance vie et de PER listés plus bas : ils versent directement les sommes aux bénéficiaires, hors succession. En cas de doute sur un contrat oublié, l'AGIRA fait la recherche gratuitement (agira.asso.fr).</li>");
    }
    if d.properties.iter().any(|p| !p.loans.is_empty()) || !d.debts.is_empty() {
        h.push_str("<li><b>Crédits</b> : l'assurance emprunteur rembourse tout ou partie du capital restant selon la quotité assurée. Déclarer le décès à la banque prêteuse au plus vite.</li>");
    }
    h.push_str("<li><b>Retrouver tous les comptes</b> : le notaire (ou un héritier) peut interroger le fichier FICOBA, qui liste les comptes bancaires ouverts en France.</li>");
    if !d.wishes.urgent.trim().is_empty() {
        h.push_str(&format!(
            "<li><b>À faire vite</b> : {}</li>",
            para(&d.wishes.urgent)
        ));
    }
    h.push_str("</ol>");

    // Contacts
    h.push_str("<h2>Qui appeler</h2>");
    if d.contacts.is_empty() {
        h.push_str("<p class=\"empty\">Aucun contact indiqué.</p>");
    } else {
        h.push_str("<table><tr><th>Rôle</th><th>Nom</th><th>Téléphone et e-mail</th></tr>");
        for c in &d.contacts {
            let mut who = esc(&c.name);
            if !c.organisation.is_empty() {
                who.push_str(&format!("<br><small>{}</small>", esc(&c.organisation)));
            }
            if !c.note.is_empty() {
                who.push_str(&format!("<br><small>{}</small>", para(&c.note)));
            }
            let reach = [c.phone.as_str(), c.email.as_str()]
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| esc(s))
                .collect::<Vec<_>>()
                .join("<br>");
            h.push_str(&format!(
                "<tr><td>{}</td><td>{who}</td><td>{reach}</td></tr>",
                c.role.label()
            ));
        }
        h.push_str("</table>");
    }

    // Instructions
    let wishes = [
        ("Testament", &d.wishes.will),
        ("Obsèques", &d.wishes.funeral),
        ("Où sont les originaux", &d.wishes.originals),
        ("Comptes en ligne et accès", &d.wishes.digital),
        ("Autres consignes", &d.wishes.other),
    ];
    if wishes.iter().any(|(_, t)| !t.trim().is_empty()) {
        h.push_str("<h2>Mes consignes</h2>");
        for (label, text) in wishes {
            if !text.trim().is_empty() {
                h.push_str(&format!(
                    "<div class=\"box\"><h3>{label}</h3><p>{}</p></div>",
                    para(text)
                ));
            }
        }
    }

    // Household
    if !d.persons.is_empty() || d.couple.is_some() {
        h.push_str("<h2>Le foyer</h2>");
        if let Some(c) = &d.couple {
            h.push_str(&format!("<p>Situation du couple : <b>{}</b>.</p>", esc(c)));
        }
        if !d.persons.is_empty() {
            h.push_str("<table><tr><th>Personne</th><th>Lien</th><th>Naissance</th></tr>");
            for p in &d.persons {
                h.push_str(&format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                    esc(&p.name),
                    esc(&p.relation),
                    p.birth_date.map(format_date_fr).unwrap_or_default()
                ));
            }
            h.push_str("</table>");
        }
    }

    // Contracts
    if !d.contracts.is_empty() {
        h.push_str("<h2>Assurances vie et PER</h2><p class=\"lead\">Versés directement aux bénéficiaires par l'assureur, en dehors de la succession.</p>");
        for c in &d.contracts {
            h.push_str("<div class=\"box\">");
            let kind = if same_name(&c.name, &c.kind) {
                String::new()
            } else {
                format!("{} · ", esc(&c.kind))
            };
            h.push_str(&format!(
                "<h3>{} <small>· {kind}{}</small></h3>",
                esc(&c.name),
                if c.insurer.is_empty() {
                    "assureur non indiqué".into()
                } else {
                    esc(&c.insurer)
                }
            ));
            h.push_str(&format!(
                "<p>Assuré : <b>{}</b> · Valeur : {}</p>",
                esc(&c.insured),
                value_cell(c.value_cents, c.value_date).replace("<br>", " ")
            ));
            if c.beneficiaries.is_empty() && c.clause_text.trim().is_empty() {
                h.push_str("<p class=\"empty\">Bénéficiaires non indiqués : voir la clause chez l'assureur (à défaut, la clause type « mon conjoint, à défaut mes enfants, à défaut mes héritiers »).</p>");
            } else {
                for b in &c.beneficiaries {
                    h.push_str(&format!("<div class=\"ben\">{}</div>", esc(b)));
                }
                if !c.clause_text.trim().is_empty() {
                    h.push_str(&format!(
                        "<div class=\"clause\">« {} »</div>",
                        esc(c.clause_text.trim())
                    ));
                }
            }
            if let Some(r) = c.reviewed_on {
                h.push_str(&format!(
                    "<p><small>Clause relue le {}.</small></p>",
                    format_date_fr(r)
                ));
            }
            h.push_str(&docs_html(&c.documents, linked));
            h.push_str("</div>");
        }
    }

    // Accounts
    h.push_str("<h2>Comptes et placements</h2>");
    if d.accounts.is_empty() {
        h.push_str("<p class=\"empty\">Aucun compte.</p>");
    } else {
        h.push_str("<table><tr><th>Établissement</th><th>Compte</th><th>Titulaires</th><th class=\"num\">Valeur</th></tr>");
        for a in &d.accounts {
            let mut sub: Vec<String> = Vec::new();
            if !same_name(&a.name, &a.kind) {
                sub.push(esc(&a.kind));
            }
            if let Some(o) = a.opened_on {
                sub.push(format!("ouvert le {}", format_date_fr(o)));
            }
            let mut name = esc(&a.name);
            if !sub.is_empty() {
                name.push_str(&format!("<br><small>{}</small>", sub.join(", ")));
            }
            name.push_str(&docs_html(&a.documents, linked));
            h.push_str(&format!(
                "<tr><td>{}</td><td>{name}</td><td>{}</td><td class=\"num\">{}</td></tr>",
                if a.institution.is_empty() {
                    "<small>non indiqué</small>".into()
                } else {
                    esc(&a.institution)
                },
                esc(&a.owners),
                value_cell(a.value_cents, a.value_date)
            ));
        }
        h.push_str("</table>");
    }

    // Real estate
    if !d.properties.is_empty() {
        h.push_str("<h2>Immobilier</h2>");
        for p in &d.properties {
            h.push_str("<div class=\"box\">");
            h.push_str(&format!(
                "<h3>{} <small>· {}</small></h3>",
                esc(&p.name),
                esc(&p.usage)
            ));
            if !p.address.trim().is_empty() {
                h.push_str(&format!("<p>{}</p>", esc(&p.address)));
            }
            h.push_str(&format!(
                "<p>Propriétaires : {} · Valeur estimée : {}</p>",
                esc(&p.owners),
                value_cell(p.value_cents, p.value_date).replace("<br>", " ")
            ));
            for l in &p.loans {
                h.push_str(&format!(
                    "<p>Crédit « {} » : reste {} jusqu'au {}. Assurance emprunteur : {}.</p>",
                    esc(&l.label),
                    euros(l.remaining_cents),
                    format_date_fr(l.end_date),
                    esc(&l.insurance)
                ));
            }
            h.push_str(&docs_html(&p.documents, linked));
            h.push_str("</div>");
        }
    }

    if !d.debts.is_empty() {
        h.push_str("<h2>Autres crédits</h2><table><tr><th>Établissement</th><th>Crédit</th><th class=\"num\">Reste dû</th></tr>");
        for a in &d.debts {
            h.push_str(&format!(
                "<tr><td>{}</td><td>{}{}</td><td class=\"num\">{}</td></tr>",
                esc(&a.institution),
                esc(&a.name),
                docs_html(&a.documents, linked),
                value_cell(a.value_cents.map(|v| v.abs()), a.value_date)
            ));
        }
        h.push_str("</table>");
    }

    if !d.donations.is_empty() {
        h.push_str("<h2>Donations déjà faites</h2><p class=\"lead\">À signaler au notaire : celles de moins de 15 ans réduisent les abattements.</p><table><tr><th>Date</th><th>De → à</th><th>Type</th><th class=\"num\">Montant</th></tr>");
        for g in &d.donations {
            h.push_str(&format!(
                "<tr><td>{}</td><td>{} → {}</td><td>{}</td><td class=\"num\">{}</td></tr>",
                format_date_fr(g.date),
                esc(&g.donor),
                esc(&g.donee),
                esc(&g.kind),
                euros(g.value_cents)
            ));
        }
        h.push_str("</table>");
    }

    if !d.personal_documents.is_empty() {
        h.push_str("<h2>Papiers</h2>");
        h.push_str(&docs_html(&d.personal_documents, linked));
    }
    if d.document_count > 0 && !linked {
        h.push_str("<p><small>Les documents eux-mêmes sont dans le fichier chiffré ou dans l'application Thunes.</small></p>");
    }

    h.push_str("<footer>Créé avec Thunes, application de suivi de patrimoine qui garde tout sur l'ordinateur, chiffré.</footer>");
    h.push_str("</main></body></html>");
    h
}

// ------------------------------------------------------------------ encrypted file

/// Document attached to the encrypted file.
pub struct SealedDoc {
    pub id: i64,
    pub file_name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Payload {
    html: String,
    docs: Vec<PayloadDoc>,
}

#[derive(Serialize, Deserialize)]
struct PayloadDoc {
    id: i64,
    name: String,
    mime: String,
    data: String,
}

fn derive(password: &str, salt: &[u8], iterations: u32) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, iterations, key.as_mut());
    key
}

const LOADER: &str = r#"
(function(){
var P=__PAYLOAD__;
function b(s){var r=atob(s),u=new Uint8Array(r.length);for(var i=0;i<r.length;i++)u[i]=r.charCodeAt(i);return u;}
var f=document.getElementById('f'),e=document.getElementById('err'),btn=document.getElementById('go');
if(!window.crypto||!crypto.subtle){e.textContent="Ce navigateur ne sait pas déchiffrer ce fichier. Ouvre-le avec Firefox, Chrome, Edge ou Safari récent.";btn.disabled=true;return;}
f.addEventListener('submit',async function(ev){
ev.preventDefault();e.textContent='';btn.disabled=true;btn.textContent='Ouverture…';
try{
var pw=document.getElementById('pw').value;
var base=await crypto.subtle.importKey('raw',new TextEncoder().encode(pw),'PBKDF2',false,['deriveKey']);
var key=await crypto.subtle.deriveKey({name:'PBKDF2',salt:b(P.salt),iterations:P.iter,hash:'SHA-256'},base,{name:'AES-GCM',length:256},false,['decrypt']);
var plain=await crypto.subtle.decrypt({name:'AES-GCM',iv:b(P.iv)},key,b(P.ct));
var data=JSON.parse(new TextDecoder().decode(plain));
var doc=new DOMParser().parseFromString(data.html,'text/html');
document.head.innerHTML=doc.head.innerHTML;document.body.innerHTML=doc.body.innerHTML;
var btns=document.querySelectorAll('.toolbar button');for(var k=0;k<btns.length;k++)btns[k].onclick=function(){window.print();};
var urls={};
data.docs.forEach(function(d){urls[d.id]={url:URL.createObjectURL(new Blob([b(d.data)],{type:d.mime})),name:d.name};});
var links=document.querySelectorAll('a[data-doc]');
for(var j=0;j<links.length;j++){var u=urls[links[j].getAttribute('data-doc')];if(u){links[j].href=u.url;links[j].download=u.name;}else{links[j].removeAttribute('href');links[j].title='document non joint au fichier';}}
}catch(x){btn.disabled=false;btn.textContent='Ouvrir';e.textContent='Mot de passe incorrect (ou fichier abîmé).';}
});
})();
"#;

/// Encrypts the page and the documents into a single HTML file: it opens in
/// any recent browser, asks for the password and decrypts everything locally
/// (AES-256-GCM, PBKDF2-SHA256 key), without sending anything anywhere.
pub fn seal(
    html: &str,
    docs: &[SealedDoc],
    password: &str,
    hint: &str,
    owner_name: &str,
    created: NaiveDate,
) -> Result<String> {
    seal_with(
        html,
        docs,
        password,
        hint,
        owner_name,
        created,
        PBKDF2_ITERATIONS,
    )
}

fn seal_with(
    html: &str,
    docs: &[SealedDoc],
    password: &str,
    hint: &str,
    owner_name: &str,
    created: NaiveDate,
    iterations: u32,
) -> Result<String> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(Error::PasswordTooShort(MIN_PASSWORD_LEN));
    }
    if !hint.trim().is_empty() && hint.to_lowercase().contains(&password.to_lowercase()) {
        return Err(Error::Invalid(
            "l'indice ne doit pas contenir le mot de passe".into(),
        ));
    }
    let payload = Payload {
        html: html.to_string(),
        docs: docs
            .iter()
            .map(|d| PayloadDoc {
                id: d.id,
                name: d.file_name.clone(),
                mime: d.mime.clone(),
                data: B64.encode(&d.bytes),
            })
            .collect(),
    };
    let plain =
        Zeroizing::new(serde_json::to_vec(&payload).map_err(|e| Error::Invalid(e.to_string()))?);
    let mut salt = [0u8; 16];
    let mut iv = [0u8; 12];
    getrandom::fill(&mut salt).map_err(|e| Error::Crypto(e.to_string()))?;
    getrandom::fill(&mut iv).map_err(|e| Error::Crypto(e.to_string()))?;
    let key = derive(password, &salt, iterations);
    let cipher =
        Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| Error::Crypto(e.to_string()))?;
    let ct = cipher
        .encrypt(Nonce::from_slice(&iv), plain.as_slice())
        .map_err(|e| Error::Crypto(e.to_string()))?;
    let p = serde_json::json!({ "v": 1, "iter": iterations, "salt": B64.encode(salt), "iv": B64.encode(iv), "ct": B64.encode(ct) });
    let who = owner_name.trim();
    let intro = if who.is_empty() {
        "Ce dossier a été préparé pour toi".to_string()
    } else {
        format!("{} a préparé ce dossier pour toi", esc(who))
    };
    let hint_html = if hint.trim().is_empty() {
        String::new()
    } else {
        format!("<p class=\"hint\">Indice : {}</p>", esc(hint.trim()))
    };
    Ok(format!(
        r#"<!DOCTYPE html><html lang="fr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Dossier pour mes proches (chiffré)</title>
<style>body{{font:16px/1.5 system-ui,-apple-system,"Segoe UI",Roboto,Ubuntu,sans-serif;background:#f5f6f8;color:#1d2433;margin:0;display:flex;min-height:100vh;align-items:center;justify-content:center}}
.card{{background:#fff;border-radius:14px;box-shadow:0 4px 24px rgba(0,0,0,.08);padding:32px;max-width:440px;margin:16px}}h1{{font-size:22px;margin:0 0 8px}}p{{color:#4b5365}}
input{{font:inherit;width:100%;padding:10px 12px;border:1px solid #c9ced8;border-radius:8px;margin:8px 0}}button{{font:inherit;width:100%;padding:10px;border:0;border-radius:8px;background:#2f7d6d;color:#fff;cursor:pointer}}
.err{{color:#b3261e;min-height:1.5em}}.hint{{background:#f1f8f6;padding:8px 12px;border-radius:8px}}small{{color:#6b7385}}</style></head>
<body><div class="card"><h1>Dossier pour mes proches</h1><p>{intro} le {date}. Il contient la liste des comptes, des contrats, des contacts et des papiers importants.</p>
<p>Il est chiffré : saisis le mot de passe qui t'a été confié à part.</p>{hint_html}
<form id="f"><input id="pw" type="password" autocomplete="off" placeholder="Mot de passe" autofocus required><button id="go" type="submit">Ouvrir</button></form>
<p class="err" id="err" role="alert"></p><p><small>Rien n'est envoyé sur Internet : tout se déchiffre sur cet appareil. Ouvre ce fichier avec un navigateur (Firefox, Chrome, Edge, Safari).</small></p></div>
<script>{loader}</script></body></html>"#,
        date = format_date_fr(created),
        loader = LOADER.replace("__PAYLOAD__", &p.to_string()),
    ))
}

/// Decrypts a file produced by [`seal`] (tests, and verification after writing).
pub fn unseal(file: &str, password: &str) -> Result<(String, Vec<SealedDoc>)> {
    let start = file
        .find("var P=")
        .ok_or_else(|| Error::Invalid("fichier non reconnu".into()))?
        + 6;
    let end = start
        + file[start..]
            .find(";\n")
            .ok_or_else(|| Error::Invalid("fichier non reconnu".into()))?;
    let p: serde_json::Value =
        serde_json::from_str(&file[start..end]).map_err(|e| Error::Invalid(e.to_string()))?;
    let get = |k: &str| -> Result<Vec<u8>> {
        B64.decode(
            p[k].as_str()
                .ok_or_else(|| Error::Invalid("fichier non reconnu".into()))?,
        )
        .map_err(|e| Error::Invalid(e.to_string()))
    };
    let iterations = p["iter"]
        .as_u64()
        .ok_or_else(|| Error::Invalid("fichier non reconnu".into()))? as u32;
    let key = derive(password, &get("salt")?, iterations);
    let cipher =
        Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| Error::Crypto(e.to_string()))?;
    let iv = get("iv")?;
    let plain = Zeroizing::new(
        cipher
            .decrypt(Nonce::from_slice(&iv), get("ct")?.as_slice())
            .map_err(|_| Error::WrongPassword)?,
    );
    let payload: Payload =
        serde_json::from_slice(&plain).map_err(|e| Error::Invalid(e.to_string()))?;
    let docs = payload
        .docs
        .into_iter()
        .map(|d| {
            Ok(SealedDoc {
                id: d.id,
                file_name: d.name,
                mime: d.mime,
                bytes: B64
                    .decode(d.data)
                    .map_err(|e| Error::Invalid(e.to_string()))?,
            })
        })
        .collect::<Result<_>>()?;
    Ok((payload.html, docs))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sample() -> Dossier {
        let doc = DocRef {
            id: 7,
            title: "Conditions <générales>".into(),
            kind: "Contrat".into(),
            file_name: "cg.pdf".into(),
            size: 2048,
        };
        Dossier {
            generated_on: NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
            owner_name: "Robin".into(),
            couple: Some("Mariés (communauté)".into()),
            persons: vec![PersonLine {
                name: "Julie".into(),
                relation: "Conjoint".into(),
                birth_date: None,
            }],
            accounts: vec![AccountLine {
                id: 1,
                name: "Livret A".into(),
                institution: "BoursoBank".into(),
                kind: "Livret A".into(),
                value_cents: Some(12_345_67),
                value_date: NaiveDate::from_ymd_opt(2026, 12, 1),
                owners: "Robin 100 %".into(),
                opened_on: None,
                automatic: true,
                documents: vec![],
            }],
            contracts: vec![ContractLine {
                account_id: 2,
                name: "Yomoni Vie".into(),
                insurer: "Suravenir".into(),
                kind: "Assurance vie".into(),
                value_cents: Some(50_000_00),
                value_date: None,
                insured: "Robin".into(),
                beneficiaries: vec!["1. Julie (100 %)".into()],
                clause_text: String::new(),
                reviewed_on: None,
                documents: vec![doc.clone()],
            }],
            properties: vec![],
            debts: vec![],
            donations: vec![],
            contacts: vec![Contact {
                role: ContactRole::Notary,
                name: "Me Durand".into(),
                phone: "01 02 03 04 05".into(),
                ..Default::default()
            }],
            wishes: Wishes {
                message: "Je vous aime <3".into(),
                ..Default::default()
            },
            personal_documents: vec![],
            document_count: 1,
            document_bytes: 2048,
            password_hint: String::new(),
            sealed_on: None,
            missing: vec![],
        }
    }

    #[test]
    fn html_is_escaped_and_complete() {
        let h = render_html(&sample(), true);
        assert!(h.contains("Je vous aime &lt;3"));
        assert!(h.contains("Conditions &lt;générales&gt;"));
        assert!(h.contains(r#"data-doc="7""#));
        assert!(h.contains("Me Durand, 01 02 03 04 05"));
        assert!(h.contains("12\u{202f}345,67\u{a0}€"));
        assert!(h.contains("BoursoBank"));
        assert!(h.contains("AGIRA"));
        let plain = render_html(&sample(), false);
        assert!(!plain.contains("data-doc"));
    }

    #[test]
    fn seal_roundtrip_and_wrong_password() {
        let html = render_html(&sample(), true);
        let docs = vec![SealedDoc {
            id: 7,
            file_name: "cg.pdf".into(),
            mime: "application/pdf".into(),
            bytes: b"%PDF-1.7".to_vec(),
        }];
        let file = seal_with(
            &html,
            &docs,
            "correct horse",
            "le cheval",
            "Robin",
            NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
            1_000,
        )
        .unwrap();
        assert!(!file.contains("Livret A"), "nothing in plaintext");
        assert!(file.contains("Indice : le cheval"));
        let (h, d) = unseal(&file, "correct horse").unwrap();
        assert_eq!(h, html);
        assert_eq!(d[0].bytes, b"%PDF-1.7");
        assert!(matches!(
            unseal(&file, "mauvais mot"),
            Err(Error::WrongPassword)
        ));
        assert!(seal_with(&html, &docs, "court", "", "", NaiveDate::MIN, 1_000).is_err());
        assert!(
            seal_with(
                &html,
                &docs,
                "correct horse",
                "c'est correct horse",
                "",
                NaiveDate::MIN,
                1_000
            )
            .is_err()
        );
    }

    #[test]
    fn euros_format() {
        assert_eq!(euros(-150_000_00), "−150\u{202f}000\u{a0}€");
        assert_eq!(euros(5), "0,05\u{a0}€");
    }
}
