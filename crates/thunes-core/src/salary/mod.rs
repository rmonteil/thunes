//! Suivi du salaire sur le long terme : bulletins de paie (brut, net imposable,
//! net versé, impôt prélevé à la source, mutuelle, prévoyance, titres-restaurant),
//! épargne salariale et primes hors bulletin (intéressement, participation,
//! abondement), évolution année par année comparée à l'inflation, et conseils
//! d'épargne chiffrés (précaution, PEE, PER, placements).
//!
//! Les bulletins sont la source unique du salaire : une ligne « Salaire » du
//! budget peut les suivre (`IncomeLine::from_payslips`), et le plafond PER part
//! de leur net imposable dès qu'il est connu.

pub mod declaration;
pub mod era;
pub mod pdf;
pub mod per;
pub mod tax;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Cents;

/// Plafond annuel de la Sécurité sociale 2026.
pub const PASS_2026_CENTS: Cents = 48_060_00;
/// Abondement maximal de l'employeur sur un PEE : 8 % du PASS.
pub const PEE_MATCH_CAP_CENTS: Cents = 3_844_80;
/// Abondement maximal de l'employeur sur un PER collectif : 16 % du PASS.
pub const PER_COLLECTIF_MATCH_CAP_CENTS: Cents = 7_689_60;
/// Salaire net mensuel médian du secteur privé en équivalent temps plein, 2023
/// (Insee Première, octobre 2024).
pub const INSEE_MEDIAN_NET_MONTHLY_CENTS: Cents = 2_183_00;

/// Inflation annuelle moyenne en France (Insee, indice des prix à la consommation).
pub const INFLATION: [(i32, f64); 26] = [
    (2000, 0.017),
    (2001, 0.016),
    (2002, 0.019),
    (2003, 0.021),
    (2004, 0.021),
    (2005, 0.018),
    (2006, 0.016),
    (2007, 0.015),
    (2008, 0.028),
    (2009, 0.001),
    (2010, 0.015),
    (2011, 0.021),
    (2012, 0.020),
    (2013, 0.009),
    (2014, 0.005),
    (2015, 0.000),
    (2016, 0.002),
    (2017, 0.010),
    (2018, 0.018),
    (2019, 0.011),
    (2020, 0.005),
    (2021, 0.016),
    (2022, 0.052),
    (2023, 0.049),
    (2024, 0.020),
    (2025, 0.009),
];

/// Inflation d'une année : la valeur Insee si elle est publiée, sinon l'hypothèse.
pub fn inflation_of(year: i32, assumed: f64) -> (f64, bool) {
    INFLATION
        .iter()
        .find(|(y, _)| *y == year)
        .map_or((assumed, true), |(_, r)| (*r, false))
}

// ------------------------------------------------------------------ données

/// Un bulletin de paie (un mois, un employeur).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Payslip {
    #[serde(default)]
    pub id: i64,
    pub person_id: i64,
    /// Mois payé, « AAAA-MM ».
    pub month: String,
    #[serde(default)]
    pub employer: String,
    /// Salaire brut (primes comprises).
    #[serde(default)]
    pub gross_cents: Option<Cents>,
    /// Net à payer avant impôt sur le revenu.
    #[serde(default)]
    pub net_before_tax_cents: Option<Cents>,
    /// Net imposable (ou « net fiscal »).
    #[serde(default)]
    pub net_taxable_cents: Option<Cents>,
    /// Impôt sur le revenu prélevé à la source.
    #[serde(default)]
    pub tax_cents: Option<Cents>,
    /// Taux du prélèvement à la source (0,054 = 5,4 %).
    #[serde(default)]
    pub tax_rate: Option<f64>,
    /// Net versé sur le compte.
    pub net_paid_cents: Cents,
    /// Primes du mois (brut), déjà comprises dans le brut.
    #[serde(default)]
    pub bonus_cents: Option<Cents>,
    /// Mutuelle (complémentaire santé), part salariale.
    #[serde(default)]
    pub health_cents: Option<Cents>,
    /// Prévoyance, part salariale.
    #[serde(default)]
    pub provident_cents: Option<Cents>,
    /// Titres-restaurant : part payée par le salarié (retenue) et par l'employeur.
    #[serde(default)]
    pub meal_employee_cents: Option<Cents>,
    #[serde(default)]
    pub meal_employer_cents: Option<Cents>,
    /// Coût total pour l'employeur (« total versé par l'employeur »).
    #[serde(default)]
    pub employer_cost_cents: Option<Cents>,
    #[serde(default)]
    pub note: String,
    /// « saisie » ou « pdf ».
    #[serde(default = "manual")]
    pub source: String,
}

fn manual() -> String {
    "saisie".into()
}

impl Payslip {
    pub fn date(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(&format!("{}-01", self.month), "%Y-%m-%d").ok()
    }

    pub fn year(&self) -> i32 {
        self.date().map_or(0, |d| d.year())
    }

    /// Règles du bulletin à sa date (prélèvement à la source, mutuelle…).
    pub fn era(&self) -> era::PayslipEra {
        era::of(&self.month)
    }

    /// Net avant impôt : écrit sur le bulletin, sinon net versé + impôt prélevé.
    pub fn net_before_tax(&self) -> Cents {
        self.net_before_tax_cents.unwrap_or(
            self.net_paid_cents
                + self.tax_cents.unwrap_or(0)
                + self.meal_employee_cents.unwrap_or(0),
        )
    }

    /// Net imposable : écrit sur le bulletin, sinon le net avant impôt (approximation).
    pub fn net_taxable(&self) -> Cents {
        self.net_taxable_cents
            .unwrap_or_else(|| self.net_before_tax())
    }

    pub fn validate(&self, today: NaiveDate) -> Result<()> {
        let bad = |m: &str| Err(Error::Invalid(m.into()));
        let Some(d) = self.date() else {
            return bad("mois du bulletin invalide (attendu AAAA-MM)");
        };
        if d > today {
            return bad("le bulletin ne peut pas être daté dans le futur");
        }
        if self.net_paid_cents <= 0 {
            return bad("le net versé doit être positif");
        }
        let amounts = [
            self.gross_cents,
            self.net_before_tax_cents,
            self.net_taxable_cents,
            self.tax_cents,
            self.bonus_cents,
            self.health_cents,
            self.provident_cents,
            self.meal_employee_cents,
            self.meal_employer_cents,
            self.employer_cost_cents,
        ];
        if amounts.iter().flatten().any(|a| *a < 0) {
            return bad("les montants du bulletin doivent être positifs");
        }
        if self.tax_rate.is_some_and(|r| !(0.0..=0.6).contains(&r)) {
            return bad("le taux de prélèvement à la source doit être compris entre 0 % et 60 %");
        }
        Ok(())
    }

    /// Champs indispensables à ce mois qui manquent : ceux qu'imprime tout
    /// bulletin de l'époque (pas d'impôt à la source avant 2019). Un bulletin
    /// importé auquel il en manque un passe par l'écran « À vérifier ».
    pub fn missing_required(&self) -> Vec<&'static str> {
        let mut out = vec![];
        if self.date().is_none() {
            out.push("le mois");
        }
        if self.employer.trim().is_empty() {
            out.push("l'employeur");
        }
        if self.gross_cents.is_none_or(|v| v <= 0) {
            out.push("le salaire brut");
        }
        if era::withholding(&self.month) && self.net_before_tax_cents.is_none_or(|v| v <= 0) {
            out.push("le net avant impôt");
        }
        if self.net_taxable_cents.is_none_or(|v| v <= 0) {
            out.push("le net imposable");
        }
        if era::withholding(&self.month) && self.tax_cents.is_none() && self.tax_rate.is_none() {
            out.push("l'impôt prélevé à la source");
        }
        if self.net_paid_cents <= 0 {
            out.push("le net payé");
        }
        out
    }

    /// Détails facultatifs que tout bulletin de l'époque devrait porter : la
    /// mutuelle (obligatoire depuis 2016, sauf dispense) et le coût employeur
    /// (bulletin clarifié, 2018). À compléter plus tard, jamais bloquants.
    pub fn missing_details(&self) -> Vec<&'static str> {
        self.missing_detail_fields()
            .into_iter()
            .map(|(_, label)| label)
            .collect()
    }

    /// Comme `missing_details`, avec le nom du champ (`health_cents`…) pour
    /// mettre ces champs en avant dans le formulaire.
    pub fn missing_detail_fields(&self) -> Vec<(&'static str, &'static str)> {
        let e = self.era();
        let mut out = vec![];
        if e.health_mandatory && self.health_cents.is_none() {
            out.push(("health_cents", "la mutuelle"));
        }
        if e.clarified && self.employer_cost_cents.is_none() {
            out.push(("employer_cost_cents", "le coût employeur"));
        }
        out
    }

    /// Raisons de montrer un bulletin importé avant de l'enregistrer : champ
    /// indispensable manquant, montant refusé, ou contrôle de cohérence qui
    /// signale une erreur de lecture probable. Un détail facultatif manquant
    /// (mutuelle, coût employeur…) n'en est jamais une : il se complète plus
    /// tard. Vide : le bulletin peut être enregistré tel quel.
    pub fn to_check(&self, today: NaiveDate) -> Vec<String> {
        let mut out = vec![];
        let missing = self.missing_required();
        if !missing.is_empty() {
            out.push(format!("Pas lu sur le bulletin : {}.", join_fr(&missing)));
        }
        if let Err(e) = self.validate(today) {
            out.push(capitalize(&e.to_string()));
        }
        out.extend(
            self.alerts()
                .into_iter()
                .filter(|a| a.blocking)
                .map(|a| a.text),
        );
        out
    }

    /// Le net payé se retrouve à 2 € près : net avant impôt − impôt, avec ou
    /// sans les titres-restaurant (certains logiciels de paie, Silae par
    /// exemple, les retirent déjà avant la ligne « Net à payer avant impôt »).
    /// `None` quand un des montants manque.
    fn net_chain_ok(&self) -> Option<bool> {
        let tax = if era::withholding(&self.month) {
            self.tax_cents?
        } else {
            self.tax_cents.unwrap_or(0)
        };
        let n = self.net_before_tax_cents?;
        let meal = self.meal_employee_cents.unwrap_or(0);
        Some(
            [n - tax, n - tax - meal]
                .iter()
                .any(|e| (self.net_paid_cents - e).abs() <= 2_00),
        )
    }

    /// Contrôles de cohérence avant enregistrement : des alertes, jamais bloquantes.
    pub fn checks(&self) -> Vec<String> {
        self.alerts().into_iter().map(|a| a.text).collect()
    }

    /// Contrôles de cohérence, chacun dit s'il trahit une erreur de lecture
    /// probable (`blocking` : le bulletin importé passe par « À vérifier ») ou
    /// une situation normale à signaler (indemnités hors brut…).
    pub fn alerts(&self) -> Vec<Alert> {
        let mut out = vec![];
        let block = |t: String| Alert {
            text: t,
            blocking: true,
        };
        let chain_ok = self.net_chain_ok();
        if let (Some(g), Some(n)) = (self.gross_cents, self.net_before_tax_cents)
            && g > 0
        {
            if n > g {
                // Net payé cohérent au centime près : les montants sont bien
                // lus, le net dépasse le brut à cause d'indemnités versées
                // hors salaire brut (activité partielle, indemnités journalières…).
                if chain_ok == Some(true) {
                    out.push(Alert {
                            text: "Le net avant impôt dépasse le brut : normal si le mois comporte des indemnités hors salaire brut (activité partielle, indemnités journalières de la Sécurité sociale…).".into(),
                            blocking: false,
                        });
                } else {
                    out.push(block(
                        "Le net avant impôt dépasse le brut : vérifie les deux montants.".into(),
                    ));
                }
            } else {
                let r = n as f64 / g as f64;
                if !(0.6..=0.9).contains(&r) {
                    out.push(block(format!(
                            "Le net représente {} du brut, d'habitude entre 75 et 80 % : vérifie le brut.",
                            pct(r)
                        )));
                }
            }
        }
        let withholding = era::withholding(&self.month);
        if chain_ok == Some(false)
            && let Some(n) = self.net_before_tax_cents
        {
            let t = self.tax_cents.unwrap_or(0);
            let expected = n - t - self.meal_employee_cents.unwrap_or(0);
            let gap = self.net_paid_cents - expected;
            out.push(block(format!(
                    "{}{} = {}, mais le net versé est {} (écart {}) : acompte, avance, remboursement de frais ou saisie sur salaire ?",
                    if withholding { "Net avant impôt − impôt" } else { "Net" },
                    if self.meal_employee_cents.is_some() { " − titres-restaurant" } else { "" },
                    euros(expected),
                    euros(self.net_paid_cents),
                    euros(gap)
                )));
        }
        if let (Some(b), Some(r), Some(t)) = (self.net_taxable_cents, self.tax_rate, self.tax_cents)
        {
            let expected = (b as f64 * r).round() as Cents;
            if (expected - t).abs() > 1_00 {
                out.push(block(format!(
                    "Impôt prélevé {} pour un taux de {} sur {} : on attendrait {}.",
                    euros(t),
                    pct(r),
                    euros(b),
                    euros(expected)
                )));
            }
        }
        if let (Some(b), Some(n)) = (self.net_taxable_cents, self.net_before_tax_cents)
            && n > 0
            && !(0.95..=1.3).contains(&(b as f64 / n as f64))
        {
            out.push(block("Le net imposable s'écarte beaucoup du net avant impôt : vérifie-le (ligne « Net imposable » ou « Net fiscal »).".into()));
        }
        if withholding {
            if self.tax_cents.is_none() && self.tax_rate.is_none() {
                // Déjà compté dans les champs indispensables manquants.
                out.push(Alert {
                    text: "Impôt prélevé à la source non renseigné : indique 0 si tu n'es pas imposable.".into(),
                    blocking: false,
                });
            }
        } else if self.tax_cents.is_some_and(|t| t > 0) {
            out.push(block(format!(
                "Le prélèvement à la source n'existe que depuis janvier 2019 : rien n'a été retenu sur un bulletin de {}. {}",
                self.month.get(..4).unwrap_or(""),
                if self.month.as_str() >= "2018-09" {
                    "La ligne d'impôt de fin 2018 n'était qu'une simulation : vide ce champ."
                } else {
                    "Ce montant est sans doute une autre ligne (CSG non déductible, total des retenues…) : vide ce champ."
                }
            )));
        }
        out
    }
}

/// Alerte de cohérence d'un bulletin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub text: String,
    /// Erreur de lecture probable : le bulletin importé est montré avant d'être enregistré.
    pub blocking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraKind {
    Interessement,
    Participation,
    /// Abondement de l'employeur sur le PEE ou le PER collectif.
    Abondement,
    /// Prime versée hors bulletin (prime de partage de la valeur…).
    Prime,
    /// Avantage en nature ou autre complément.
    Avantage,
}

impl ExtraKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interessement => "interessement",
            Self::Participation => "participation",
            Self::Abondement => "abondement",
            Self::Prime => "prime",
            Self::Avantage => "avantage",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "interessement" => Self::Interessement,
            "participation" => Self::Participation,
            "abondement" => Self::Abondement,
            "prime" => Self::Prime,
            "avantage" => Self::Avantage,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Interessement => "Intéressement",
            Self::Participation => "Participation",
            Self::Abondement => "Abondement",
            Self::Prime => "Prime hors bulletin",
            Self::Avantage => "Avantage",
        }
    }
}

/// Intéressement, participation, abondement ou prime versés hors bulletin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PayExtra {
    #[serde(default)]
    pub id: i64,
    pub person_id: i64,
    pub date: NaiveDate,
    pub kind: ExtraKind,
    pub amount_cents: Cents,
    /// Placé sur le PEE ou le PER (exonéré d'impôt sur le revenu) plutôt que perçu.
    #[serde(default)]
    pub placed: bool,
    #[serde(default)]
    pub label: String,
}

impl PayExtra {
    pub fn validate(&self, today: NaiveDate) -> Result<()> {
        if self.amount_cents <= 0 {
            return Err(Error::Invalid("le montant doit être positif".into()));
        }
        if self.date > today {
            return Err(Error::Invalid(
                "la date ne peut pas être dans le futur".into(),
            ));
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ analyse

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct YearStat {
    pub year: i32,
    /// Mois couverts par au moins un bulletin.
    pub months: u32,
    pub complete: bool,
    pub gross_cents: Cents,
    pub net_before_tax_cents: Cents,
    pub net_taxable_cents: Cents,
    pub tax_cents: Cents,
    pub net_paid_cents: Cents,
    pub bonus_cents: Cents,
    pub health_cents: Cents,
    pub provident_cents: Cents,
    pub meal_employee_cents: Cents,
    pub meal_employer_cents: Cents,
    pub employer_cost_cents: Cents,
    pub interessement_cents: Cents,
    pub participation_cents: Cents,
    pub abondement_cents: Cents,
    pub other_extras_cents: Cents,
    /// Épargne salariale placée (exonérée) plutôt que perçue.
    pub placed_cents: Cents,
    /// Net avant impôt mensuel moyen (pour comparer les années, primes comprises).
    pub monthly_net_cents: Cents,
    /// Taux moyen du prélèvement à la source sur l'année.
    pub tax_rate: Option<f64>,
    /// Année du prélèvement à la source (2019 et après) : avant, l'impôt se
    /// payait à part et n'apparaît pas sur les bulletins.
    pub withholding: bool,
    /// Part du brut qui arrive en net avant impôt.
    pub net_to_gross: Option<f64>,
    /// Évolution du net mensuel moyen sur un an.
    pub change: Option<f64>,
    pub inflation: f64,
    pub inflation_estimated: bool,
    /// Évolution du pouvoir d'achat (net corrigé de l'inflation).
    pub real_change: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthStat {
    pub month: String,
    pub gross_cents: Cents,
    pub net_before_tax_cents: Cents,
    pub net_paid_cents: Cents,
    pub tax_cents: Cents,
    pub bonus_cents: Cents,
}

/// Évolution sur toute la période suivie.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Trend {
    pub from_year: i32,
    pub to_year: i32,
    pub nominal: f64,
    pub inflation: f64,
    pub real: f64,
    /// Le net mensuel moyen de la dernière année, ramené en euros de la première.
    pub first_monthly_cents: Cents,
    pub last_monthly_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PersonSalary {
    pub person_id: i64,
    pub employer: String,
    pub last_month: String,
    /// Mois connus sur les 12 derniers.
    pub months_12m: u32,
    /// Net versé mensuel moyen sur 12 mois (primes lissées) : c'est lui que suit le budget.
    pub net_paid_monthly_cents: Cents,
    pub net_before_tax_monthly_cents: Cents,
    /// Net imposable annuel retenu pour le plafond PER et l'impôt.
    pub net_taxable_annual_cents: Cents,
    /// Année du net imposable retenu ; `None` = 12 derniers mois annualisés.
    pub taxable_year: Option<i32>,
    pub per_ceiling_cents: Cents,
    /// Net avant impôt mensuel / salaire net médian du privé.
    pub median_ratio: Option<f64>,
    pub last_tax_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SalaryReport {
    pub years: Vec<YearStat>,
    pub months: Vec<MonthStat>,
    pub trend: Option<Trend>,
    pub persons: Vec<PersonSalary>,
    pub total_net_paid_cents: Cents,
    pub total_tax_cents: Cents,
    pub payslips: u32,
    pub median_net_monthly_cents: Cents,
}

fn c(x: f64) -> Cents {
    x.round() as Cents
}

fn pct(r: f64) -> String {
    format!("{:.1} %", r * 100.0)
        .replace('.', ",")
        .replace(",0 %", " %")
}

pub fn euros(cents: Cents) -> String {
    crate::finance::euros(cents)
}

/// « a, b et c ».
pub fn join_fr(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} et {last}", rest.join(", ")),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// Mois « AAAA-MM » des 12 derniers mois révolus et du mois en cours.
fn last_12_months(today: NaiveDate) -> BTreeSet<String> {
    (0..12)
        .filter_map(|i| today.checked_sub_months(Months::new(i)))
        .map(|d| d.format("%Y-%m").to_string())
        .collect()
}

/// Plafond de déduction PER à partir du net imposable des salaires de l'année.
pub fn per_ceiling(net_taxable_annual: Cents) -> Cents {
    let pass = crate::finance::PASS_PREVIOUS_CENTS as f64;
    let base = tax::taxable_from_salaries(net_taxable_annual) as f64;
    c((base * 0.10).clamp(pass * 0.10, pass * 0.8))
}

/// Analyse des bulletins et compléments des personnes retenues.
pub fn report(
    payslips: &[Payslip],
    extras: &[PayExtra],
    persons: &[i64],
    today: NaiveDate,
    assumed_inflation: f64,
) -> SalaryReport {
    let slips: Vec<&Payslip> = payslips
        .iter()
        .filter(|p| persons.contains(&p.person_id) && p.date().is_some())
        .collect();
    let extras: Vec<&PayExtra> = extras
        .iter()
        .filter(|e| persons.contains(&e.person_id))
        .collect();

    // ---- années
    let mut years: BTreeMap<i32, YearStat> = BTreeMap::new();
    // mois couverts par personne et par année, pour la moyenne mensuelle
    let mut covered: BTreeMap<(i32, i64), BTreeSet<String>> = BTreeMap::new();
    let mut net_by: BTreeMap<(i32, i64), Cents> = BTreeMap::new();
    let mut tax_base: BTreeMap<i32, (Cents, Cents)> = BTreeMap::new();
    for p in &slips {
        let y = years.entry(p.year()).or_insert_with(|| YearStat {
            year: p.year(),
            ..Default::default()
        });
        y.gross_cents += p.gross_cents.unwrap_or(0);
        y.net_before_tax_cents += p.net_before_tax();
        y.net_taxable_cents += p.net_taxable();
        y.tax_cents += p.tax_cents.unwrap_or(0);
        y.net_paid_cents += p.net_paid_cents;
        y.bonus_cents += p.bonus_cents.unwrap_or(0);
        y.health_cents += p.health_cents.unwrap_or(0);
        y.provident_cents += p.provident_cents.unwrap_or(0);
        y.meal_employee_cents += p.meal_employee_cents.unwrap_or(0);
        y.meal_employer_cents += p.meal_employer_cents.unwrap_or(0);
        y.employer_cost_cents += p.employer_cost_cents.unwrap_or(0);
        covered
            .entry((p.year(), p.person_id))
            .or_default()
            .insert(p.month.clone());
        *net_by.entry((p.year(), p.person_id)).or_default() += p.net_before_tax();
        if let Some(t) = p.tax_cents {
            let e = tax_base.entry(p.year()).or_default();
            e.0 += t;
            e.1 += p.net_taxable();
        }
    }
    for e in &extras {
        let y = years.entry(e.date.year()).or_insert_with(|| YearStat {
            year: e.date.year(),
            ..Default::default()
        });
        match e.kind {
            ExtraKind::Interessement => y.interessement_cents += e.amount_cents,
            ExtraKind::Participation => y.participation_cents += e.amount_cents,
            ExtraKind::Abondement => y.abondement_cents += e.amount_cents,
            _ => y.other_extras_cents += e.amount_cents,
        }
        if e.placed {
            y.placed_cents += e.amount_cents;
        }
    }
    let current_year = today.year();
    let mut prev_monthly: Option<(i32, Cents)> = None;
    for (year, y) in years.iter_mut() {
        let per_person: Vec<(usize, Cents)> = covered
            .iter()
            .filter(|((yy, _), _)| yy == year)
            .map(|((yy, pid), months)| {
                (months.len(), net_by.get(&(*yy, *pid)).copied().unwrap_or(0))
            })
            .collect();
        y.months = per_person.iter().map(|(m, _)| *m as u32).max().unwrap_or(0);
        // Année passée avec (presque) tous ses bulletins.
        y.complete = *year < current_year && y.months >= 11;
        y.monthly_net_cents = per_person
            .iter()
            .filter(|(m, _)| *m > 0)
            .map(|(m, net)| net / *m as Cents)
            .sum();
        y.tax_rate = tax_base
            .get(year)
            .filter(|(_, b)| *b > 0)
            .map(|(t, b)| *t as f64 / *b as f64);
        y.withholding = era::withholding(&format!("{year:04}-12"));
        y.net_to_gross =
            (y.gross_cents > 0).then(|| y.net_before_tax_cents as f64 / y.gross_cents as f64);
        let (inf, est) = inflation_of(*year, assumed_inflation);
        y.inflation = inf;
        y.inflation_estimated = est;
        if y.monthly_net_cents > 0 {
            if let Some((py, pm)) = prev_monthly
                && py == year - 1
                && pm > 0
            {
                let ch = y.monthly_net_cents as f64 / pm as f64 - 1.0;
                y.change = Some(ch);
                y.real_change = Some((1.0 + ch) / (1.0 + inf) - 1.0);
            }
            prev_monthly = Some((*year, y.monthly_net_cents));
        }
    }

    // ---- tendance : de la première à la dernière année avec au moins 3 mois
    let usable: Vec<&YearStat> = years
        .values()
        .filter(|y| y.months >= 3 && y.monthly_net_cents > 0)
        .collect();
    let trend = match (usable.first(), usable.last()) {
        (Some(a), Some(b)) if b.year > a.year => {
            let nominal = b.monthly_net_cents as f64 / a.monthly_net_cents as f64 - 1.0;
            let inflation = ((a.year + 1)..=b.year)
                .map(|y| 1.0 + inflation_of(y, assumed_inflation).0)
                .product::<f64>()
                - 1.0;
            Some(Trend {
                from_year: a.year,
                to_year: b.year,
                nominal,
                inflation,
                real: (1.0 + nominal) / (1.0 + inflation) - 1.0,
                first_monthly_cents: a.monthly_net_cents,
                last_monthly_cents: b.monthly_net_cents,
            })
        }
        _ => None,
    };

    // ---- mois (somme des personnes)
    let mut months: BTreeMap<String, MonthStat> = BTreeMap::new();
    for p in &slips {
        let m = months.entry(p.month.clone()).or_insert_with(|| MonthStat {
            month: p.month.clone(),
            gross_cents: 0,
            net_before_tax_cents: 0,
            net_paid_cents: 0,
            tax_cents: 0,
            bonus_cents: 0,
        });
        m.gross_cents += p.gross_cents.unwrap_or(0);
        m.net_before_tax_cents += p.net_before_tax();
        m.net_paid_cents += p.net_paid_cents;
        m.tax_cents += p.tax_cents.unwrap_or(0);
        m.bonus_cents += p.bonus_cents.unwrap_or(0);
    }

    // ---- personnes
    let window = last_12_months(today);
    let mut people: Vec<PersonSalary> = vec![];
    let pids: BTreeSet<i64> = slips.iter().map(|p| p.person_id).collect();
    for pid in pids {
        let mine: Vec<&&Payslip> = slips.iter().filter(|p| p.person_id == pid).collect();
        let last = mine
            .iter()
            .max_by(|a, b| a.month.cmp(&b.month))
            .expect("au moins un bulletin");
        let recent: Vec<&&&Payslip> = mine.iter().filter(|p| window.contains(&p.month)).collect();
        let recent_months: BTreeSet<&str> = recent.iter().map(|p| p.month.as_str()).collect();
        let n = recent_months.len() as Cents;
        let sum = |f: &dyn Fn(&Payslip) -> Cents| -> Cents { recent.iter().map(|p| f(p)).sum() };
        let (net_paid_monthly, net_before_monthly) = if n > 0 {
            (
                sum(&|p| p.net_paid_cents) / n,
                sum(&|p| p.net_before_tax()) / n,
            )
        } else {
            (0, 0)
        };
        // Plafond PER des versements de cette année : revenus de l'an dernier s'ils sont complets.
        let last_year = today.year() - 1;
        let ly: Vec<&&Payslip> = mine
            .iter()
            .filter(|p| p.year() == last_year)
            .copied()
            .collect();
        let ly_months: BTreeSet<&str> = ly.iter().map(|p| p.month.as_str()).collect();
        let (taxable, taxable_year) = if ly_months.len() >= 11 {
            (
                ly.iter().map(|p| p.net_taxable()).sum::<Cents>(),
                Some(last_year),
            )
        } else if n > 0 {
            (sum(&|p| p.net_taxable()) * 12 / n, None)
        } else {
            let all_months: BTreeSet<&str> = mine.iter().map(|p| p.month.as_str()).collect();
            (
                mine.iter().map(|p| p.net_taxable()).sum::<Cents>() * 12
                    / all_months.len().max(1) as Cents,
                None,
            )
        };
        let ratio = (net_before_monthly > 0)
            .then(|| net_before_monthly as f64 / INSEE_MEDIAN_NET_MONTHLY_CENTS as f64);
        people.push(PersonSalary {
            person_id: pid,
            employer: last.employer.clone(),
            last_month: last.month.clone(),
            months_12m: n as u32,
            net_paid_monthly_cents: net_paid_monthly,
            net_before_tax_monthly_cents: net_before_monthly,
            net_taxable_annual_cents: taxable,
            taxable_year,
            per_ceiling_cents: per_ceiling(taxable),
            median_ratio: ratio,
            last_tax_rate: last.tax_rate,
        });
    }

    SalaryReport {
        total_net_paid_cents: slips.iter().map(|p| p.net_paid_cents).sum(),
        total_tax_cents: slips.iter().filter_map(|p| p.tax_cents).sum(),
        payslips: slips.len() as u32,
        years: years.into_values().collect(),
        months: months.into_values().collect(),
        trend,
        persons: people,
        median_net_monthly_cents: INSEE_MEDIAN_NET_MONTHLY_CENTS,
    }
}

/// Net versé mensuel moyen des 12 derniers mois d'une personne : ce que suit une
/// ligne « Salaire » du budget reliée aux bulletins.
pub fn linked_monthly(payslips: &[Payslip], person_id: i64, today: NaiveDate) -> Option<Cents> {
    let r = report(payslips, &[], &[person_id], today, 0.02);
    r.persons
        .first()
        .filter(|p| p.months_12m > 0)
        .map(|p| p.net_paid_monthly_cents)
}

/// Net imposable annuel de chaque personne qui a des bulletins (plafond PER).
pub fn taxable_by_person(payslips: &[Payslip], today: NaiveDate) -> BTreeMap<i64, Cents> {
    let ids: BTreeSet<i64> = payslips.iter().map(|p| p.person_id).collect();
    let ids: Vec<i64> = ids.into_iter().collect();
    report(payslips, &[], &ids, today, 0.02)
        .persons
        .into_iter()
        .map(|p| (p.person_id, p.net_taxable_annual_cents))
        .collect()
}

// ------------------------------------------------------------------ conseils

/// Ce que les conseils ont besoin de savoir en dehors des bulletins.
pub struct AdviceInputs {
    /// Autres revenus mensuels du périmètre (loyers, pensions, salaires sans bulletins…).
    pub other_income_monthly_cents: Cents,
    pub expenses_monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    /// « operations », « budget » ou « aucune ».
    pub expenses_source: String,
    /// Épargne réellement mesurée (taux de référence), si connue.
    pub actual_monthly_cents: Option<Cents>,
    pub actual_source: String,
    /// Manque pour l'épargne de précaution (négatif = surplus).
    pub emergency_gap_cents: Cents,
    pub emergency_target_cents: Cents,
    /// Impôt du foyer fiscal (avis saisi ou estimation), s'il est calculable.
    pub tax: Option<TaxEstimate>,
    /// Les versements PER ne sont plus déductibles à partir de 70 ans (LF 2026) :
    /// vrai si tous les adultes du foyer fiscal ont passé cet âge.
    pub per_too_old: bool,
    /// Adultes de 70 ans ou plus : leur plafond PER n'est pas retenu.
    pub per_too_old_persons: Vec<i64>,
    /// Versements faits cette année sur les PER du foyer fiscal (hausses du
    /// total versé datées de l'année) : à retrancher du plafond.
    pub per_paid_cents: Cents,
    /// Tranche à la sortie du PER et horizon, d'après la retraite estimée
    /// (`per::guess_exit`) ; absent : une tranche en dessous de l'actuelle.
    pub per_exit: Option<per::ExitGuess>,
    pub has_pee: bool,
    pub has_per: bool,
    /// Le foyer a un LEP : la précaution s'y place d'abord.
    pub has_lep: bool,
    /// Revenu fiscal de référence de l'avis d'impôt, s'il est saisi.
    pub rfr_cents: Option<Cents>,
    /// Projets d'épargne en cours (projects::Summary) : effort mensuel total.
    pub projects_monthly_cents: Cents,
    pub projects_count: usize,
    pub projects_late: usize,
    /// Dépenses qui reviennent (projects::Summary) : total à mettre de côté par
    /// mois et nombre. Ce sont des dépenses lissées, pas de l'épargne.
    pub provisions_monthly_cents: Cents,
    pub provisions_count: usize,
}

/// Chiffres de l'avis d'impôt, saisis par l'utilisateur : ils font foi sur l'estimation.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TaxNotice {
    /// Année des revenus (avis reçu l'année suivante).
    pub year: Option<i32>,
    /// Revenu net imposable du foyer.
    pub taxable_cents: Option<Cents>,
    /// Revenu fiscal de référence.
    pub rfr_cents: Option<Cents>,
    pub parts: Option<f64>,
    /// Taux de prélèvement à la source, en fraction (0,075 = 7,5 %).
    pub withholding_rate: Option<f64>,
    /// Plafond épargne retraite disponible du foyer (reports compris).
    pub per_room_cents: Option<Cents>,
    /// Case T : parent qui vit seul.
    pub lives_alone: Option<bool>,
    /// Réductions d'impôt (dons, investissement locatif, frais de scolarité…) :
    /// non remboursables, elles ne peuvent pas rendre l'impôt négatif.
    pub reductions_cents: Option<Cents>,
    /// Crédits d'impôt (emploi à domicile, garde d'enfant…) : remboursés même
    /// au-delà de l'impôt, ils ne changent pas l'intérêt d'une déduction.
    pub credits_cents: Option<Cents>,
}

impl TaxNotice {
    pub fn is_empty(&self) -> bool {
        self.taxable_cents.is_none()
            && self.parts.is_none()
            && self.withholding_rate.is_none()
            && self.per_room_cents.is_none()
            && self.rfr_cents.is_none()
            && self.reductions_cents.is_none()
            && self.credits_cents.is_none()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TaxEstimate {
    /// Revenu net imposable du foyer (après l'abattement de 10 %).
    pub taxable_cents: Cents,
    pub parts: f64,
    pub couple: bool,
    pub single_parent: bool,
    pub tax_cents: Cents,
    /// Taux de la tranche atteinte (0, 11, 30, 41 ou 45 %).
    pub marginal_rate: f64,
    /// Impôt en plus pour 1 000 € de revenu en plus : tient compte de la décote et du plafonnement.
    pub effective_rate: f64,
    pub average_rate: Option<f64>,
    pub qf_capped: bool,
    pub decote_cents: Cents,
    /// true si le revenu et les parts viennent de l'avis d'impôt.
    pub from_notice: bool,
    pub per_room_cents: Option<Cents>,
    pub withholding_rate: Option<f64>,
    /// Parts calculées d'après les personnes du foyer, pour contrôler l'avis.
    pub computed_parts: f64,
    /// Revenu retenu pour le seul taux effectif (micro au versement
    /// libératoire, après abattement) : il relève le taux appliqué au reste.
    pub effective_rate_extra_cents: Cents,
    /// Réductions et crédits d'impôt de l'avis (0 s'ils ne sont pas saisis).
    pub reductions_cents: Cents,
    pub credits_cents: Cents,
    /// Impôt après réductions, 0 sous le seuil de recouvrement de 61 € (avant crédits).
    pub net_tax_cents: Cents,
}

impl TaxEstimate {
    pub fn household(&self) -> tax::Household {
        tax::Household {
            parts: self.parts,
            couple: self.couple,
            single_parent: self.single_parent,
        }
    }

    /// Impôt du barème (plafonnement et décote compris) pour un revenu imposable.
    fn bareme_at(&self, taxable_cents: Cents) -> Cents {
        tax::compute_effective(
            taxable_cents.max(0),
            self.effective_rate_extra_cents,
            self.household(),
        )
        .tax_cents
    }

    /// Impôt du barème au revenu actuel, avant réductions et crédits.
    pub fn gross_tax_cents(&self) -> Cents {
        self.bareme_at(self.taxable_cents)
    }

    /// Impôt réellement dû pour un revenu imposable : barème, moins les
    /// réductions (sans devenir négatif), ramené à 0 sous 61 €. Les crédits
    /// d'impôt, remboursés de toute façon, n'y entrent pas.
    pub fn net_tax_at(&self, taxable_cents: Cents) -> Cents {
        let t = (self.bareme_at(taxable_cents) - self.reductions_cents.max(0)).max(0);
        if t < per::RECOVERY_THRESHOLD_CENTS {
            0
        } else {
            t
        }
    }

    /// Impôt évité par une déduction (versement PER), tranche par tranche, sur
    /// l'impôt réellement dû (réductions et seuil de 61 € compris).
    pub fn saving(&self, deduction_cents: Cents) -> Cents {
        let d = deduction_cents.clamp(0, self.taxable_cents.max(0));
        self.net_tax_at(self.taxable_cents) - self.net_tax_at(self.taxable_cents - d)
    }
}

/// Foyer fiscal tel que l'app le connaît : adultes imposés ensemble, enfants à
/// charge, parent isolé, et revenu imposable estimé d'après les bulletins.
pub struct TaxHousehold {
    pub adults: u32,
    pub children: u32,
    pub lives_alone: bool,
    /// Revenu net imposable estimé (abattement de 10 % déjà appliqué par personne).
    pub taxable_cents: Cents,
    /// Revenu micro soumis au versement libératoire, après abattement : hors
    /// barème, mais retenu pour le taux effectif (CGI art. 197 C).
    pub effective_rate_extra_cents: Cents,
}

/// Revenus d'un adulte du foyer fiscal, avant les abattements.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PersonIncome {
    /// Salaires au net imposable (avant l'abattement de 10 % pour frais).
    pub salaries_cents: Cents,
    /// Pensions et retraites au net imposable (avant leur abattement de 10 %).
    pub pensions_cents: Cents,
    /// Revenus déjà nets de leur abattement : indépendant, loyers en micro-foncier.
    pub other_cents: Cents,
}

/// Revenu net imposable du foyer : abattement de 10 % des salaires par
/// personne, abattement des pensions plafonné pour tout le foyer.
pub fn household_taxable(persons: &[PersonIncome]) -> Cents {
    let salaries: Cents = persons
        .iter()
        .map(|p| tax::taxable_from_salaries(p.salaries_cents))
        .sum();
    let pensions: Vec<Cents> = persons.iter().map(|p| p.pensions_cents).collect();
    let other: Cents = persons.iter().map(|p| p.other_cents).sum();
    salaries + tax::taxable_from_pensions(&pensions) + other
}

/// Impôt du foyer : l'avis saisi fait foi (revenu, parts), sinon estimation.
pub fn estimate_tax(h: &TaxHousehold, notice: Option<&TaxNotice>) -> Option<TaxEstimate> {
    let notice = notice.filter(|n| !n.is_empty());
    let lives_alone = notice.and_then(|n| n.lives_alone).unwrap_or(h.lives_alone);
    let computed_parts = tax::parts(h.adults, h.children, lives_alone);
    let taxable = notice
        .and_then(|n| n.taxable_cents)
        .unwrap_or(h.taxable_cents);
    if taxable <= 0 {
        return None;
    }
    let parts = notice
        .and_then(|n| n.parts)
        .filter(|p| *p >= 1.0)
        .unwrap_or(computed_parts);
    let couple = h.adults >= 2 && parts >= 2.0;
    let household = tax::Household {
        parts,
        couple,
        single_parent: !couple && lives_alone && h.children > 0,
    };
    let extra = h.effective_rate_extra_cents.max(0);
    let r = tax::compute_effective(taxable, extra, household);
    Some(TaxEstimate {
        taxable_cents: taxable,
        parts,
        couple,
        single_parent: household.single_parent,
        tax_cents: r.tax_cents,
        marginal_rate: r.bracket_rate,
        effective_rate: tax::effective_marginal_with(taxable, extra, household),
        average_rate: ratio(r.tax_cents, taxable),
        qf_capped: r.qf_capped,
        decote_cents: r.decote_cents,
        from_notice: notice.and_then(|n| n.taxable_cents).is_some(),
        per_room_cents: notice.and_then(|n| n.per_room_cents),
        withholding_rate: notice.and_then(|n| n.withholding_rate),
        computed_parts,
        effective_rate_extra_cents: extra,
        reductions_cents: notice.and_then(|n| n.reductions_cents).unwrap_or(0).max(0),
        credits_cents: notice.and_then(|n| n.credits_cents).unwrap_or(0).max(0),
        net_tax_cents: 0,
    })
    .map(|mut t| {
        t.net_tax_cents = t.net_tax_at(t.taxable_cents);
        t
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Step {
    pub key: &'static str,
    pub title: String,
    pub detail: String,
    /// Montant en jeu (versement conseillé, plafond…).
    pub amount_cents: Option<Cents>,
    /// Gain estimé (impôt évité, abondement capté), par an.
    pub gain_cents: Option<Cents>,
    pub done: bool,
    /// Étape écartée (pas prioritaire), à ne pas montrer comme faite.
    pub skipped: bool,
    /// Écran où agir : « patrimoine », « objectifs »… et onglet.
    pub view: Option<&'static str>,
    pub tab: Option<&'static str>,
    pub action: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Advice {
    pub salary_monthly_cents: Cents,
    pub other_income_monthly_cents: Cents,
    pub expenses_monthly_cents: Cents,
    pub essential_monthly_cents: Cents,
    pub expenses_source: String,
    /// Revenus − dépenses actuelles.
    pub possible_monthly_cents: Cents,
    /// Revenus − dépenses contraintes seulement.
    pub max_monthly_cents: Cents,
    pub possible_rate: Option<f64>,
    pub max_rate: Option<f64>,
    pub actual_monthly_cents: Option<Cents>,
    pub actual_source: String,
    pub tax: Option<TaxEstimate>,
    pub steps: Vec<Step>,
    pub notes: Vec<String>,
    /// Intérêt d'un versement PER (source unique : `per::evaluate`).
    pub per: Option<per::PerAdvice>,
}

fn ratio(a: Cents, b: Cents) -> Option<f64> {
    (b > 0).then(|| a as f64 / b as f64)
}

/// Plafond de revenu fiscal de référence pour ouvrir un LEP en 2026 : 23 028 €
/// pour une part, plus 6 149 € par demi-part supplémentaire (35 326 € pour deux
/// parts, 47 624 € pour trois). Ce sont les plafonds 2025 (22 823 € pour une
/// part) relevés de 0,9 % par la loi de finances 2026 (CMF art. R221-34, qui
/// renvoie au I de l'article 1417 du CGI). Sources : La finance pour tous,
/// « Livret d'épargne populaire : plafonds de revenus pour 2026 » (22/04/2026),
/// concordant avec le tableau 2025 d'economie.gouv.fr ; service-public.fr (F2367)
/// n'était pas joignable depuis l'environnement de vérification (05/12/2026).
pub fn lep_rfr_limit(parts: f64) -> Cents {
    let halves = ((parts.max(1.0) - 1.0) * 2.0).round() as Cents;
    23_028_00 + halves * 6_149_00
}

/// Statistiques d'épargne et plan d'action dans l'ordre conseillé : précaution,
/// abondement de l'employeur, PER si la tranche le justifie, puis placements.
pub fn advice(
    r: &SalaryReport,
    inp: &AdviceInputs,
    extras: &[PayExtra],
    persons: &[i64],
    today: NaiveDate,
) -> Advice {
    let salary: Cents = r.persons.iter().map(|p| p.net_paid_monthly_cents).sum();
    let income = salary + inp.other_income_monthly_cents;
    let possible = income - inp.expenses_monthly_cents;
    let max = income - inp.essential_monthly_cents;
    let mut steps = vec![];
    let mut notes = vec![];
    let has_expenses = inp.expenses_monthly_cents > 0;
    if !has_expenses {
        notes.push("Dépenses inconnues : importe tes relevés ou remplis ton budget pour chiffrer l'épargne possible.".into());
    }
    let left = possible.max(0);
    let mut pending_precaution = false;

    let tax = inp.tax.clone();
    // Taux réel d'un euro de plus ou de moins (décote et plafonnement compris).
    let tmi = tax.as_ref().map_or(0.0, |t| t.effective_rate);

    // 1. Épargne de précaution : d'abord sur le LEP (mieux rémunéré) si le foyer
    // en a un ou si son revenu fiscal de référence y donne droit.
    let parts = tax.as_ref().map_or(1.0, |t| t.parts);
    let lep_eligible = inp.has_lep || inp.rfr_cents.is_some_and(|rfr| rfr <= lep_rfr_limit(parts));
    let where_ = if lep_eligible {
        "D'abord sur ton LEP (2,5 %, jusqu'à 10 000 €), puis sur un Livret A ou un LDDS (1,7 %), disponibles à tout moment."
    } else {
        "Sur un Livret A ou un LDDS, disponibles à tout moment."
    };
    let mut precaution_monthly = 0;
    let mut precaution_months = None;
    if inp.emergency_target_cents > 0 {
        if inp.emergency_gap_cents > 0 {
            let monthly = left.min(inp.emergency_gap_cents);
            let months = (monthly > 0)
                .then(|| (inp.emergency_gap_cents as f64 / monthly as f64).ceil() as i64);
            precaution_monthly = monthly;
            precaution_months = months;
            steps.push(Step {
                key: "precaution",
                title: format!("Compléter ton épargne de précaution : il manque {}", euros(inp.emergency_gap_cents)),
                detail: match months {
                    Some(m) => format!("{where_} À {} par mois, c'est fait en {m} mois. C'est la priorité avant d'investir.", euros(monthly)),
                    None => format!("{where_} C'est la priorité avant d'investir."),
                },
                amount_cents: Some(inp.emergency_gap_cents),
                gain_cents: None,
                done: false,
                skipped: false,
                // La cible (en mois) se règle dans l'étape même, sur le plan d'épargne.
                view: None,
                tab: None,
                action: None,
            });
            pending_precaution = true;
        } else {
            steps.push(Step {
                key: "precaution",
                title: "Épargne de précaution au complet".into(),
                detail: format!(
                    "Tes liquidités couvrent ta cible de {}. Le surplus peut travailler ailleurs.",
                    euros(inp.emergency_target_cents)
                ),
                amount_cents: None,
                gain_cents: None,
                done: true,
                skipped: false,
                view: None,
                tab: None,
                action: None,
            });
        }
    }

    // 1 bis. Projets d'épargne nommés : l'effort qu'ils demandent est pris avant d'investir.
    let projects = inp.projects_monthly_cents.max(0);
    if inp.projects_count > 0 {
        let n = inp.projects_count;
        let plural = if n > 1 { "s" } else { "" };
        let mut detail = if projects == 0 {
            format!(
                "Le{plural} {n} projet{plural} en cours {} financé{plural} : il ne reste qu'à attendre la date.",
                if n > 1 { "sont" } else { "est" }
            )
        } else if has_expenses && precaution_monthly > 0 && projects > left - precaution_monthly {
            // La précaution passe d'abord : elle prend sa part du reste avant les projets.
            format!(
                "Ta précaution passe d'abord : {} par mois{}. Il reste environ {} par mois pour {} projet{plural}, qui demande{} {} : repousse une date, vise moins, ou commence par le plus urgent une fois la précaution complète.",
                euros(precaution_monthly),
                precaution_months
                    .map(|m| format!(" pendant {m} mois"))
                    .unwrap_or_default(),
                euros(left - precaution_monthly),
                if n > 1 {
                    format!("tes {n}")
                } else {
                    "ton".into()
                },
                if n > 1 { "nt" } else { "" },
                euros(projects)
            )
        } else if has_expenses && projects > left {
            format!(
                "Tes {n} projet{plural} demande{} {} par mois, mais tu peux épargner environ {} : repousse une date, vise moins, ou commence par le plus urgent.",
                if n > 1 { "nt" } else { "" },
                euros(projects),
                euros(left)
            )
        } else {
            format!(
                "Un virement programmé juste après la paie vers le compte de chaque projet, pour {n} projet{plural} en cours."
            )
        };
        if inp.projects_late > 0 {
            detail.push_str(&format!(
                " {} projet{} en retard sur sa date.",
                inp.projects_late,
                if inp.projects_late > 1 { "s" } else { "" }
            ));
        }
        steps.push(Step {
            key: "projets",
            title: if projects > 0 {
                format!(
                    "Mettre de côté pour tes projets : {} par mois",
                    euros(projects)
                )
            } else {
                "Tes projets sont financés".into()
            },
            detail,
            amount_cents: Some(projects),
            gain_cents: None,
            done: projects == 0,
            skipped: false,
            view: Some("objectifs"),
            tab: Some("plan"),
            action: None,
        });
    }
    let left = (left - projects).max(0);

    // 1 ter. Dépenses qui reviennent : des dépenses lissées, pas de l'épargne. Elles
    // ne retirent rien à ce qui reste à placer quand les dépenses viennent des
    // relevés (elles y sont déjà, en moyenne sur 12 mois).
    if inp.provisions_count > 0 && inp.provisions_monthly_cents > 0 {
        let n = inp.provisions_count;
        let plural = if n > 1 { "s" } else { "" };
        let basis = if inp.expenses_source == "operations" {
            "Elles sont déjà comptées dans tes dépenses moyennes des 12 derniers mois : ce n'est pas de l'épargne en plus, juste de l'argent à ne pas dépenser avant l'échéance."
        } else {
            "Vérifie qu'elles figurent dans ton budget, ramenées au mois : ce n'est pas de l'épargne en plus, juste de l'argent à ne pas dépenser avant l'échéance."
        };
        steps.push(Step {
            key: "provisions",
            title: format!(
                "Mettre de côté pour tes dépenses qui reviennent : {} par mois",
                euros(inp.provisions_monthly_cents)
            ),
            detail: format!(
                "{n} dépense{plural} espacée{plural} (taxe, assurance…). {basis} Un virement programmé chaque mois vers un livret à part évite la mauvaise surprise le jour du paiement."
            ),
            amount_cents: Some(inp.provisions_monthly_cents),
            gain_cents: None,
            done: false,
            skipped: false,
            view: Some("objectifs"),
            tab: Some("plan"),
            action: None,
        });
    }

    // 2. Épargne salariale : abondement et intéressement placé
    let since = today.checked_sub_months(Months::new(12)).unwrap_or(today);
    let recent: Vec<&PayExtra> = extras
        .iter()
        .filter(|e| persons.contains(&e.person_id) && e.date > since)
        .collect();
    let matched: Cents = recent
        .iter()
        .filter(|e| e.kind == ExtraKind::Abondement)
        .map(|e| e.amount_cents)
        .sum();
    let not_placed: Cents = recent
        .iter()
        .filter(|e| {
            matches!(e.kind, ExtraKind::Interessement | ExtraKind::Participation) && !e.placed
        })
        .map(|e| e.amount_cents)
        .sum();
    if not_placed > 0 {
        let gain = c(not_placed as f64 * tmi);
        steps.push(Step {
            key: "interessement",
            title: format!("Placer ton intéressement et ta participation ({} perçus sur 12 mois)", euros(not_placed)),
            detail: if tmi > 0.0 {
                format!("Perçus, ils sont imposés : environ {} d'impôt pour 100 € avec ta tranche. Placés sur le PEE ou le PER collectif, ils sont exonérés d'impôt sur le revenu (la CSG-CRDS de 9,7 % reste prélevée) : environ {} gardés en plus, et ils peuvent déclencher l'abondement de ton employeur. Ils sont bloqués 5 ans sur le PEE, sauf cas de déblocage (achat de la résidence principale, mariage, naissance…).", euros(c(10_000.0 * tmi)), euros(gain))
            } else {
                "Placés sur le PEE ou le PER collectif, ils peuvent déclencher l'abondement de ton employeur. Ils sont bloqués 5 ans sur le PEE, sauf cas de déblocage (achat de la résidence principale, mariage, naissance…).".into()
            },
            amount_cents: Some(not_placed),
            gain_cents: (gain > 0).then_some(gain),
            done: false,
            skipped: false,
            view: None,
            tab: None,
            action: None,
        });
    }
    if matched > 0 {
        let room = PEE_MATCH_CAP_CENTS - matched;
        steps.push(Step {
            key: "abondement",
            title: format!("Abondement de l'employeur : {} reçus sur 12 mois", euros(matched)),
            detail: if room > 0 {
                format!("C'est de l'argent offert : vérifie dans ton accord d'entreprise combien il faut verser pour toucher l'abondement maximal. La loi le plafonne à {} par an sur le PEE (8 % du plafond de la Sécurité sociale) et à {} sur le PER collectif (16 %).", euros(PEE_MATCH_CAP_CENTS), euros(PER_COLLECTIF_MATCH_CAP_CENTS))
            } else {
                "Tu touches l'abondement maximal du PEE : bravo.".into()
            },
            amount_cents: Some(matched),
            gain_cents: None,
            done: room <= 0,
            skipped: false,
            view: None,
            tab: None,
            action: None,
        });
    } else if inp.has_pee || !r.persons.is_empty() {
        steps.push(Step {
            key: "abondement",
            title: "Vérifier l'abondement de ton employeur".into(),
            detail: format!("Si ton entreprise a un PEE ou un PER collectif, elle complète souvent tes versements : jusqu'à {} offerts par an sur le PEE. C'est le meilleur rendement possible : demande l'accord d'entreprise aux RH, puis note l'abondement reçu ici.", euros(PEE_MATCH_CAP_CENTS)),
            amount_cents: None,
            gain_cents: None,
            done: false,
            skipped: false,
            view: None,
            tab: None,
            action: None,
        });
    }

    // 3. PER : verdict du moteur unique (salary::per) — économie réelle sur
    // l'impôt dû, montant utile, sortie imposée, comparaison PEA / assurance vie.
    let computed_ceiling: Cents = r
        .persons
        .iter()
        .filter(|p| !inp.per_too_old_persons.contains(&p.person_id))
        .map(|p| p.per_ceiling_cents)
        .sum();
    let from_notice = tax.as_ref().and_then(|t| t.per_room_cents);
    let ceiling = from_notice.unwrap_or(computed_ceiling);
    let per_advice = tax.as_ref().filter(|_| ceiling > 0).map(|t| {
        per::evaluate(&per::PerInputs {
            tax: t,
            ceiling_cents: ceiling,
            ceiling_from_notice: from_notice.is_some(),
            paid_cents: inp.per_paid_cents,
            all_too_old: inp.per_too_old,
            some_too_old: !inp.per_too_old_persons.is_empty(),
            exit: inp
                .per_exit
                .clone()
                .unwrap_or_else(|| per::guess_exit(Some(t), &[], None, today)),
            precaution_gap_cents: if inp.emergency_target_cents > 0 {
                inp.emergency_gap_cents.max(0)
            } else {
                0
            },
            // Capacité d'épargne sur un an, seulement si revenus et dépenses sont connus.
            yearly_capacity_cents: (has_expenses && income > 0).then_some(left * 12),
            today,
        })
    });
    if let Some(p) = &per_advice {
        use per::Verdict as V;
        let shown_gain = matches!(p.verdict, V::Interessant | V::Neutre | V::PasMaintenant);
        steps.push(Step {
            key: "per",
            title: p.title.clone(),
            detail: p.detail.clone(),
            amount_cents: match p.verdict {
                V::TropAge | V::ImpotNul => None,
                V::PlafondAtteint => Some(p.ceiling_cents),
                _ => Some(p.amount_cents),
            },
            gain_cents: shown_gain.then_some(p.saving_cents),
            done: p.verdict == V::PlafondAtteint,
            skipped: matches!(
                p.verdict,
                V::TropAge | V::ImpotNul | V::PasInteressant | V::Neutre
            ),
            view: (p.verdict == V::Interessant).then_some("objectifs"),
            tab: None,
            action: (p.verdict == V::Interessant).then(|| "Voir les plafonds".into()),
        });
    }

    // 4. Le reste : placements de long terme
    if left > 0 && has_expenses {
        steps.push(Step {
            key: "investir",
            title: if pending_precaution {
                format!("Ensuite, investir environ {} par mois", euros(left))
            } else {
                format!("Investir le reste : environ {} par mois", euros(left))
            },
            detail: "Un versement programmé chaque mois, juste après la paie : PEA (fonds indiciels actions) pour le long terme, assurance vie pour les projets à plus de 8 ans et la transmission.".into(),
            amount_cents: Some(left),
            gain_cents: None,
            done: false,
            skipped: false,
            view: Some("objectifs"),
            tab: None,
            action: Some("Simuler dans mes projections".into()),
        });
    }

    // Statistiques complémentaires
    if let Some(t) = &r.trend
        && t.to_year > t.from_year
    {
        notes.push(if t.real >= 0.0 {
                format!("Depuis {}, ton salaire net a progressé de {} et l'inflation de {} : ton pouvoir d'achat a gagné {}.", t.from_year, pct(t.nominal), pct(t.inflation), pct(t.real))
            } else {
                format!("Depuis {}, ton salaire net a progressé de {} mais l'inflation de {} : ton pouvoir d'achat a reculé de {}. Un argument pour ta prochaine négociation.", t.from_year, pct(t.nominal), pct(t.inflation), pct(-t.real))
            });
    }
    if let Some(y) = r.years.iter().rev().find(|y| y.meal_employer_cents > 0) {
        notes.push(format!(
            "Titres-restaurant {} : {} payés par ton employeur, sans impôt ni cotisations.",
            y.year,
            euros(y.meal_employer_cents)
        ));
    }
    if let Some(y) = r
        .years
        .iter()
        .rev()
        .find(|y| y.health_cents + y.provident_cents > 0)
    {
        notes.push(format!(
            "Mutuelle et prévoyance {} : {} de ta poche sur l'année.",
            y.year,
            euros(y.health_cents + y.provident_cents)
        ));
    }

    Advice {
        salary_monthly_cents: salary,
        other_income_monthly_cents: inp.other_income_monthly_cents,
        expenses_monthly_cents: inp.expenses_monthly_cents,
        essential_monthly_cents: inp.essential_monthly_cents,
        expenses_source: inp.expenses_source.clone(),
        possible_monthly_cents: possible,
        max_monthly_cents: max,
        possible_rate: ratio(possible, income),
        max_rate: ratio(max, income),
        actual_monthly_cents: inp.actual_monthly_cents,
        actual_source: inp.actual_source.clone(),
        tax,
        steps,
        notes,
        per: per_advice,
    }
}

#[cfg(test)]
mod tests;
