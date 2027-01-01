//! Self-employment income: activities (micro-entreprise or entreprise
//! individuelle under the real regime) and issued invoices.
//!
//! A micro-entreprise declares its **collected** revenue (payment date, not
//! issue date), excluding VAT. URSSAF contributions, the professional training
//! contribution (CFP) and, optionally, the versement libératoire (flat
//! withholding of income tax) are percentages of that revenue.
//!
//! Invoices are the single source of self-employment income: the budget's
//! "Revenu d'indépendant" line can follow them
//! (`IncomeLine::from_invoices`), income tax and the PER ceiling start from
//! the taxable income computed here.

pub mod pdf;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Cents;
use crate::salary::euros;

// ------------------------------------------------------------------ scales

/// Minimum allowance of the micro regime (income tax).
pub const MICRO_MIN_ALLOWANCE_CENTS: Cents = 305_00;
/// Default payment term when the invoice has no due date (30 days,
/// article L441-10 of the code de commerce).
pub const DEFAULT_PAYMENT_DAYS: u64 = 30;
/// Real regime: social contributions of a self-employed person, as a share of
/// profit before contributions. Order of magnitude (≈ 45 % of income after contributions).
pub const REAL_SOCIAL_RATE: f64 = 0.31;

/// Tax regime of the activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Regime {
    /// Micro-entreprise: sale of goods, catering, accommodation (BIC).
    #[serde(rename = "micro_vente")]
    MicroSales,
    /// Micro-entreprise: commercial or craft services (BIC).
    MicroServices,
    /// Micro-entreprise: liberal profession (BNC), affiliated with the self-employed social security scheme.
    #[default]
    MicroBnc,
    /// Micro-entreprise: regulated liberal profession affiliated with the Cipav.
    MicroCipav,
    /// Entreprise individuelle under the real regime (BIC or BNC, déclaration contrôlée).
    #[serde(rename = "reel")]
    Real,
}

impl Regime {
    pub fn is_micro(self) -> bool {
        self != Regime::Real
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Regime::MicroSales => "micro_vente",
            Regime::MicroServices => "micro_services",
            Regime::MicroBnc => "micro_bnc",
            Regime::MicroCipav => "micro_cipav",
            Regime::Real => "reel",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "micro_vente" => Regime::MicroSales,
            "micro_services" => Regime::MicroServices,
            "micro_bnc" => Regime::MicroBnc,
            "micro_cipav" => Regime::MicroCipav,
            "reel" => Regime::Real,
            _ => return None,
        })
    }

    /// Social contributions as a share of revenue, on the day of collection
    /// (URSSAF scales). Rates changed during the year twice: 1 October 2022
    /// (décret n° 2022-1529) and, for liberal professions, 1 July 2024 (décret
    /// n° 2024-484). 2025 to 2027: entreprendre.service-public.gouv.fr F36232.
    pub fn social_rate(self, on: NaiveDate) -> f64 {
        let from = |y, m| on >= NaiveDate::from_ymd_opt(y, m, 1).expect("date");
        match self {
            Regime::MicroSales if from(2022, 10) => 0.123,
            Regime::MicroSales => 0.128,
            Regime::MicroServices if from(2022, 10) => 0.212,
            Regime::MicroServices => 0.22,
            Regime::MicroBnc if from(2026, 1) => 0.256,
            Regime::MicroBnc if from(2025, 1) => 0.246,
            Regime::MicroBnc if from(2024, 7) => 0.231,
            Regime::MicroBnc if from(2022, 10) => 0.211,
            Regime::MicroBnc => 0.22,
            Regime::MicroCipav if from(2024, 7) => 0.232,
            Regime::MicroCipav if from(2022, 10) => 0.212,
            Regime::MicroCipav => 0.222,
            Regime::Real => 0.0,
        }
    }

    /// Chamber tax of traders and craftsmen, collected with the contributions
    /// above €5,000 of yearly revenue (justice.fr, "Taxes pour frais de chambre
    /// consulaire du micro-entrepreneur", rates outside Alsace-Moselle).
    pub fn chamber_rate(self, artisan: bool) -> f64 {
        match (self, artisan) {
            (Regime::MicroServices, true) => 0.0048,
            (Regime::MicroSales, true) => 0.0022,
            (Regime::MicroServices, false) => 0.00044,
            (Regime::MicroSales, false) => 0.00015,
            _ => 0.0,
        }
    }

    /// Professional training contribution: 0.1 % trader, 0.3 %
    /// craftsman, 0.2 % liberal profession.
    pub fn cfp_rate(self, artisan: bool) -> f64 {
        match self {
            Regime::MicroSales | Regime::MicroServices => {
                if artisan {
                    0.003
                } else {
                    0.001
                }
            }
            Regime::MicroBnc | Regime::MicroCipav => 0.002,
            Regime::Real => 0.0,
        }
    }

    /// Versement libératoire of income tax (optional).
    pub fn liberatoire_rate(self) -> f64 {
        match self {
            Regime::MicroSales => 0.01,
            Regime::MicroServices => 0.017,
            Regime::MicroBnc | Regime::MicroCipav => 0.022,
            Regime::Real => 0.0,
        }
    }

    /// Flat-rate allowance for expenses (income tax, micro regime).
    pub fn allowance(self) -> f64 {
        match self {
            Regime::MicroSales => 0.71,
            Regime::MicroServices => 0.50,
            Regime::MicroBnc | Regime::MicroCipav => 0.34,
            Regime::Real => 0.0,
        }
    }

    /// Revenue ceiling of the micro regime (2026-2028).
    pub fn revenue_cap_cents(self) -> Option<Cents> {
        match self {
            Regime::MicroSales => Some(203_100_00),
            Regime::MicroServices | Regime::MicroBnc | Regime::MicroCipav => Some(83_600_00),
            Regime::Real => None,
        }
    }

    /// VAT franchise en base (VAT exemption): base threshold and increased threshold (2026).
    ///
    /// No specific threshold for building works: the €25,000 threshold planned
    /// by the 2025 then 2026 finance bills did not come into force
    /// (impots.gouv.fr, "Les régimes réservés aux petites entreprises" sheet
    /// 2026). Building works are services (€37,500 / €41,250); a craftsman
    /// who supplies the materials must stay under €85,000 in total and €37,500
    /// of services, which is assessed by the per-person check that adds up
    /// their activities
    /// (BOI-TVA-DECLA-40-10-10-20260701). Checked on 05/12/2026.
    pub fn vat_thresholds_cents(self) -> (Cents, Cents) {
        match self {
            Regime::MicroSales => (85_000_00, 93_500_00),
            _ => (37_500_00, 41_250_00),
        }
    }
}

// ------------------------------------------------------------------ data

/// A self-employed activity (a micro-entreprise, an entreprise individuelle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Activity {
    #[serde(default)]
    pub id: i64,
    pub person_id: i64,
    /// Trade name or description ("Développement web").
    pub name: String,
    pub regime: Regime,
    /// Craft activity (registered as a craftsman in the national business register).
    #[serde(default)]
    pub artisan: bool,
    /// Opted into the versement libératoire of income tax.
    #[serde(default)]
    pub liberatoire: bool,
    /// Invoices with VAT (left the franchise en base, or opted in).
    #[serde(default)]
    pub vat_liable: bool,
    /// Quarterly URSSAF declaration (otherwise monthly).
    #[serde(default)]
    pub quarterly: bool,
    /// Activity start date: ceilings prorated in the creation year.
    #[serde(default)]
    pub started_on: Option<NaiveDate>,
    /// End date (cessation). An activity stopped years ago and a new one
    /// started today are two activities, each with its own dates: nothing is
    /// expected from the first after its end (no declaration, no invoice).
    #[serde(default)]
    pub ended_on: Option<NaiveDate>,
    /// SIRET number of this activity period (14 digits, may be empty).
    #[serde(default)]
    pub siret: String,
    /// Granted the ACRE (micro only): reduced social contributions from the
    /// start date to the end of the 3rd calendar quarter that follows it.
    #[serde(default)]
    pub acre: bool,
    /// Custom contribution rate (other rate): replaces the scale, and the ACRE.
    #[serde(default)]
    pub rate_override: Option<f64>,
    /// Real regime: business expenses, as a share of revenue.
    #[serde(default)]
    pub expense_rate: Option<f64>,
    /// Real regime: yearly Madelin contributions for prévoyance and health
    /// (mutuelle), deductible from the profit within a ceiling (art. 154 bis).
    #[serde(default)]
    pub madelin_health_cents: Option<Cents>,
    /// Real regime: yearly Madelin contributions against loss of business.
    #[serde(default)]
    pub madelin_job_loss_cents: Option<Cents>,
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
        if let (Some(s), Some(e)) = (self.started_on, self.ended_on)
            && e < s
        {
            return Err(Error::Invalid(
                "La fin d'activité est avant son début : vérifie les deux dates.".into(),
            ));
        }
        if self.acre && !self.regime.is_micro() {
            return Err(Error::Invalid(
                "Thunes ne calcule l'ACRE qu'en micro-entreprise. Au réel, indique ton taux de cotisations.".into(),
            ));
        }
        if self.acre && self.started_on.is_none() {
            return Err(Error::Invalid(
                "Indique ta date de début d'activité : l'ACRE court à partir d'elle.".into(),
            ));
        }
        if !self.siret.trim().is_empty() && !siret_is_valid(&self.siret) {
            return Err(Error::Invalid(
                "Numéro SIRET invalide : 14 chiffres, tels qu'ils figurent sur ton avis de situation Insee.".into(),
            ));
        }
        Ok(())
    }

    /// Last day of the ACRE: end of the 3rd calendar quarter that follows the
    /// quarter of the start date (start on 3 September 2026: 30 June 2027).
    pub fn acre_until(&self) -> Option<NaiveDate> {
        if !self.acre || !self.regime.is_micro() || self.rate_override.is_some() {
            return None;
        }
        let s = self.started_on?;
        let quarter_start = NaiveDate::from_ymd_opt(s.year(), (s.month0() / 3) * 3 + 1, 1)?;
        quarter_start
            .checked_add_months(Months::new(12))?
            .pred_opt()
    }

    /// Social contributions on revenue collected on `on`: the scale of its
    /// year, reduced during the ACRE, or the custom rate.
    pub fn social_rate_on(&self, on: NaiveDate) -> f64 {
        if let Some(r) = self.rate_override {
            return r;
        }
        let base = self.regime.social_rate(on);
        match (self.started_on, self.acre_until()) {
            (Some(s), Some(until)) if on <= until => base * acre_factor(s),
            _ => base,
        }
    }

    /// The activity was running on `d` (between its start and end dates; a
    /// missing date does not limit). Invoices up to 3 months after the end
    /// stay plausible (last invoices of work done before the cessation).
    pub fn covers(&self, d: NaiveDate) -> bool {
        self.started_on.is_none_or(|s| d >= s)
            && self
                .ended_on
                .is_none_or(|e| d <= e.checked_add_months(Months::new(3)).unwrap_or(e))
    }

    /// Stopped: archived, or past its end date. Its history stays, but
    /// nothing more is expected from it (invoices, ceilings, late payments).
    pub fn ended(&self, today: NaiveDate) -> bool {
        self.archived || self.ended_on.is_some_and(|e| e < today)
    }

    /// Stopped for more than a year (or archived without an end date): its
    /// unpaid invoices are no longer money to collect.
    pub fn long_stopped(&self, today: NaiveDate) -> bool {
        match self.ended_on {
            Some(e) => e
                .checked_add_months(Months::new(12))
                .is_some_and(|x| x < today),
            None => self.archived,
        }
    }

    /// URSSAF follow-up still running: activity in progress, or stopped with an
    /// end date whose last declaration (the period of the end date) is not yet
    /// past its deadline.
    pub fn followed(&self, today: NaiveDate) -> bool {
        match self.ended_on {
            Some(e) => today <= last_of_month(declared_period(self, e).1 + Days::new(1)),
            None => !self.archived,
        }
    }

    /// Everything paid to URSSAF on revenue collected on `on`, as a share of revenue (micro).
    pub fn urssaf_rate_on(&self, on: NaiveDate) -> f64 {
        if !self.regime.is_micro() {
            return 0.0;
        }
        self.social_rate_on(on)
            + self.regime.cfp_rate(self.artisan)
            + if self.liberatoire {
                self.regime.liberatoire_rate()
            } else {
                0.0
            }
    }
}

/// Micro-entrepreneurs' ACRE: contributions at 50 % of the normal rate for
/// a creation before 1 July 2026, at 75 % from that date (décret n° 2026-69
/// of 6 February 2026; entreprendre.service-public.gouv.fr F11677, checked
/// on 11/12/2026).
pub fn acre_factor(started_on: NaiveDate) -> f64 {
    if started_on < NaiveDate::from_ymd_opt(2026, 7, 1).expect("date") {
        0.5
    } else {
        0.75
    }
}

/// Deadline of the ACRE request: 60 days after the start of activity
/// (entreprendre.service-public.gouv.fr F11677).
pub fn acre_request_deadline(started_on: NaiveDate) -> NaiveDate {
    started_on + Days::new(60)
}

/// Yearly revenue up to which no chamber tax is due.
const CHAMBER_EXEMPT_CENTS: Cents = 5_000_00;

/// Chamber tax on `revenue`, given the revenue of the whole year.
fn chamber_tax(a: &Activity, revenue: Cents, year_revenue: Cents) -> Cents {
    if year_revenue <= CHAMBER_EXEMPT_CENTS || a.rate_override.is_some() {
        return 0;
    }
    c(revenue as f64 * a.regime.chamber_rate(a.artisan))
}

/// Deadline of the versement libératoire option for a new micro-entreprise: the
/// day before the last of the 3rd month following the creation month
/// (September 2026: 30 December 2026; entreprendre.service-public.gouv.fr F23267).
pub fn liberatoire_option_deadline(started_on: NaiveDate) -> NaiveDate {
    last_of_month(
        first_of(started_on)
            .checked_add_months(Months::new(3))
            .expect("date"),
    ) - Days::new(1)
}

/// Deadline of the initial CFE return (form 1447-C-SD) that exempts the
/// creation year: 31 December of that year (entreprendre.service-public.gouv.fr F23999).
pub fn cfe_return_deadline(started_on: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(started_on.year(), 12, 31).expect("date")
}

/// Versement libératoire, year `year`: the household's revenu fiscal de
/// référence of `year - 2` must not exceed this amount per part (upper bound
/// of the 2nd bracket of the scale of the previous year). 2026: €29,315
/// (2024 income); 2027: €29,579 (2025 income, entreprendre.service-public.gouv.fr
/// F23267, checked on 11/12/2026).
/// Taken from the dated scales (`crate::rules`); None when the scale of
/// `year - 2` is not official yet.
pub fn liberatoire_rfr_cap_per_part(year: i32) -> Option<Cents> {
    let r = crate::rules::income_tax(year - 2);
    (r.status == crate::rules::Status::Official).then_some(r.brackets[1].0)
}

/// SIRET check: 14 digits whose Luhn sum is a multiple of 10 (La Poste's
/// establishments, SIREN 356 000 000, follow another rule: digit sum).
pub fn siret_is_valid(siret: &str) -> bool {
    let digits: Vec<u32> = siret
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(10))
        .collect::<Option<_>>()
        .unwrap_or_default();
    if digits.len() != 14 {
        return false;
    }
    if digits[..9] == [3, 5, 6, 0, 0, 0, 0, 0, 0] {
        return digits.iter().sum::<u32>() % 5 == 0;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                *d
            }
        })
        .sum();
    sum % 10 == 0
}

/// Activity an imported invoice belongs to: the one whose SIRET is printed
/// on it, otherwise the chosen one if it was running on the issue date,
/// otherwise the only activity of the same person running on that date.
/// A micro-entreprise resumed after a break is a new activity: its invoices
/// do not land in the old one.
pub fn best_activity(
    activities: &[Activity],
    chosen: i64,
    sirets: &[String],
    issued: Option<NaiveDate>,
) -> i64 {
    if let Some(a) = activities
        .iter()
        .find(|a| !a.siret.is_empty() && sirets.iter().any(|s| *s == a.siret))
    {
        return a.id;
    }
    let Some(current) = activities.iter().find(|a| a.id == chosen) else {
        return chosen;
    };
    let Some(d) = issued.filter(|d| !current.covers(*d)) else {
        return chosen;
    };
    let running: Vec<&Activity> = activities
        .iter()
        .filter(|a| a.person_id == current.person_id && a.covers(d))
        .collect();
    match running.as_slice() {
        [only] => only.id,
        _ => chosen,
    }
}

/// An issued invoice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Invoice {
    #[serde(default)]
    pub id: i64,
    pub activity_id: i64,
    /// Invoice number (unique per activity).
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub client: String,
    pub issued_on: Option<NaiveDate>,
    /// Payment deadline; failing that, 30 days after issue.
    #[serde(default)]
    pub due_on: Option<NaiveDate>,
    /// Amount excluding tax: this is the revenue.
    pub amount_ht_cents: Cents,
    /// VAT invoiced (0 under the franchise en base).
    #[serde(default)]
    pub vat_cents: Cents,
    /// Collection date: this is what counts for URSSAF and income tax.
    #[serde(default)]
    pub paid_on: Option<NaiveDate>,
    #[serde(default)]
    pub note: String,
    /// "saisie" (entered by hand) or "pdf".
    #[serde(default = "manual")]
    pub source: String,
}

fn manual() -> String {
    "saisie".into()
}

/// Status of an invoice at a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceStatus {
    #[serde(rename = "payee")]
    Paid,
    #[serde(rename = "en_attente")]
    Pending,
    #[serde(rename = "en_retard")]
    Late,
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
            InvoiceStatus::Paid
        } else if self.due().is_some_and(|d| d < today) {
            InvoiceStatus::Late
        } else {
            InvoiceStatus::Pending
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

    /// Consistency checks, never blocking.
    pub fn checks(&self, activity: Option<&Activity>, today: NaiveDate) -> Vec<String> {
        let mut out = self.reading_checks(activity);
        if self.paid_on.is_none() && self.due().is_some_and(|d| d + Days::new(1) < today) {
            out.push("Échéance passée : relance le client. Des pénalités de retard et une indemnité forfaitaire de 40 € sont dues entre professionnels.".into());
        }
        out
    }

    /// Required fields of an imported invoice that were not read.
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

    /// Reasons to show an imported invoice before saving it (missing required
    /// field, rejected amount, reading inconsistency). A past due date is not
    /// one of them: it's a reminder, not an error.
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

    /// Checks that flag a dubious reading or entry.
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
            if let Some(i) = self.issued_on
                && !a.covers(i)
            {
                out.push(format!(
                    "Facture du {} hors de la période de « {} » : choisis l'activité de cette date (une micro-entreprise reprise après un arrêt est une nouvelle activité).",
                    i.format("%d/%m/%Y"),
                    a.name.trim()
                ));
            }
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

/// Amount rounded to the cent.
fn c(x: f64) -> Cents {
    x.round() as Cents
}

fn jan1(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 1, 1).expect("date")
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).expect("first of the month")
}

fn last_of_month(d: NaiveDate) -> NaiveDate {
    first_of(d)
        .checked_add_months(Months::new(1))
        .expect("date")
        - Days::new(1)
}

// ------------------------------------------------------------------ computations

/// What a collected invoice yields, and what goes to URSSAF.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Split {
    pub revenue_cents: Cents,
    pub social_cents: Cents,
    /// Professional training contribution, and chamber tax if any.
    pub cfp_cents: Cents,
    pub liberatoire_cents: Cents,
    /// Real regime: estimated expenses.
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

/// Breakdown of revenue collected on a given day (the rate of its year, and
/// the ACRE if it was still running).
pub fn split(a: &Activity, revenue: Cents, on: NaiveDate) -> Split {
    let r = revenue as f64;
    if a.regime.is_micro() {
        let social = c(r * a.social_rate_on(on));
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

/// Same, with the chamber tax, which depends on the revenue of the whole year.
pub fn split_in_year(a: &Activity, revenue: Cents, on: NaiveDate, year_revenue: Cents) -> Split {
    let mut s = split(a, revenue, on);
    let tax = chamber_tax(a, revenue, year_revenue);
    s.cfp_cents += tax;
    s.net_cents -= tax;
    s
}

/// Income taxable at the progressive scale for one year of revenue (0 with
/// the versement libératoire, the tax being already paid; the professional
/// income is then used for the effective rate), and professional income
/// used for the PER ceiling.
pub fn taxable(a: &Activity, revenue: Cents, year: i32) -> (Cents, Cents) {
    if revenue <= 0 {
        return (0, 0);
    }
    let pro = if a.regime.is_micro() {
        let allowance = c(revenue as f64 * a.regime.allowance()).max(MICRO_MIN_ALLOWANCE_CENTS);
        (revenue - allowance).max(0)
    } else {
        let before = profit_before_madelin(a, revenue, year);
        (before - madelin_deductions(a, before, year).deductible_cents()).max(0)
    };
    (if a.liberatoire { 0 } else { pro }, pro)
}

/// Real regime: profit before the Madelin contributions, the base of their ceilings.
pub fn profit_before_madelin(a: &Activity, revenue: Cents, year: i32) -> Cents {
    let s = split(a, revenue, jan1(year));
    revenue - s.expenses_cents - s.social_cents
}

/// Madelin contributions of a real-regime activity against their ceilings.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MadelinDeductions {
    pub health_cents: Cents,
    pub health_ceiling_cents: Cents,
    pub job_loss_cents: Cents,
    pub job_loss_ceiling_cents: Cents,
}

impl MadelinDeductions {
    pub fn deductible_cents(&self) -> Cents {
        self.health_cents.min(self.health_ceiling_cents)
            + self.job_loss_cents.min(self.job_loss_ceiling_cents)
    }
    /// Contributions above the ceilings: not deductible.
    pub fn excess_cents(&self) -> Cents {
        (self.health_cents - self.health_ceiling_cents).max(0)
            + (self.job_loss_cents - self.job_loss_ceiling_cents).max(0)
    }
}

pub fn madelin_deductions(a: &Activity, profit: Cents, year: i32) -> MadelinDeductions {
    MadelinDeductions {
        health_cents: a.madelin_health_cents.unwrap_or(0).max(0),
        health_ceiling_cents: madelin_health_ceiling(profit, year),
        job_loss_cents: a.madelin_job_loss_cents.unwrap_or(0).max(0),
        job_loss_ceiling_cents: madelin_job_loss_ceiling(profit, year),
    }
}

/// Madelin prévoyance and health ceiling (art. 154 bis II 2°; BOI-BIC-CHG-40-50-40-20
/// § 90): 3.75 % of the profit plus 7 % of the PASS, at least 7 % of the PASS, at most
/// 3 % of 8 PASS.
pub fn madelin_health_ceiling(profit: Cents, year: i32) -> Cents {
    let pass = crate::rules::pass(year) as f64;
    let floor = 0.07 * pass;
    c((profit.max(0) as f64 * 0.0375 + floor).min(0.03 * 8.0 * pass))
}

/// Madelin loss-of-business ceiling (art. 154 bis II 3°; same BOI § 110): 1.875 % of
/// the profit within 8 PASS, at least 2.5 % of the PASS.
pub fn madelin_job_loss_ceiling(profit: Cents, year: i32) -> Cents {
    let pass = crate::rules::pass(year) as f64;
    c((profit.max(0) as f64).min(8.0 * pass) * 0.01875).max(c(0.025 * pass))
}

/// Madelin ceiling (PER, article 154 bis, self-employed under the real regime): 10 % of
/// profit up to 8 PASS, plus 15 % of the portion between 1 and 8 PASS;
/// at least 10 % of the PASS.
pub fn madelin_ceiling(profit: Cents, year: i32) -> Cents {
    let p = profit.max(0) as f64;
    let pass = crate::rules::pass(year) as f64;
    let base = p.min(8.0 * pass) * 0.10;
    let extra = (p.min(8.0 * pass) - pass).max(0.0) * 0.15;
    c((base + extra).max(pass * 0.10))
}

/// URSSAF declaration period (micro): what to declare, and when.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Declaration {
    pub activity_id: i64,
    /// "novembre 2026" or "3e trimestre 2026".
    pub label: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Declaration and payment deadline.
    pub deadline: NaiveDate,
    pub revenue_cents: Cents,
    pub due_cents: Cents,
    /// Current period (not yet closed): provisional amount.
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

/// Period (month or quarter) containing `d`.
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

/// What one URSSAF declaration covers: a month or a quarter, except the first
/// one of a new activity. It is due the month after the first three full months
/// (monthly), or after the quarter following the one of the start (quarterly):
/// start on 6 March 2026, 31 July 2026; start on 12 April 2026, 31 October 2026
/// (entreprendre.service-public.gouv.fr F23257).
fn declared_period(a: &Activity, d: NaiveDate) -> (NaiveDate, NaiveDate, String) {
    let usual = period_of(a, d);
    let Some(start) = a.started_on.filter(|s| d >= *s) else {
        return usual;
    };
    let after = if a.quarterly {
        period_of(a, start).1 + Days::new(1)
    } else {
        first_of(start) + Months::new(3)
    };
    let first_end = period_of(a, after).1;
    let end = match a.ended_on {
        Some(e) if e < first_end => period_of(a, e.max(start)).1,
        _ => first_end,
    };
    if d > end || end <= usual.1 && usual.0 <= start {
        return usual;
    }
    let month = |d: NaiveDate| MONTHS_FR[d.month0() as usize];
    let label = if start.year() == end.year() {
        format!("{} à {} {}", month(start), month(end), end.year())
    } else {
        format!("{} {} à {} {}", month(start), start.year(), month(end), end.year())
    };
    (start, end, label)
}

/// Declaration of the last closed period (as long as its deadline has not
/// passed) and of the current period.
pub fn declarations(a: &Activity, invoices: &[&Invoice], today: NaiveDate) -> Vec<Declaration> {
    if !a.regime.is_micro() {
        return vec![];
    }
    let (cur_from, _, _) = declared_period(a, today);
    let prev_day = cur_from - Days::new(1);
    let mut out = vec![];
    for (day, running) in [(prev_day, false), (today, true)] {
        let (from, to, label) = declared_period(a, day);
        let paid: Vec<(Cents, NaiveDate)> = invoices
            .iter()
            .filter_map(|i| i.paid_on.map(|p| (i.amount_ht_cents, p)))
            .filter(|(_, p)| *p >= from && *p <= to)
            .collect();
        let revenue: Cents = paid.iter().map(|(x, _)| x).sum();
        let year_revenue: Cents = invoices
            .iter()
            .filter(|i| i.paid_on.is_some_and(|p| p.year() == to.year() && p <= to))
            .map(|i| i.amount_ht_cents)
            .sum();
        // Declaration (and payment) at the latest on the last day of the month following the period.
        let deadline = last_of_month(to + Days::new(1));
        // Closed period whose deadline has passed: already declared. Period
        // before the start or after the end of the activity: nothing to declare.
        if a.started_on.is_some_and(|s| s > day)
            || a.ended_on.is_some_and(|e| e < from)
            || (a.ended_on.is_none() && a.archived)
            || (!running && today > deadline)
        {
            continue;
        }
        out.push(Declaration {
            activity_id: a.id,
            label,
            from,
            to,
            deadline,
            revenue_cents: revenue,
            due_cents: paid
                .iter()
                .map(|(x, p)| c(*x as f64 * a.urssaf_rate_on(*p)))
                .sum::<Cents>()
                + chamber_tax(a, revenue, year_revenue),
            running,
        });
    }
    out
}

/// URSSAF contributions already due and not yet paid, for the given people:
/// those of the current period (invoices already collected) and those of
/// the closed period whose deadline has not passed, unless an URSSAF
/// direct debit (excluding CESU) has gone through since its end. This money is committed:
/// it comes out of the "true available" (business audit v10).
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
        .filter(|a| a.followed(today) && persons.contains(&a.person_id))
        .flat_map(|a| {
            let mine: Vec<&Invoice> = invoices.iter().filter(|i| i.activity_id == a.id).collect();
            declarations(a, &mine, today)
        })
        .filter(|d| d.running || !paid_after(d.to))
        .map(|d| d.due_cents)
        .sum()
}

/// Point of attention (ceiling, VAT, late payment…).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alert {
    /// "info", "attention" or "urgent".
    pub level: String,
    pub activity_id: Option<i64>,
    /// "plafond", "tva", "tva_due" (VAT already due: reminder), "retard" or "urssaf".
    pub kind: String,
    pub title: String,
    pub text: String,
}

/// Figures of an activity over the current calendar year.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActivityStat {
    pub activity_id: i64,
    pub person_id: i64,
    pub year: i32,
    /// Revenue collected since January 1st.
    pub revenue_ytd_cents: Cents,
    /// Projection over the year at the current pace.
    pub revenue_projected_cents: Cents,
    /// Micro ceiling, prorated in the creation year.
    #[serde(rename = "ca_cap_cents")]
    pub revenue_cap_cents: Option<Cents>,
    pub vat_threshold_cents: Option<Cents>,
    pub vat_threshold_major_cents: Option<Cents>,
    /// Invoices issued and not yet paid.
    pub unpaid_cents: Cents,
    pub unpaid_count: u32,
    pub overdue_count: u32,
    /// What URSSAF takes, as a share of revenue (today's rate: the ACRE included).
    pub urssaf_rate: f64,
    /// Last day of the ACRE, if granted.
    pub acre_until: Option<NaiveDate>,
    /// Real regime: Madelin ceiling estimated on the year's profit.
    pub madelin_ceiling_cents: Option<Cents>,
    /// Real regime: Madelin prévoyance / health and loss-of-business contributions
    /// against their ceilings.
    pub madelin: Option<MadelinDeductions>,
    pub declarations: Vec<Declaration>,
}

/// One month of collections.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MonthStat {
    pub month: String,
    #[serde(flatten)]
    pub split: Split,
    /// Invoices issued this month (excluding tax), paid or not.
    pub invoiced_cents: Cents,
}

/// One year of collections.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct YearStat {
    pub year: i32,
    #[serde(flatten)]
    pub split: Split,
    pub invoices: u32,
    /// Income taxable at the progressive scale (after allowance, excluding versement libératoire).
    pub taxable_cents: Cents,
    /// Professional income (PER ceiling).
    pub professional_cents: Cents,
    /// Months with at least one collection.
    pub months: u32,
}

/// A person's self-employment income, for the budget, income tax and the PER.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonStat {
    pub person_id: i64,
    /// Average monthly net (after URSSAF and versement libératoire) over 12 months,
    /// or since the first collection if the activity is more recent.
    pub net_monthly_cents: Cents,
    /// Months included in the average.
    pub months: u32,
    /// Income taxable at the progressive scale over the reference year.
    pub taxable_cents: Cents,
    pub professional_cents: Cents,
    /// Tax already paid through the versement libératoire over the reference year.
    pub liberatoire_cents: Cents,
    /// Income after allowance of activities under the versement libératoire: outside
    /// the progressive scale, but added to other income for the effective rate.
    pub liberatoire_base_cents: Cents,
    /// "2025" or "12 derniers mois".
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

/// Start of the activity's current run: its start date, unless more than a
/// year without any collection separates it from the latest collections (an
/// activity resumed after a break under the same name). Then the run starts
/// at the first collection after the break.
fn active_since(a: &Activity, invoices: &[&Invoice]) -> Option<NaiveDate> {
    let mut paid: Vec<NaiveDate> = invoices.iter().filter_map(|i| i.paid_on).collect();
    paid.sort();
    let mut run = paid.first().copied();
    for w in paid.windows(2) {
        if (w[1] - w[0]).num_days() > 365 {
            run = Some(w[1]);
        }
    }
    match (a.started_on, run) {
        (Some(s), Some(r)) if (r - s).num_days() > 365 => Some(r),
        (Some(s), Some(r)) => Some(s.min(r)),
        (s, r) => s.or(r),
    }
}

/// Analysis of the invoices of the activities in scope.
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
        // Months and years of collection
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
            *by_year.entry(m[..4].parse().unwrap_or(year)).or_default() += rev;
        }
        let mut split_by_year: BTreeMap<i32, Split> = BTreeMap::new();
        for (m, rev) in &by_month {
            let y: i32 = m[..4].parse().unwrap_or(year);
            let on = NaiveDate::parse_from_str(&format!("{m}-01"), "%Y-%m-%d").unwrap_or(jan1(y));
            let s = split_in_year(a, *rev, on, by_year.get(&y).copied().unwrap_or(0));
            split_by_year.entry(y).or_default().add(s);
            months
                .entry(m.clone())
                .or_insert_with(|| MonthStat {
                    month: m.clone(),
                    split: Split::default(),
                    invoiced_cents: 0,
                })
                .split
                .add(s);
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
            e.split
                .add(split_by_year.get(y).copied().unwrap_or_default());
            let (t, p) = taxable(a, *rev, *y);
            e.taxable_cents += t;
            e.professional_cents += p;
        }

        // Current year: ceilings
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
        let cap = a.regime.revenue_cap_cents().map(|x| c(x as f64 * prorata));
        let (vat, vat_major) = a.regime.vat_thresholds_cents();
        let (vat, vat_major) = if a.vat_liable {
            (None, None)
        } else {
            (
                Some(c(vat as f64 * prorata)),
                Some(c(vat_major as f64 * prorata)),
            )
        };
        // Stopped long ago: its old unpaid invoices are no longer to be collected.
        let unpaid: Vec<&&Invoice> = inv
            .iter()
            .filter(|i| i.paid_on.is_none() && !a.long_stopped(today))
            .collect();
        let overdue = unpaid
            .iter()
            .filter(|i| i.status(today) == InvoiceStatus::Late)
            .count() as u32;
        let profit = profit_before_madelin(a, projected, year);
        let madelin = (!a.regime.is_micro()).then(|| madelin_ceiling(profit, year));
        let madelin_lines = (!a.regime.is_micro()).then(|| madelin_deductions(a, profit, year));
        let declarations = declarations(a, &inv, today);

        let name = a.name.trim();
        // Micro ceilings and VAT franchise: assessed further down, per person.
        let prev_year = year - 1;
        let prev_start = a.started_on.filter(|s| s.year() == prev_year);
        let prev_prorata = prev_start.map_or(1.0, |s| {
            let pdec31 = NaiveDate::from_ymd_opt(prev_year, 12, 31).expect("date");
            let pjan1 = NaiveDate::from_ymd_opt(prev_year, 1, 1).expect("date");
            ((pdec31 - s).num_days() as f64 + 1.0) / ((pdec31 - pjan1).num_days() as f64 + 1.0)
        });
        let existed_prev = a.started_on.is_none_or(|s| s.year() <= prev_year);
        // Stopped before last year: no weight on this year's thresholds.
        let stopped_long_ago = a.ended(today) && a.ended_on.is_none_or(|e| e.year() < prev_year);
        if !stopped_long_ago {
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
        }
        // Stopped activity: its old unpaid invoices are no longer late payments to chase.
        if overdue > 0 {
            let amount: Cents = unpaid
                .iter()
                .filter(|i| i.status(today) == InvoiceStatus::Late)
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
            .find(|d| !d.running)
            && a.followed(today)
            && today <= d.deadline
            && (d.deadline - today).num_days() <= 31
        {
            alerts.push(Alert {
                    level: "info".into(),
                    activity_id: Some(a.id),
                    kind: "urssaf".into(),
                    title: format!("{name} : déclaration URSSAF de {} avant le {}", d.label, d.deadline.format("%d/%m")),
                    text: if d.revenue_cents > 0 {
                        format!("Déclare {} encaissés sur autoentrepreneur.urssaf.fr ; environ {} seront prélevés.", euros(d.revenue_cents), euros(d.due_cents))
                    } else {
                        "Aucun encaissement connu sur la période : la déclaration est obligatoire même à 0 €, sous peine de pénalité.".into()
                    },
                });
        }

        stats.push(ActivityStat {
            activity_id: a.id,
            person_id: a.person_id,
            year,
            revenue_ytd_cents: ytd,
            revenue_projected_cents: projected,
            revenue_cap_cents: cap,
            vat_threshold_cents: vat,
            vat_threshold_major_cents: vat_major,
            unpaid_cents: unpaid.iter().map(|i| i.ttc_cents()).sum(),
            unpaid_count: unpaid.len() as u32,
            overdue_count: overdue,
            urssaf_rate: a.urssaf_rate_on(today),
            acre_until: a.acre_until(),
            madelin_ceiling_cents: madelin,
            madelin: madelin_lines,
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

/// Collections of an activity, to assess the thresholds per person.
struct Sums {
    person_id: i64,
    activity_id: i64,
    name: String,
    regime: Regime,
    vat_liable: bool,
    ytd: Cents,
    projected: Cents,
    /// Last year's revenue.
    prev: Cents,
    /// Prorata of the current year (activity created this year).
    prorata: f64,
    /// Prorata of last year (activity created last year).
    prev_prorata: f64,
}

/// Total and "services" share (everything except sales) of an amount per activity.
fn total_and_services(group: &[&Sums], f: impl Fn(&Sums) -> Cents) -> (Cents, Cents) {
    let total = group.iter().map(|s| f(s)).sum();
    let services = group
        .iter()
        .filter(|s| s.regime != Regime::MicroSales)
        .map(|s| f(s))
        .sum();
    (total, services)
}

/// Exceeds a global threshold (sales) or the services threshold, or both.
fn over(amount: (Cents, Cents), caps: (Cents, Cents), has_sales: bool) -> Option<Cents> {
    let (total, services) = amount;
    let (cap_total, cap_services) = caps;
    // Without sales, all the revenue falls under the services threshold.
    let services = if has_sales { services } else { total };
    if has_sales && total > cap_total {
        Some(cap_total)
    } else if services > cap_services {
        Some(cap_services)
    } else {
        None
    }
}

/// Micro ceilings and VAT franchise: an entreprise individuelle is a single
/// taxable person, so the thresholds are assessed per person, across all
/// activities (mixed activities: the sales threshold for the total, of which
/// at most the services threshold for services). The franchise also requires
/// last year's revenue to be under the base threshold (art. 293 B,
/// 2025 version): otherwise VAT is due from January 1st.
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
        // Micro regime ceiling
        let micro: Vec<&Sums> = all
            .iter()
            .copied()
            .filter(|s| s.regime.is_micro())
            .collect();
        if !micro.is_empty() {
            let has_sales = micro.iter().any(|s| s.regime == Regime::MicroSales);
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
        // VAT franchise: revenue of all the person's activities
        if all.iter().all(|s| s.vat_liable) {
            continue;
        }
        let free: Vec<&Sums> = all.iter().copied().filter(|s| !s.vat_liable).collect();
        let name = names(&free);
        let id = Some(free[0].activity_id);
        let has_sales = all.iter().any(|s| s.regime == Regime::MicroSales);
        let prorata = all.iter().map(|s| s.prorata).fold(0.0, f64::max);
        let prev_prorata = all.iter().map(|s| s.prev_prorata).fold(0.0, f64::max);
        let (sales, services) = (
            Regime::MicroSales.vat_thresholds_cents(),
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
        } else if let Some(limit) = over(ytd, major, has_sales)
            .filter(|_| prorata < 1.0 && over(ytd, (sales.1, services.1), has_sales).is_none())
        {
            // Creation year: whether the increased threshold is prorated within
            // the year is not settled by F21746: flagged, not announced as due.
            out.push(Alert {
                level: "attention".into(),
                activity_id: id,
                kind: "tva".into(),
                title: format!("{name} : seuil majoré de TVA à vérifier"),
                text: format!("{} encaissés en {year}, au-delà du seuil majoré ramené à ta durée d'activité ({}). Demande à ton service des impôts des entreprises si la TVA est due dès maintenant ou seulement au 1er janvier.", euros(ytd.0), euros(limit)),
            });
        } else if let Some(major_limit) = over(ytd, major, has_sales) {
            out.push(Alert {
                level: "urgent".into(),
                activity_id: id,
                kind: "tva_due".into(),
                title: format!("{name} : TVA due dès maintenant"),
                text: format!("{} encaissés en {year}, au-delà du seuil majoré de {} : la TVA est due sur tes factures depuis le jour du dépassement. Demande un numéro de TVA à ton service des impôts des entreprises et coche « Je facture la TVA ».", euros(ytd.0), euros(major_limit)),
            });
        } else if let Some(v) = over(ytd, base, has_sales) {
            let major_limit = over((Cents::MAX / 2, Cents::MAX / 2), major, has_sales).unwrap_or(0);
            out.push(Alert {
                level: "attention".into(),
                activity_id: id,
                kind: "tva".into(),
                title: format!("{name} : seuil de TVA dépassé"),
                text: format!("{} encaissés en {year}, au-delà de {} : tu factureras la TVA à partir du 1er janvier. Si tu dépasses {} d'ici là, c'est dès le jour du dépassement.", euros(ytd.0), euros(v), euros(major_limit)),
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

/// A person's income: monthly net average, taxable and professional income.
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
    // Reference year: last year if the activity already existed on February 1st, otherwise rolling 12 months.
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
        // Stopped or dormant since before last year (a micro-entreprise
        // closed ten years ago): it weighs neither on the average nor on the
        // reference year of the current activities.
        if !inv
            .iter()
            .any(|i| i.paid_on.is_some_and(|p| p >= jan1(last_year)))
        {
            continue;
        }
        let start = active_since(a, &inv);
        if let Some(s) = start {
            first = Some(first.map_or(s, |f: NaiveDate| f.min(s)));
        }
        if start.is_none_or(|s| s > ref_start) {
            full_last_year = false;
        }
        // Last 12 months, month by month (rate of the year of collection)
        let mut by_month: BTreeMap<NaiveDate, Cents> = BTreeMap::new();
        for i in &inv {
            if let Some(p) = i.paid_on.filter(|p| *p >= window_start && *p <= today) {
                *by_month.entry(first_of(p)).or_default() += i.amount_ht_cents;
            }
        }
        let rev12: Cents = by_month.values().sum();
        for (m, rev) in &by_month {
            net += split_in_year(a, *rev, *m, rev12).net_cents;
        }
        let (t, p) = taxable(a, rev12, today.year());
        tax_12 += t;
        pro_12 += p;
        lib_12 += split(a, rev12, today).liberatoire_cents;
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
        lib_ly += split(a, rev_ly, jan1(last_year)).liberatoire_cents;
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
            // Recent activity: last 12 months, annualized.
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

/// Income taxable at the progressive scale and professional income per person (income tax, PER).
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

/// Monthly net followed by a person's budget line.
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

// ------------------------------------------------------------------ payments

/// Bank transaction that may be the payment of an invoice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaymentMatch {
    pub invoice_id: i64,
    pub operation_id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub amount_cents: Cents,
}

/// Bank transaction reduced to what is needed for matching.
#[derive(Debug, Clone)]
pub struct Credit<'a> {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: &'a str,
    pub amount_cents: Cents,
}

/// Finds among the transactions the transfer that pays each pending invoice:
/// same amount incl. VAT, received after issue and within 6 months; the
/// client's name in the label breaks ties. A transaction is used only once.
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
        let issued = inv.issued_on.expect("filtered");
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
