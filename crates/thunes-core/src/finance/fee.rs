//! Frais annuels d'un compte : **une seule estimation**, partagée par tous les
//! écrans (Mes comptes, fiche du compte, « Ce qu'il manque », projections).
//!
//! Ordre de priorité :
//! 1. les frais saisis par l'utilisateur ;
//! 2. le tarif « tout compris » de l'établissement (gestion pilotée : Yomoni…),
//!    qui inclut déjà les frais des fonds ;
//! 3. les frais moyens des lignes (frais courants des fonds pondérés par leur
//!    valeur ; une action détenue en direct ne coûte rien chaque année), quand
//!    tous les fonds ont des frais connus ;
//! 4. le tarif habituel de l'établissement pour ce type de compte ;
//! 5. la moyenne du marché pour ce type de compte.
//!
//! Les tarifs des établissements vivent ici et nulle part ailleurs : l'interface
//! les demande au moteur (`typical`, `estimate`).

use serde::Serialize;

use crate::model::AccountKind;

/// D'où vient le taux retenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FeeSource {
    /// Saisi par l'utilisateur.
    Saisi,
    /// Frais courants moyens des lignes (fonds et actions) du compte.
    Lignes,
    /// Tarif habituel de l'établissement.
    Etablissement,
    /// Moyenne du marché pour ce type de compte.
    Defaut,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeeEstimate {
    /// Fraction par an : 0.0075 = 0,75 %.
    pub rate: f64,
    pub source: FeeSource,
    /// Phrase courte qui dit d'où vient le chiffre (« frais habituels chez BoursoBank »).
    pub label: String,
    /// Explication plus longue (aide « ? »), quand l'établissement en a une.
    pub note: Option<String>,
}

impl FeeEstimate {
    /// Le taux n'a pas été saisi par l'utilisateur.
    pub fn estimated(&self) -> bool {
        self.source != FeeSource::Saisi
    }
}

/// Tarif d'un établissement pour un type de compte.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tariff {
    pub rate: f64,
    pub note: &'static str,
    /// Le tarif comprend déjà les frais des fonds (gestion pilotée).
    pub all_in: bool,
}

struct Institution {
    name: &'static str,
    aliases: &'static [&'static str],
    tariffs: &'static [(AccountKind, Tariff)],
}

const BOURSO_MARKET: &str = "Pas de droits de garde chez BoursoBank, mais les fonds et ETF que tu détiens ont leurs propres frais (souvent 0,1 à 0,4 %/an) : 0,2 % est une estimation prudente. Mets 0 si tu ne détiens que des actions en direct.";
const YOMONI: &str = "Yomoni annonce environ 1,6 %/an tout compris (gestion + assureur + ETF).";

const fn t(rate: f64, note: &'static str) -> Tariff {
    Tariff {
        rate,
        note,
        all_in: false,
    }
}
const fn all_in(rate: f64, note: &'static str) -> Tariff {
    Tariff {
        rate,
        note,
        all_in: true,
    }
}

/// Ordres de grandeur fin 2026, à confirmer sur le relevé annuel de frais.
const INSTITUTIONS: &[Institution] = &[
    Institution {
        name: "BoursoBank",
        aliases: &["boursorama", "bourso", "boursobank", "boursorama banque"],
        tariffs: &[
            (AccountKind::Pea, t(0.002, BOURSO_MARKET)),
            (AccountKind::Cto, t(0.002, BOURSO_MARKET)),
            (
                AccountKind::PeaPme,
                t(
                    0.0,
                    "Pas de droits de garde chez BoursoBank : seuls les frais de courtage à chaque ordre.",
                ),
            ),
            (
                AccountKind::AssuranceVie,
                t(
                    0.0075,
                    "Bourso Vie : environ 0,75 %/an de frais de gestion (fonds euros et unités de compte), plus les frais propres à chaque unité de compte (0,1 à 0,4 % pour un ETF, 1 à 2 % pour un fonds actif).",
                ),
            ),
            (
                AccountKind::Per,
                t(
                    0.005,
                    "PER BoursoBank : environ 0,5 %/an de frais de gestion, plus les frais des supports.",
                ),
            ),
        ],
    },
    Institution {
        name: "Yomoni",
        aliases: &["yomoni"],
        tariffs: &[
            (AccountKind::AssuranceVie, all_in(0.016, YOMONI)),
            (AccountKind::Per, all_in(0.016, YOMONI)),
            (
                AccountKind::Pea,
                all_in(
                    0.016,
                    "Yomoni annonce environ 1,6 %/an tout compris (gestion + ETF).",
                ),
            ),
        ],
    },
];

fn norm(s: &str) -> String {
    crate::import::text::normalize(s)
}

fn institution(name: &str) -> Option<&'static Institution> {
    let n = norm(name);
    if n.is_empty() {
        return None;
    }
    INSTITUTIONS
        .iter()
        .find(|i| norm(i.name) == n || i.aliases.iter().any(|a| *a == n))
}

/// Tarif habituel d'un établissement pour ce type de compte, s'il est connu.
pub fn typical(institution_name: &str, kind: AccountKind) -> Option<(&'static str, Tariff)> {
    let i = institution(institution_name)?;
    i.tariffs
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, t)| (i.name, *t))
}

/// Moyenne du marché quand on ne sait rien d'autre.
pub fn default_fee(kind: AccountKind) -> f64 {
    match kind {
        // Frais de gestion sur unités de compte ~0,5 à 1 % + frais des fonds.
        AccountKind::AssuranceVie => 0.0075,
        AccountKind::Per => 0.008,
        // Courtier en ligne sans droits de garde, investi en ETF (frais courants 0,2 à 0,4 %).
        AccountKind::Pea | AccountKind::PeaPme | AccountKind::Cto => 0.003,
        // Fonds d'épargne salariale : frais courants moyens des FCPE.
        AccountKind::EpargneSalariale => 0.006,
        _ => 0.0,
    }
}

fn pct(rate: f64) -> String {
    let s = format!("{:.2}", rate * 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{} %", s.replace('.', ","))
}

/// L'estimation unique. `entered` : frais saisis ; `lines` : frais moyens des
/// lignes du compte (voir `Store::line_fees`).
pub fn estimate(
    kind: AccountKind,
    institution_name: &str,
    entered: Option<f64>,
    lines: Option<f64>,
) -> FeeEstimate {
    if let Some(rate) = entered {
        return FeeEstimate {
            rate,
            source: FeeSource::Saisi,
            label: "frais saisis".into(),
            note: None,
        };
    }
    let tariff = typical(institution_name, kind);
    let from_tariff = |(name, t): (&str, Tariff)| FeeEstimate {
        rate: t.rate,
        source: FeeSource::Etablissement,
        label: format!("frais habituels chez {name}"),
        note: Some(t.note.to_string()),
    };
    if let Some(found) = tariff.filter(|(_, t)| t.all_in) {
        return from_tariff(found);
    }
    if let Some(rate) = lines {
        return FeeEstimate {
            rate,
            source: FeeSource::Lignes,
            label: "frais moyens des fonds de ce compte".into(),
            note: Some(format!(
                "Moyenne des frais courants de tes fonds et ETF, pondérée par leur valeur ({}). Une action détenue en direct ne coûte rien chaque année. Ajoute les droits de garde de ta banque s'il y en a.",
                pct(rate)
            )),
        };
    }
    if let Some(found) = tariff {
        return from_tariff(found);
    }
    FeeEstimate {
        rate: default_fee(kind),
        source: FeeSource::Defaut,
        label: "moyenne du marché".into(),
        note: None,
    }
}

/// Estimation pour un compte du coffre, d'après le profil (frais saisis) et
/// les frais moyens de ses lignes.
pub fn for_account(
    account: &crate::model::Account,
    profile: &super::profile::FinanceProfile,
    line_fees: &std::collections::BTreeMap<i64, f64>,
) -> FeeEstimate {
    let entered = profile.accounts.get(&account.id).and_then(|m| m.annual_fee);
    estimate(
        account.kind,
        &account.institution,
        entered,
        line_fees.get(&account.id).copied(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordre_de_priorite() {
        // Saisi d'abord.
        let e = estimate(AccountKind::Pea, "BoursoBank", Some(0.001), Some(0.0018));
        assert_eq!((e.rate, e.source), (0.001, FeeSource::Saisi));
        // Puis les lignes, avant le tarif de l'établissement.
        let e = estimate(AccountKind::Pea, "Boursorama", None, Some(0.0018));
        assert_eq!((e.rate, e.source), (0.0018, FeeSource::Lignes));
        // Puis l'établissement.
        let e = estimate(AccountKind::Pea, "boursobank", None, None);
        assert_eq!((e.rate, e.source), (0.002, FeeSource::Etablissement));
        assert_eq!(e.label, "frais habituels chez BoursoBank");
        // Puis la moyenne du marché.
        let e = estimate(AccountKind::Pea, "Fortuneo", None, None);
        assert_eq!((e.rate, e.source), (0.003, FeeSource::Defaut));
    }

    #[test]
    fn un_tarif_tout_compris_passe_avant_les_lignes() {
        // Yomoni facture la gestion en plus des ETF : les lignes seules sous-estimeraient.
        let e = estimate(AccountKind::Pea, "Yomoni", None, Some(0.002));
        assert_eq!((e.rate, e.source), (0.016, FeeSource::Etablissement));
    }

    #[test]
    fn pourcentage_lisible() {
        assert_eq!(pct(0.0018), "0,18 %");
        assert_eq!(pct(0.002), "0,2 %");
        assert_eq!(pct(0.0075), "0,75 %");
    }
}
