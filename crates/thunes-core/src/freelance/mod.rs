//! Revenus d'indépendant : activités (micro-entreprise ou entreprise
//! individuelle au réel) et factures émises.
//!
//! Une micro-entreprise déclare son chiffre d'affaires **encaissé** (date de
//! paiement, pas d'émission), hors TVA. Les cotisations URSSAF, la contribution
//! à la formation professionnelle (CFP) et, sur option, le versement
//! libératoire de l'impôt sont des pourcentages de ce chiffre d'affaires.
//!
//! Les factures sont la source unique du revenu d'indépendant : la ligne
//! « Revenu d'indépendant » du budget peut les suivre
//! (`IncomeLine::from_invoices`), l'impôt et le plafond PER partent du revenu
//! imposable calculé ici.

pub mod pdf;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Cents;
use crate::salary::euros;

// ------------------------------------------------------------------ barèmes

/// Abattement minimal du régime micro (impôt sur le revenu).
pub const MICRO_MIN_ALLOWANCE_CENTS: Cents = 305_00;
/// Délai de paiement par défaut quand la facture n'a pas d'échéance (30 jours,
/// article L441-10 du code de commerce).
pub const DEFAULT_PAYMENT_DAYS: u64 = 30;
/// Au réel : cotisations sociales d'un indépendant, en part du bénéfice avant
/// cotisations. Ordre de grandeur (≈ 45 % du revenu après cotisations).
pub const REAL_SOCIAL_RATE: f64 = 0.31;
/// Plafond annuel de la Sécurité sociale 2026 (Madelin, PER 154 bis).
pub const PASS_CENTS: Cents = crate::salary::PASS_2026_CENTS;

/// Régime de l'activité.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Regime {
    /// Micro-entreprise : vente de marchandises, restauration, hébergement (BIC).
    MicroVente,
    /// Micro-entreprise : prestations de services commerciales ou artisanales (BIC).
    MicroServices,
    /// Micro-entreprise : profession libérale (BNC), affiliée à la Sécurité sociale des indépendants.
    #[default]
    MicroBnc,
    /// Micro-entreprise : profession libérale réglementée affiliée à la Cipav.
    MicroCipav,
    /// Entreprise individuelle au réel (BIC ou BNC, déclaration contrôlée).
    Reel,
}

impl Regime {
    pub fn is_micro(self) -> bool {
        self != Regime::Reel
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Regime::MicroVente => "micro_vente",
            Regime::MicroServices => "micro_services",
            Regime::MicroBnc => "micro_bnc",
            Regime::MicroCipav => "micro_cipav",
            Regime::Reel => "reel",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "micro_vente" => Regime::MicroVente,
            "micro_services" => Regime::MicroServices,
            "micro_bnc" => Regime::MicroBnc,
            "micro_cipav" => Regime::MicroCipav,
            "reel" => Regime::Reel,
            _ => return None,
        })
    }

    /// Cotisations sociales en part du chiffre d'affaires, selon l'année
    /// d'encaissement (barèmes URSSAF ; 2026 : décret n° 2025-943).
    pub fn social_rate(self, year: i32) -> f64 {
        match self {
            Regime::MicroVente => {
                if year <= 2022 {
                    0.128
                } else {
                    0.123
                }
            }
            Regime::MicroServices => {
                if year <= 2022 {
                    0.22
                } else {
                    0.212
                }
            }
            Regime::MicroBnc => match year {
                ..=2023 => 0.22,
                2024 => 0.231,
                2025 => 0.246,
                _ => 0.256,
            },
            Regime::MicroCipav => {
                if year <= 2023 {
                    0.222
                } else {
                    0.232
                }
            }
            Regime::Reel => 0.0,
        }
    }

    /// Contribution à la formation professionnelle : 0,1 % commerçant, 0,3 %
    /// artisan, 0,2 % profession libérale.
    pub fn cfp_rate(self, artisan: bool) -> f64 {
        match self {
            Regime::MicroVente | Regime::MicroServices => {
                if artisan {
                    0.003
                } else {
                    0.001
                }
            }
            Regime::MicroBnc | Regime::MicroCipav => 0.002,
            Regime::Reel => 0.0,
        }
    }

    /// Versement libératoire de l'impôt sur le revenu (sur option).
    pub fn liberatoire_rate(self) -> f64 {
        match self {
            Regime::MicroVente => 0.01,
            Regime::MicroServices => 0.017,
            Regime::MicroBnc | Regime::MicroCipav => 0.022,
            Regime::Reel => 0.0,
        }
    }

    /// Abattement forfaitaire pour frais (impôt sur le revenu, régime micro).
    pub fn allowance(self) -> f64 {
        match self {
            Regime::MicroVente => 0.71,
            Regime::MicroServices => 0.50,
            Regime::MicroBnc | Regime::MicroCipav => 0.34,
            Regime::Reel => 0.0,
        }
    }

    /// Plafond de chiffre d'affaires du régime micro (2026-2028).
    pub fn ca_cap_cents(self) -> Option<Cents> {
        match self {
            Regime::MicroVente => Some(203_100_00),
            Regime::MicroServices | Regime::MicroBnc | Regime::MicroCipav => Some(83_600_00),
            Regime::Reel => None,
        }
    }

    /// Franchise en base de TVA : seuil de base et seuil majoré (2026).
    ///
    /// Pas de seuil propre aux travaux immobiliers : le seuil de 25 000 € prévu
    /// par les projets de loi de finances 2025 puis 2026 n'est pas entré en
    /// vigueur (impots.gouv.fr, fiche « Les régimes réservés aux petites
    /// entreprises » 2026). Les travaux du bâtiment sont des prestations de
    /// services (37 500 / 41 250 €) ; un artisan qui fournit les matériaux doit
    /// rester sous 85 000 € au total et 37 500 € de services, ce que juge la
    /// vérification par personne qui additionne ses activités
    /// (BOI-TVA-DECLA-40-10-10-20260701). Vérifié le 05/12/2026.
    pub fn vat_thresholds_cents(self) -> (Cents, Cents) {
        match self {
            Regime::MicroVente => (85_000_00, 93_500_00),
            _ => (37_500_00, 41_250_00),
        }
    }
}

// ------------------------------------------------------------------ données

/// Une activité d'indépendant (une micro-entreprise, une entreprise individuelle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    #[serde(default)]
    pub id: i64,
    pub person_id: i64,
    /// Nom commercial ou description (« Développement web »).
    pub name: String,
    pub regime: Regime,
    /// Activité artisanale (inscrite au registre national des entreprises comme artisan).
    #[serde(default)]
    pub artisan: bool,
    /// Option pour le versement libératoire de l'impôt.
    #[serde(default)]
    pub liberatoire: bool,
    /// Factures avec TVA (sortie de la franchise en base, ou option).
    #[serde(default)]
    pub vat_liable: bool,
    /// Déclaration URSSAF trimestrielle (sinon mensuelle).
    #[serde(default)]
    pub quarterly: bool,
    /// Date de début d'activité : plafonds proratisés l'année de création.
    #[serde(default)]
    pub started_on: Option<NaiveDate>,
    /// Taux de cotisations personnalisé (ACRE, autre taux) : remplace le barème.
    #[serde(default)]
    pub rate_override: Option<f64>,
    /// Au réel : charges de l'activité, en part du chiffre d'affaires.
    #[serde(default)]
    pub expense_rate: Option<f64>,
    #[serde(default)]
    pub archived: bool,
}

impl Activity {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::Invalid(
                "Donne un nom à ton activité (par exemple « Graphisme »).".into(),
            ));
        }
        if let Some(r) = self.rate_override
            && !(0.0..=0.5).contains(&r)
        {
            return Err(Error::Invalid(
                "Taux de cotisations invalide : entre 0 et 50 %.".into(),
            ));
        }
        if let Some(r) = self.expense_rate
            && !(0.0..=0.95).contains(&r)
        {
            return Err(Error::Invalid(
                "Part des charges invalide : entre 0 et 95 %.".into(),
            ));
        }
        if self.liberatoire && !self.regime.is_micro() {
            return Err(Error::Invalid(
                "Le versement libératoire n'existe qu'en micro-entreprise.".into(),
            ));
        }
        Ok(())
    }

    /// Cotisations sociales de l'année d'encaissement.
    pub fn social_rate(&self, year: i32) -> f64 {
        self.rate_override
            .unwrap_or_else(|| self.regime.social_rate(year))
    }

    /// Tout ce qui part à l'URSSAF, en part du chiffre d'affaires (micro).
    pub fn urssaf_rate(&self, year: i32) -> f64 {
        if !self.regime.is_micro() {
            return 0.0;
        }
        self.social_rate(year)
            + self.regime.cfp_rate(self.artisan)
            + if self.liberatoire {
                self.regime.liberatoire_rate()
            } else {
                0.0
            }
    }
}

/// Une facture émise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Invoice {
    #[serde(default)]
    pub id: i64,
    pub activity_id: i64,
    /// Numéro de facture (unique par activité).
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub client: String,
    pub issued_on: Option<NaiveDate>,
    /// Date limite de paiement ; à défaut, 30 jours après l'émission.
    #[serde(default)]
    pub due_on: Option<NaiveDate>,
    /// Montant hors taxes : c'est le chiffre d'affaires.
    pub amount_ht_cents: Cents,
    /// TVA facturée (0 en franchise en base).
    #[serde(default)]
    pub vat_cents: Cents,
    /// Date d'encaissement : c'est elle qui compte pour l'URSSAF et l'impôt.
    #[serde(default)]
    pub paid_on: Option<NaiveDate>,
    #[serde(default)]
    pub note: String,
    /// « saisie » ou « pdf ».
    #[serde(default = "manual")]
    pub source: String,
}

fn manual() -> String {
    "saisie".into()
}

/// État d'une facture à une date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceStatus {
    Payee,
    EnAttente,
    EnRetard,
}

impl Invoice {
    pub fn ttc_cents(&self) -> Cents {
        self.amount_ht_cents + self.vat_cents
    }

    pub fn due(&self) -> Option<NaiveDate> {
        self.due_on.or_else(|| {
            self.issued_on
                .and_then(|d| d.checked_add_days(Days::new(DEFAULT_PAYMENT_DAYS)))
        })
    }

    pub fn status(&self, today: NaiveDate) -> InvoiceStatus {
        if self.paid_on.is_some() {
            InvoiceStatus::Payee
        } else if self.due().is_some_and(|d| d < today) {
            InvoiceStatus::EnRetard
        } else {
            InvoiceStatus::EnAttente
        }
    }

    pub fn validate(&self, today: NaiveDate) -> Result<()> {
        let Some(issued) = self.issued_on else {
            return Err(Error::Invalid("Indique la date de la facture.".into()));
        };
        if self.amount_ht_cents <= 0 {
            return Err(Error::Invalid(
                "Le montant hors taxes doit être positif.".into(),
            ));
        }
        if self.vat_cents < 0 {
            return Err(Error::Invalid("La TVA ne peut pas être négative.".into()));
        }
        if issued > today + Days::new(366) {
            return Err(Error::Invalid("Date de facture trop lointaine.".into()));
        }
        if let Some(p) = self.paid_on {
            if p > today {
                return Err(Error::Invalid("La date d'encaissement est dans le futur : laisse-la vide tant que tu n'as pas été payé.".into()));
            }
        }
        Ok(())
    }

    /// Contrôles de cohérence, jamais bloquants.
    pub fn checks(&self, activity: Option<&Activity>, today: NaiveDate) -> Vec<String> {
        let mut out = self.reading_checks(activity);
        if self.paid_on.is_none() && self.due().is_some_and(|d| d + Days::new(1) < today) {
            out.push("Échéance passée : relance le client. Des pénalités de retard et une indemnité forfaitaire de 40 € sont dues entre professionnels.".into());
        }
        out
    }

    /// Champs indispensables d'une facture importée qui n'ont pas été lus.
    pub fn missing_required(&self) -> Vec<&'static str> {
        let mut out = vec![];
        if self.number.trim().is_empty() {
            out.push("le numéro");
        }
        if self.client.trim().is_empty() {
            out.push("le client");
        }
        if self.issued_on.is_none() {
            out.push("la date");
        }
        if self.amount_ht_cents <= 0 {
            out.push("le montant hors taxes");
        }
        out
    }

    /// Raisons de montrer une facture importée avant de l'enregistrer (champ
    /// indispensable manquant, montant refusé, incohérence de lecture). Une
    /// échéance passée n'en est pas une : c'est un rappel, pas une erreur.
    pub fn to_check(&self, activity: Option<&Activity>, today: NaiveDate) -> Vec<String> {
        let mut out = vec![];
        let missing = self.missing_required();
        if !missing.is_empty() {
            out.push(format!(
                "Pas lu sur la facture : {}.",
                crate::salary::join_fr(&missing)
            ));
        }
        if let Err(e) = self.validate(today) {
            out.push(e.to_string());
        }
        out.extend(self.reading_checks(activity));
        out
    }

    /// Contrôles qui signalent une lecture ou une saisie douteuse.
    fn reading_checks(&self, activity: Option<&Activity>) -> Vec<String> {
        let mut out = vec![];
        if self.number.trim().is_empty() {
            out.push("Sans numéro, la facture n'est pas conforme : la loi impose une numérotation chronologique continue (par exemple 2026-014).".into());
        }
        if self.client.trim().is_empty() {
            out.push(
                "Indique le client : il sert à retrouver le paiement dans tes opérations.".into(),
            );
        }
        if let (Some(i), Some(p)) = (self.issued_on, self.paid_on)
            && p + Days::new(60) < i
        {
            out.push("Encaissée plus de deux mois avant d'être émise : vérifie les dates (un acompte se facture à part).".into());
        }
        if let Some(a) = activity {
            if !a.vat_liable && self.vat_cents > 0 {
                out.push("TVA facturée alors que l'activité est en franchise en base : si tu as dépassé le seuil, coche « Je facture la TVA » dans l'activité.".into());
            }
            if a.vat_liable && self.vat_cents == 0 {
                out.push("Pas de TVA alors que l'activité la facture : normal seulement pour un client à l'étranger ou une prestation exonérée.".into());
            }
            if self.vat_cents > 0 {
                let rate = self.vat_cents as f64 / self.amount_ht_cents.max(1) as f64;
                let known = [0.2, 0.1, 0.055, 0.021, 0.085];
                if !known.iter().any(|k| (rate - k).abs() < 0.004) {
                    out.push(format!("TVA de {:.1} % : les taux français sont 20, 10, 5,5 et 2,1 %. Vérifie le hors taxes et la TVA.", rate * 100.0).replace('.', ","));
                }
            }
        }
        out
    }
}

/// Montant arrondi au centime.
fn c(x: f64) -> Cents {
    x.round() as Cents
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).expect("1er du mois")
}

fn last_of_month(d: NaiveDate) -> NaiveDate {
    first_of(d)
        .checked_add_months(Months::new(1))
        .expect("date")
        - Days::new(1)
}

// ------------------------------------------------------------------ calculs

/// Ce qu'une facture encaissée rapporte, et ce qui part à l'URSSAF.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Split {
    pub revenue_cents: Cents,
    pub social_cents: Cents,
    pub cfp_cents: Cents,
    pub liberatoire_cents: Cents,
    /// Au réel : charges estimées.
    pub expenses_cents: Cents,
    pub net_cents: Cents,
}

impl Split {
    fn add(&mut self, o: Split) {
        self.revenue_cents += o.revenue_cents;
        self.social_cents += o.social_cents;
        self.cfp_cents += o.cfp_cents;
        self.liberatoire_cents += o.liberatoire_cents;
        self.expenses_cents += o.expenses_cents;
        self.net_cents += o.net_cents;
    }
}

/// Répartition d'un chiffre d'affaires encaissé une année donnée.
pub fn split(a: &Activity, revenue: Cents, year: i32) -> Split {
    let r = revenue as f64;
    if a.regime.is_micro() {
        let social = c(r * a.social_rate(year));
        let cfp = c(r * a.regime.cfp_rate(a.artisan));
        let lib = if a.liberatoire {
            c(r * a.regime.liberatoire_rate())
        } else {
            0
        };
        Split {
            revenue_cents: revenue,
            social_cents: social,
            cfp_cents: cfp,
            liberatoire_cents: lib,
            expenses_cents: 0,
            net_cents: revenue - social - cfp - lib,
        }
    } else {
        let expenses = c(r * a.expense_rate.unwrap_or(0.0));
        let base = (revenue - expenses).max(0) as f64;
        let social = c(base * a.rate_override.unwrap_or(REAL_SOCIAL_RATE));
        Split {
            revenue_cents: revenue,
            social_cents: social,
            cfp_cents: 0,
            liberatoire_cents: 0,
            expenses_cents: expenses,
            net_cents: revenue - expenses - social,
        }
    }
}

/// Revenu imposable au barème d'une année de chiffre d'affaires (0 avec le
/// versement libératoire, l'impôt étant déjà payé ; le revenu professionnel
/// sert alors au taux effectif), et revenu professionnel retenu pour le
/// plafond PER.
pub fn taxable(a: &Activity, revenue: Cents, year: i32) -> (Cents, Cents) {
    if revenue <= 0 {
        return (0, 0);
    }
    let pro = if a.regime.is_micro() {
        let allowance = c(revenue as f64 * a.regime.allowance()).max(MICRO_MIN_ALLOWANCE_CENTS);
        (revenue - allowance).max(0)
    } else {
        let s = split(a, revenue, year);
        (revenue - s.expenses_cents - s.social_cents).max(0)
    };
    (if a.liberatoire { 0 } else { pro }, pro)
}

/// Plafond Madelin (PER, article 154 bis, indépendant au réel) : 10 % du
/// bénéfice dans la limite de 8 PASS, plus 15 % de la part entre 1 et 8 PASS ;
/// au minimum 10 % du PASS.
pub fn madelin_ceiling(profit: Cents) -> Cents {
    let p = profit.max(0) as f64;
    let pass = PASS_CENTS as f64;
    let base = p.min(8.0 * pass) * 0.10;
    let extra = (p.min(8.0 * pass) - pass).max(0.0) * 0.15;
    c((base + extra).max(pass * 0.10))
}

/// Période de déclaration URSSAF (micro) : ce qui est à déclarer, et quand.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Declaration {
    pub activity_id: i64,
    /// « novembre 2026 » ou « 3e trimestre 2026 ».
    pub label: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Date limite de déclaration et de paiement.
    pub deadline: NaiveDate,
    pub revenue_cents: Cents,
    pub due_cents: Cents,
    /// Période en cours (pas encore close) : montant provisoire.
    pub running: bool,
}

const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// Période (mois ou trimestre) qui contient `d`.
fn period_of(a: &Activity, d: NaiveDate) -> (NaiveDate, NaiveDate, String) {
    if a.quarterly {
        let q = (d.month() - 1) / 3;
        let from = NaiveDate::from_ymd_opt(d.year(), q * 3 + 1, 1).expect("date");
        let to = last_of_month(from.checked_add_months(Months::new(2)).expect("date"));
        let label = format!(
            "{} trimestre {}",
            if q == 0 {
                "1er".to_string()
            } else {
                format!("{}e", q + 1)
            },
            d.year()
        );
        (from, to, label)
    } else {
        let from = first_of(d);
        (
            from,
            last_of_month(d),
            format!("{} {}", MONTHS_FR[d.month0() as usize], d.year()),
        )
    }
}

/// Déclaration de la dernière période close (tant que sa date limite n'est pas
/// passée) et de la période en cours.
pub fn declarations(a: &Activity, invoices: &[&Invoice], today: NaiveDate) -> Vec<Declaration> {
    if !a.regime.is_micro() {
        return vec![];
    }
    let (cur_from, _, _) = period_of(a, today);
    let prev_day = cur_from - Days::new(1);
    let mut out = vec![];
    for (day, running) in [(prev_day, false), (today, true)] {
        let (from, to, label) = period_of(a, day);
        let revenue: Cents = invoices
            .iter()
            .filter(|i| i.paid_on.is_some_and(|p| p >= from && p <= to))
            .map(|i| i.amount_ht_cents)
            .sum();
        // Déclaration (et paiement) au plus tard le dernier jour du mois qui suit la période.
        let deadline = last_of_month(to + Days::new(1));
        // Période close dont la date limite est passée : déjà déclarée.
        if a.started_on.is_some_and(|s| s > to) || (!running && today > deadline) {
            continue;
        }
        out.push(Declaration {
            activity_id: a.id,
            label,
            from,
            to,
            deadline,
            revenue_cents: revenue,
            due_cents: c(revenue as f64 * a.urssaf_rate(day.year())),
            running,
        });
    }
    out
}

/// Cotisations URSSAF déjà dues et pas encore payées, pour les personnes
/// données : celles de la période en cours (factures déjà encaissées) et celles
/// de la période close dont la date limite n'est pas passée, sauf si un
/// prélèvement URSSAF (hors CESU) est passé depuis sa fin. Cet argent est promis :
/// il sort du « vrai disponible » (audit métier v10).
pub fn unpaid_dues(
    activities: &[Activity],
    invoices: &[Invoice],
    persons: &[i64],
    payments: &[(NaiveDate, &str)],
    today: NaiveDate,
) -> Cents {
    let paid_after = |d: NaiveDate| {
        payments.iter().any(|(date, label)| {
            let l = label.to_uppercase();
            *date > d && l.contains("URSSAF") && !l.contains("CESU")
        })
    };
    activities
        .iter()
        .filter(|a| !a.archived && persons.contains(&a.person_id))
        .flat_map(|a| {
            let mine: Vec<&Invoice> = invoices.iter().filter(|i| i.activity_id == a.id).collect();
            declarations(a, &mine, today)
        })
        .filter(|d| d.running || !paid_after(d.to))
        .map(|d| d.due_cents)
        .sum()
}

/// Point d'attention (plafond, TVA, retard de paiement…).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alert {
    /// « info », « attention » ou « urgent ».
    pub level: String,
    pub activity_id: Option<i64>,
    /// « plafond », « tva », « tva_due » (TVA déjà due : rappel), « retard » ou « urssaf ».
    pub kind: String,
    pub title: String,
    pub text: String,
}

/// Chiffres d'une activité sur l'année civile en cours.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActivityStat {
    pub activity_id: i64,
    pub person_id: i64,
    pub year: i32,
    /// Chiffre d'affaires encaissé depuis le 1er janvier.
    pub revenue_ytd_cents: Cents,
    /// Projection sur l'année au rythme actuel.
    pub revenue_projected_cents: Cents,
    /// Plafond micro, proratisé l'année de création.
    pub ca_cap_cents: Option<Cents>,
    pub vat_threshold_cents: Option<Cents>,
    pub vat_threshold_major_cents: Option<Cents>,
    /// Factures émises et pas encore payées.
    pub unpaid_cents: Cents,
    pub unpaid_count: u32,
    pub overdue_count: u32,
    /// Ce que l'URSSAF prélève, en part du chiffre d'affaires (taux de l'année).
    pub urssaf_rate: f64,
    /// Au réel : plafond Madelin estimé sur le bénéfice de l'année.
    pub madelin_ceiling_cents: Option<Cents>,
    pub declarations: Vec<Declaration>,
}

/// Un mois d'encaissements.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthStat {
    pub month: String,
    #[serde(flatten)]
    pub split: Split,
    /// Factures émises ce mois-ci (hors taxes), payées ou non.
    pub invoiced_cents: Cents,
}

/// Une année d'encaissements.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct YearStat {
    pub year: i32,
    #[serde(flatten)]
    pub split: Split,
    pub invoices: u32,
    /// Revenu imposable au barème (après abattement, hors versement libératoire).
    pub taxable_cents: Cents,
    /// Revenu professionnel (plafond PER).
    pub professional_cents: Cents,
    /// Mois avec au moins un encaissement.
    pub months: u32,
}

/// Revenu d'indépendant d'une personne, pour le budget, l'impôt et le PER.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonStat {
    pub person_id: i64,
    /// Net mensuel moyen (après URSSAF et versement libératoire) sur 12 mois,
    /// ou depuis le premier encaissement si l'activité est plus récente.
    pub net_monthly_cents: Cents,
    /// Mois pris en compte dans la moyenne.
    pub months: u32,
    /// Revenu imposable au barème sur l'année de référence.
    pub taxable_cents: Cents,
    pub professional_cents: Cents,
    /// Impôt déjà payé par le versement libératoire sur l'année de référence.
    pub liberatoire_cents: Cents,
    /// Revenu après abattement des activités au versement libératoire : hors
    /// barème, mais ajouté aux autres revenus pour le taux effectif.
    pub liberatoire_base_cents: Cents,
    /// « 2025 » ou « 12 derniers mois ».
    pub basis: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FreelanceReport {
    pub activities: Vec<ActivityStat>,
    pub months: Vec<MonthStat>,
    pub years: Vec<YearStat>,
    pub persons: Vec<PersonStat>,
    pub alerts: Vec<Alert>,
    pub invoices: u32,
}

fn active_months(a: &Activity, invoices: &[&Invoice]) -> Option<NaiveDate> {
    let first_paid = invoices.iter().filter_map(|i| i.paid_on).min();
    match (a.started_on, first_paid) {
        (Some(s), Some(p)) => Some(s.min(p)),
        (s, p) => s.or(p),
    }
}

/// Analyse des factures des activités du périmètre.
pub fn report(
    activities: &[Activity],
    invoices: &[Invoice],
    persons: &[i64],
    today: NaiveDate,
) -> FreelanceReport {
    let acts: Vec<&Activity> = activities
        .iter()
        .filter(|a| persons.contains(&a.person_id))
        .collect();
    let ids: BTreeSet<i64> = acts.iter().map(|a| a.id).collect();
    let by_act =
        |id: i64| -> Vec<&Invoice> { invoices.iter().filter(|i| i.activity_id == id).collect() };
    let year = today.year();
    let mut stats = vec![];
    let mut alerts = vec![];
    let mut months: BTreeMap<String, MonthStat> = BTreeMap::new();
    let mut years: BTreeMap<i32, YearStat> = BTreeMap::new();
    let mut per_person: BTreeMap<i64, Vec<&Activity>> = BTreeMap::new();
    let mut sums: Vec<Sums> = vec![];

    for a in &acts {
        per_person.entry(a.person_id).or_default().push(a);
        let inv = by_act(a.id);
        // Mois et années d'encaissement
        let mut by_month: BTreeMap<String, Cents> = BTreeMap::new();
        for i in &inv {
            if let Some(p) = i.paid_on {
                *by_month.entry(month_key(p)).or_default() += i.amount_ht_cents;
            }
            if let Some(d) = i.issued_on {
                let m = months.entry(month_key(d)).or_insert_with(|| MonthStat {
                    month: month_key(d),
                    split: Split::default(),
                    invoiced_cents: 0,
                });
                m.invoiced_cents += i.amount_ht_cents;
                years
                    .entry(d.year())
                    .or_insert_with(|| YearStat {
                        year: d.year(),
                        split: Split::default(),
                        invoices: 0,
                        taxable_cents: 0,
                        professional_cents: 0,
                        months: 0,
                    })
                    .invoices += 1;
            }
        }
        let mut by_year: BTreeMap<i32, Cents> = BTreeMap::new();
        for (m, rev) in &by_month {
            let y: i32 = m[..4].parse().unwrap_or(year);
            let s = split(a, *rev, y);
            months
                .entry(m.clone())
                .or_insert_with(|| MonthStat {
                    month: m.clone(),
                    split: Split::default(),
                    invoiced_cents: 0,
                })
                .split
                .add(s);
            *by_year.entry(y).or_default() += rev;
        }
        for (y, rev) in &by_year {
            let e = years.entry(*y).or_insert_with(|| YearStat {
                year: *y,
                split: Split::default(),
                invoices: 0,
                taxable_cents: 0,
                professional_cents: 0,
                months: 0,
            });
            e.split.add(split(a, *rev, *y));
            let (t, p) = taxable(a, *rev, *y);
            e.taxable_cents += t;
            e.professional_cents += p;
        }

        // Année en cours : plafonds
        let ytd = by_year.get(&year).copied().unwrap_or(0);
        let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).expect("date");
        let dec31 = NaiveDate::from_ymd_opt(year, 12, 31).expect("date");
        let start = a.started_on.filter(|s| *s > jan1 && *s <= dec31);
        let days_in_year = (dec31 - jan1).num_days() as f64 + 1.0;
        let elapsed_from = start.unwrap_or(jan1);
        let elapsed = ((today - elapsed_from).num_days() as f64 + 1.0).max(30.0);
        let remaining_span = ((dec31 - elapsed_from).num_days() as f64 + 1.0).max(1.0);
        let projected = if today >= dec31 {
            ytd
        } else {
            c(ytd as f64 * (remaining_span / elapsed).max(1.0))
        };
        let prorata = start.map_or(1.0, |s| {
            ((dec31 - s).num_days() as f64 + 1.0) / days_in_year
        });
        let cap = a.regime.ca_cap_cents().map(|x| c(x as f64 * prorata));
        let (vat, vat_major) = a.regime.vat_thresholds_cents();
        let (vat, vat_major) = if a.vat_liable {
            (None, None)
        } else {
            (
                Some(c(vat as f64 * prorata)),
                Some(c(vat_major as f64 * prorata)),
            )
        };
        let unpaid: Vec<&&Invoice> = inv.iter().filter(|i| i.paid_on.is_none()).collect();
        let overdue = unpaid
            .iter()
            .filter(|i| i.status(today) == InvoiceStatus::EnRetard)
            .count() as u32;
        let madelin =
            (!a.regime.is_micro()).then(|| madelin_ceiling(taxable(a, projected, year).1));
        let declarations = declarations(a, &inv, today);

        let name = a.name.trim();
        // Plafonds micro et franchise de TVA : jugés plus bas, par personne.
        let prev_year = year - 1;
        let prev_start = a.started_on.filter(|s| s.year() == prev_year);
        let prev_prorata = prev_start.map_or(1.0, |s| {
            let pdec31 = NaiveDate::from_ymd_opt(prev_year, 12, 31).expect("date");
            let pjan1 = NaiveDate::from_ymd_opt(prev_year, 1, 1).expect("date");
            ((pdec31 - s).num_days() as f64 + 1.0) / ((pdec31 - pjan1).num_days() as f64 + 1.0)
        });
        let existed_prev = a.started_on.is_none_or(|s| s.year() <= prev_year);
        sums.push(Sums {
            person_id: a.person_id,
            activity_id: a.id,
            name: name.to_string(),
            regime: a.regime,
            vat_liable: a.vat_liable,
            ytd,
            projected,
            prev: if existed_prev {
                by_year.get(&prev_year).copied().unwrap_or(0)
            } else {
                0
            },
            prorata,
            prev_prorata,
        });
        if overdue > 0 {
            let amount: Cents = unpaid
                .iter()
                .filter(|i| i.status(today) == InvoiceStatus::EnRetard)
                .map(|i| i.ttc_cents())
                .sum();
            alerts.push(Alert {
                level: "attention".into(),
                activity_id: Some(a.id),
                kind: "retard".into(),
                title: format!("{name} : {} en retard de paiement", if overdue > 1 { format!("{overdue} factures") } else { "1 facture".into() }),
                text: format!("{} à relancer. Entre professionnels, des pénalités de retard et une indemnité forfaitaire de 40 € par facture sont dues.", euros(amount)),
            });
        }
        if let Some(d) = declarations
            .iter()
            .find(|d| !d.running && d.revenue_cents > 0)
            && today <= d.deadline
            && (d.deadline - today).num_days() <= 31
        {
            alerts.push(Alert {
                    level: "info".into(),
                    activity_id: Some(a.id),
                    kind: "urssaf".into(),
                    title: format!("{name} : déclaration URSSAF de {} avant le {}", d.label, d.deadline.format("%d/%m")),
                    text: format!("Déclare {} encaissés sur autoentrepreneur.urssaf.fr ; environ {} seront prélevés.", euros(d.revenue_cents), euros(d.due_cents)),
                });
        }

        stats.push(ActivityStat {
            activity_id: a.id,
            person_id: a.person_id,
            year,
            revenue_ytd_cents: ytd,
            revenue_projected_cents: projected,
            ca_cap_cents: cap,
            vat_threshold_cents: vat,
            vat_threshold_major_cents: vat_major,
            unpaid_cents: unpaid.iter().map(|i| i.ttc_cents()).sum(),
            unpaid_count: unpaid.len() as u32,
            overdue_count: overdue,
            urssaf_rate: a.urssaf_rate(year),
            madelin_ceiling_cents: madelin,
            declarations,
        });
    }
    let mut person_alerts = thresholds_alerts(&sums, year);
    person_alerts.append(&mut alerts);
    let alerts = person_alerts;
    for (_, y) in years.iter_mut() {
        y.months = months
            .values()
            .filter(|m| m.month.starts_with(&y.year.to_string()) && m.split.revenue_cents > 0)
            .count() as u32;
    }

    let persons_out = per_person
        .iter()
        .filter_map(|(pid, acts)| person_stat(*pid, acts, invoices, today))
        .collect();
    FreelanceReport {
        activities: stats,
        months: months.into_values().collect(),
        years: years.into_values().collect(),
        persons: persons_out,
        alerts,
        invoices: invoices
            .iter()
            .filter(|i| ids.contains(&i.activity_id))
            .count() as u32,
    }
}

/// Encaissements d'une activité, pour juger les seuils par personne.
struct Sums {
    person_id: i64,
    activity_id: i64,
    name: String,
    regime: Regime,
    vat_liable: bool,
    ytd: Cents,
    projected: Cents,
    /// Chiffre d'affaires de l'an dernier.
    prev: Cents,
    /// Prorata de l'année en cours (activité créée cette année).
    prorata: f64,
    /// Prorata de l'an dernier (activité créée l'an dernier).
    prev_prorata: f64,
}

/// Total et part « services » (tout sauf la vente) d'un montant par activité.
fn total_and_services(group: &[&Sums], f: impl Fn(&Sums) -> Cents) -> (Cents, Cents) {
    let total = group.iter().map(|s| f(s)).sum();
    let services = group
        .iter()
        .filter(|s| s.regime != Regime::MicroVente)
        .map(|s| f(s))
        .sum();
    (total, services)
}

/// Dépasse un seuil global (vente) ou le seuil des services, ou les deux.
fn over(amount: (Cents, Cents), caps: (Cents, Cents), has_sales: bool) -> Option<Cents> {
    let (total, services) = amount;
    let (cap_total, cap_services) = caps;
    // Sans vente, tout le chiffre d'affaires relève du seuil des services.
    let services = if has_sales { services } else { total };
    if has_sales && total > cap_total {
        Some(cap_total)
    } else if services > cap_services {
        Some(cap_services)
    } else {
        None
    }
}

/// Plafonds micro et franchise de TVA : une entreprise individuelle est un seul
/// assujetti, les seuils s'apprécient donc par personne, toutes activités
/// confondues (activités mixtes : seuil de la vente pour le total, dont celui
/// des services au plus pour les services). La franchise suppose aussi un
/// chiffre d'affaires de l'an dernier sous le seuil de base (art. 293 B,
/// version 2025) : sinon la TVA est due dès le 1er janvier.
fn thresholds_alerts(sums: &[Sums], year: i32) -> Vec<Alert> {
    let mut out = vec![];
    let persons: BTreeSet<i64> = sums.iter().map(|s| s.person_id).collect();
    for pid in persons {
        let all: Vec<&Sums> = sums.iter().filter(|s| s.person_id == pid).collect();
        let names = |g: &[&Sums]| {
            g.iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(" + ")
        };
        // Plafond du régime micro
        let micro: Vec<&Sums> = all
            .iter()
            .copied()
            .filter(|s| s.regime.is_micro())
            .collect();
        if !micro.is_empty() {
            let has_sales = micro.iter().any(|s| s.regime == Regime::MicroVente);
            let prorata = micro.iter().map(|s| s.prorata).fold(0.0, f64::max);
            let caps = (c(203_100_00f64 * prorata), c(83_600_00f64 * prorata));
            let name = names(&micro);
            let id = Some(micro[0].activity_id);
            let ytd = total_and_services(&micro, |s| s.ytd);
            let projected = total_and_services(&micro, |s| s.projected);
            if let Some(cap) = over(ytd, caps, has_sales) {
                out.push(Alert {
                    level: "urgent".into(),
                    activity_id: id,
                    kind: "plafond".into(),
                    title: format!("{name} : plafond de la micro-entreprise dépassé"),
                    text: format!("{} encaissés en {year}, pour un plafond de {}. Une année de dépassement est tolérée : si tu le dépasses aussi l'an prochain, tu passes au régime réel au 1er janvier suivant. Parles-en à un expert-comptable.", euros(ytd.0), euros(cap)),
                });
            } else if let Some(cap) = over(projected, caps, has_sales) {
                out.push(Alert {
                    level: "attention".into(),
                    activity_id: id,
                    kind: "plafond".into(),
                    title: format!("{name} : plafond micro en vue"),
                    text: format!("Au rythme actuel, environ {} encaissés en {year}, pour un plafond de {}. Une année de dépassement est tolérée, deux font passer au réel.", euros(projected.0), euros(cap)),
                });
            }
        }
        // Franchise de TVA : chiffre d'affaires de toutes les activités de la personne
        if all.iter().all(|s| s.vat_liable) {
            continue;
        }
        let free: Vec<&Sums> = all.iter().copied().filter(|s| !s.vat_liable).collect();
        let name = names(&free);
        let id = Some(free[0].activity_id);
        let has_sales = all.iter().any(|s| s.regime == Regime::MicroVente);
        let prorata = all.iter().map(|s| s.prorata).fold(0.0, f64::max);
        let prev_prorata = all.iter().map(|s| s.prev_prorata).fold(0.0, f64::max);
        let (sales, services) = (
            Regime::MicroVente.vat_thresholds_cents(),
            Regime::MicroBnc.vat_thresholds_cents(),
        );
        let base = (c(sales.0 as f64 * prorata), c(services.0 as f64 * prorata));
        let major = (c(sales.1 as f64 * prorata), c(services.1 as f64 * prorata));
        let prev_base = (
            c(sales.0 as f64 * prev_prorata),
            c(services.0 as f64 * prev_prorata),
        );
        let ytd = total_and_services(&all, |s| s.ytd);
        let projected = total_and_services(&all, |s| s.projected);
        let prev = total_and_services(&all, |s| s.prev);
        if let Some(v) = over(prev, prev_base, has_sales) {
            out.push(Alert {
                level: "urgent".into(),
                activity_id: id,
                kind: "tva_due".into(),
                title: format!("{name} : TVA due depuis le 1er janvier"),
                text: format!(
                    "{} encaissés en {}, au-delà de {} : la franchise s'arrête au 1er janvier {year}. Tes factures de l'année doivent porter la TVA : demande un numéro de TVA à ton service des impôts des entreprises, coche « Je facture la TVA » et fais le point avec un expert-comptable sur la TVA déjà encaissée sans être facturée.",
                    euros(prev.0),
                    year - 1,
                    euros(v)
                ),
            });
        } else if let Some(vm) = over(ytd, major, has_sales) {
            out.push(Alert {
                level: "urgent".into(),
                activity_id: id,
                kind: "tva_due".into(),
                title: format!("{name} : TVA due dès maintenant"),
                text: format!("{} encaissés en {year}, au-delà du seuil majoré de {} : la TVA est due sur tes factures depuis le jour du dépassement. Demande un numéro de TVA à ton service des impôts des entreprises et coche « Je facture la TVA ».", euros(ytd.0), euros(vm)),
            });
        } else if let Some(v) = over(ytd, base, has_sales) {
            let vm = over((Cents::MAX / 2, Cents::MAX / 2), major, has_sales).unwrap_or(0);
            out.push(Alert {
                level: "attention".into(),
                activity_id: id,
                kind: "tva".into(),
                title: format!("{name} : seuil de TVA dépassé"),
                text: format!("{} encaissés en {year}, au-delà de {} : tu factureras la TVA à partir du 1er janvier. Si tu dépasses {} d'ici là, c'est dès le jour du dépassement.", euros(ytd.0), euros(v), euros(vm)),
            });
        } else if let Some(v) = over(projected, base, has_sales) {
            out.push(Alert {
                level: "info".into(),
                activity_id: id,
                kind: "tva".into(),
                title: format!("{name} : seuil de TVA en vue"),
                text: format!("Au rythme actuel, environ {} encaissés en {year} pour un seuil de franchise de {}. Au-delà, tes prix devront inclure 20 % de TVA (ou ta marge baissera).", euros(projected.0), euros(v)),
            });
        }
    }
    out
}

/// Revenu d'une personne : moyenne mensuelle nette, revenu imposable et professionnel.
fn person_stat(
    pid: i64,
    acts: &[&Activity],
    invoices: &[Invoice],
    today: NaiveDate,
) -> Option<PersonStat> {
    let window_start = first_of(today)
        .checked_sub_months(Months::new(11))
        .expect("date");
    let mut net = 0;
    let mut first: Option<NaiveDate> = None;
    let mut any = false;
    // Année de référence : l'an dernier si l'activité existait déjà au 1er février, sinon 12 mois glissants.
    let last_year = today.year() - 1;
    let ref_start = NaiveDate::from_ymd_opt(last_year, 2, 1).expect("date");
    let mut full_last_year = true;
    let (mut tax_ly, mut pro_ly, mut lib_ly, mut base_ly) = (0, 0, 0, 0);
    let (mut tax_12, mut pro_12, mut lib_12, mut base_12) = (0, 0, 0, 0);
    for a in acts {
        let inv: Vec<&Invoice> = invoices.iter().filter(|i| i.activity_id == a.id).collect();
        if inv.iter().all(|i| i.paid_on.is_none()) {
            continue;
        }
        any = true;
        let start = active_months(a, &inv);
        if let Some(s) = start {
            first = Some(first.map_or(s, |f: NaiveDate| f.min(s)));
        }
        if start.is_none_or(|s| s > ref_start) {
            full_last_year = false;
        }
        // 12 derniers mois, mois par mois (taux de l'année d'encaissement)
        let mut by_month: BTreeMap<NaiveDate, Cents> = BTreeMap::new();
        for i in &inv {
            if let Some(p) = i.paid_on.filter(|p| *p >= window_start && *p <= today) {
                *by_month.entry(first_of(p)).or_default() += i.amount_ht_cents;
            }
        }
        let rev12: Cents = by_month.values().sum();
        for (m, rev) in &by_month {
            net += split(a, *rev, m.year()).net_cents;
        }
        let (t, p) = taxable(a, rev12, today.year());
        tax_12 += t;
        pro_12 += p;
        lib_12 += split(a, rev12, today.year()).liberatoire_cents;
        if a.liberatoire {
            base_12 += p;
        }
        let rev_ly: Cents = inv
            .iter()
            .filter(|i| i.paid_on.is_some_and(|p| p.year() == last_year))
            .map(|i| i.amount_ht_cents)
            .sum();
        let (t, p) = taxable(a, rev_ly, last_year);
        tax_ly += t;
        pro_ly += p;
        lib_ly += split(a, rev_ly, last_year).liberatoire_cents;
        if a.liberatoire {
            base_ly += p;
        }
    }
    if !any {
        return None;
    }
    let since = first
        .map(|f| first_of(f).max(window_start))
        .unwrap_or(window_start);
    let months =
        (((today.year() - since.year()) * 12 + today.month() as i32 - since.month() as i32) + 1)
            .clamp(1, 12) as u32;
    let (taxable_cents, professional_cents, liberatoire_cents, liberatoire_base_cents, basis) =
        if full_last_year {
            (tax_ly, pro_ly, lib_ly, base_ly, last_year.to_string())
        } else {
            // Activité récente : 12 derniers mois, ramenés à l'année.
            let f = 12.0 / months as f64;
            (
                c(tax_12 as f64 * f),
                c(pro_12 as f64 * f),
                c(lib_12 as f64 * f),
                c(base_12 as f64 * f),
                if months < 12 {
                    format!("{months} derniers mois, ramenés à l'année")
                } else {
                    "12 derniers mois".into()
                },
            )
        };
    Some(PersonStat {
        person_id: pid,
        net_monthly_cents: c(net as f64 / months as f64),
        months,
        taxable_cents,
        professional_cents,
        liberatoire_cents,
        liberatoire_base_cents,
        basis,
    })
}

/// Revenu imposable au barème et revenu professionnel par personne (impôt, PER).
pub fn income_by_person(
    activities: &[Activity],
    invoices: &[Invoice],
    today: NaiveDate,
) -> BTreeMap<i64, PersonStat> {
    let ids: Vec<i64> = activities
        .iter()
        .map(|a| a.person_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    report(activities, invoices, &ids, today)
        .persons
        .into_iter()
        .map(|p| (p.person_id, p))
        .collect()
}

/// Net mensuel que suit la ligne de budget d'une personne.
pub fn linked_monthly(
    activities: &[Activity],
    invoices: &[Invoice],
    person_id: i64,
    today: NaiveDate,
) -> Option<Cents> {
    let acts: Vec<&Activity> = activities
        .iter()
        .filter(|a| a.person_id == person_id)
        .collect();
    person_stat(person_id, &acts, invoices, today).map(|p| p.net_monthly_cents)
}

// ------------------------------------------------------------------ paiements

/// Opération bancaire candidate au paiement d'une facture.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaymentMatch {
    pub invoice_id: i64,
    pub operation_id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
}

/// Opération bancaire réduite à ce qui sert au rapprochement.
#[derive(Debug, Clone)]
pub struct Credit<'a> {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: &'a str,
    pub amount_cents: Cents,
}

/// Retrouve dans les opérations le virement qui paie chaque facture en
/// attente : même montant TTC, reçu après l'émission et dans les 6 mois ; le
/// nom du client dans le libellé départage. Une opération ne sert qu'une fois.
pub fn match_payments(invoices: &[Invoice], credits: &[Credit<'_>]) -> Vec<PaymentMatch> {
    use crate::import::text::normalize;
    let mut used: BTreeSet<i64> = BTreeSet::new();
    let mut out = vec![];
    let mut pending: Vec<&Invoice> = invoices
        .iter()
        .filter(|i| i.paid_on.is_none() && i.issued_on.is_some())
        .collect();
    pending.sort_by_key(|i| i.issued_on);
    for inv in pending {
        let issued = inv.issued_on.expect("filtré");
        let limit = issued + Days::new(183);
        let client = normalize(&inv.client);
        let words: Vec<&str> = client.split(' ').filter(|w| w.len() >= 3).collect();
        let best = credits
            .iter()
            .filter(|op| {
                !used.contains(&op.id)
                    && op.amount_cents == inv.ttc_cents()
                    && op.date >= issued
                    && op.date <= limit
            })
            .max_by_key(|op| {
                let l = normalize(op.label);
                let hits = words.iter().filter(|w| l.contains(**w)).count() as i64;
                (hits, -(op.date - issued).num_days())
            });
        if let Some(op) = best {
            used.insert(op.id);
            out.push(PaymentMatch {
                invoice_id: inv.id,
                operation_id: op.id,
                account_id: op.account_id,
                date: op.date,
                label: op.label.to_string(),
                amount_cents: op.amount_cents,
            });
        }
    }
    out
}
