//! Crédit immobilier : tableau d'amortissement complet.
//!
//! Chaque échéance se décompose en capital (qui enrichit : la dette baisse),
//! intérêts et assurance (des coûts, comme un loyer). En début de prêt, les
//! intérêts et l'assurance pèsent lourd et le capital remboursé est faible :
//! le capital restant dû suit donc une courbe, pas une droite.
//!
//! Gère : différé partiel ou total, paliers de mensualité, prêt in fine,
//! assurance sur le capital initial ou restant dû avec une quotité par
//! emprunteur, frais de dossier et de garantie, remboursements anticipés, et le
//! tableau d'amortissement fourni par la banque (qui fait alors foi).

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::Cents;

/// Nature du prêt : change le calcul seulement pour le prêt in fine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoanKind {
    /// Prêt bancaire classique, mensualités constantes.
    #[default]
    Amortissable,
    /// Prêt à taux zéro (souvent avec un différé).
    Ptz,
    /// Prêt employeur / Action Logement (taux réduit).
    Employeur,
    /// Intérêts seuls chaque mois, capital remboursé en une fois à la fin.
    InFine,
    Autre,
}

/// Différé d'amortissement en début de prêt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Deferral {
    #[default]
    Aucun,
    /// On paie les intérêts (et l'assurance), pas le capital.
    Partiel,
    /// On ne paie rien (sauf l'assurance) : les intérêts s'ajoutent au capital dû.
    Total,
}

/// Base de calcul de l'assurance emprunteur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InsuranceBase {
    /// Montant fixe pendant tout le prêt (contrats groupe des banques, souvent).
    #[default]
    Initial,
    /// Calculée sur le capital restant dû : baisse avec le temps (délégation).
    Restant,
}

/// Emprunteur assuré et sa quotité (part du prêt couverte en cas de décès).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Borrower {
    pub person_id: Option<i64>,
    /// 50 à 100 % par personne ; 200 % au total = chacun couvert à 100 %.
    pub quota_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Insurance {
    /// Taux annuel par assuré, en % (ex. 0,34). Ignoré si `monthly_cents` est donné.
    #[serde(default)]
    pub rate_pct: f64,
    #[serde(default)]
    pub base: InsuranceBase,
    /// Cotisation mensuelle totale (tous assurés), si connue. Vaut pour une
    /// assurance sur le capital initial.
    #[serde(default)]
    pub monthly_cents: Option<Cents>,
    /// Vide = un seul assuré à 100 %.
    #[serde(default)]
    pub borrowers: Vec<Borrower>,
}

impl Insurance {
    /// Somme des quotités (1,0 = 100 %).
    pub fn total_quota(&self) -> f64 {
        if self.borrowers.is_empty() {
            1.0
        } else {
            self.borrowers.iter().map(|b| b.quota_pct).sum::<f64>() / 100.0
        }
    }

    fn monthly(&self, initial: Cents, remaining: Cents) -> Cents {
        if remaining <= 0 {
            return 0;
        }
        if let (Some(m), InsuranceBase::Initial) = (self.monthly_cents, self.base) {
            return m;
        }
        let base = match self.base {
            InsuranceBase::Initial => initial,
            InsuranceBase::Restant => remaining,
        };
        (base as f64 * self.rate_pct / 1200.0 * self.total_quota()).round() as Cents
    }
}

/// Palier : mensualité (hors assurance) fixée pendant quelques mois.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoanStep {
    pub months: u32,
    pub payment_cents: Cents,
}

/// Remboursement anticipé, partiel ou total.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prepayment {
    pub date: NaiveDate,
    pub amount_cents: Cents,
    /// true : on garde la mensualité et le prêt finit plus tôt (le plus
    /// économique) ; false : on garde la durée et la mensualité baisse.
    #[serde(default = "yes")]
    pub keep_payment: bool,
    /// Indemnités de remboursement anticipé payées.
    #[serde(default)]
    pub penalty_cents: Cents,
}

fn yes() -> bool {
    true
}

/// Une ligne du tableau d'amortissement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub date: NaiveDate,
    /// Mensualité hors assurance = capital + intérêts payés.
    pub payment_cents: Cents,
    /// Capital remboursé (négatif en différé total : les intérêts s'ajoutent).
    pub principal_cents: Cents,
    pub interest_cents: Cents,
    #[serde(default)]
    pub insurance_cents: Cents,
    /// Remboursement anticipé fait ce mois-ci.
    #[serde(default)]
    pub prepaid_cents: Cents,
    #[serde(default)]
    pub penalty_cents: Cents,
    /// Capital restant dû après l'échéance.
    pub remaining_cents: Cents,
}

/// Crédit d'un bien. Les champs ajoutés en v0.19 ont tous une valeur par défaut :
/// un ancien crédit (montant, taux, durée, début) se lit tel quel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loan {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub kind: LoanKind,
    pub amount_cents: Cents,
    /// Taux nominal annuel en %, ex. 3.45.
    pub rate_pct: f64,
    /// Durée totale, différé compris.
    pub months: u32,
    /// Date de déblocage ; la première échéance tombe un mois plus tard.
    pub start_date: NaiveDate,
    #[serde(default)]
    pub deferral: Deferral,
    #[serde(default)]
    pub deferral_months: u32,
    /// Paliers après l'éventuel différé ; la suite est calculée pour finir à l'heure.
    #[serde(default)]
    pub steps: Vec<LoanStep>,
    #[serde(default)]
    pub insurance: Option<Insurance>,
    /// Frais de dossier et de courtage.
    #[serde(default)]
    pub fees_cents: Cents,
    /// Caution (Crédit Logement…) ou hypothèque.
    #[serde(default)]
    pub guarantee_cents: Cents,
    #[serde(default)]
    pub prepayments: Vec<Prepayment>,
    /// Tableau d'amortissement importé de la banque : il fait foi jusqu'au
    /// premier remboursement anticipé saisi après lui.
    #[serde(default)]
    pub bank_schedule: Vec<ScheduleRow>,
}

/// Mensualité constante d'un prêt amortissable.
pub fn annuity(balance: Cents, monthly_rate: f64, months: u32) -> Cents {
    if months == 0 {
        return balance.max(0);
    }
    let p = balance as f64;
    let n = months as f64;
    let m = if monthly_rate == 0.0 {
        p / n
    } else {
        p * monthly_rate / (1.0 - (1.0 + monthly_rate).powf(-n))
    };
    m.round() as Cents
}

fn add_months(d: NaiveDate, k: u32) -> NaiveDate {
    d.checked_add_months(Months::new(k)).unwrap_or(d)
}

/// Montants d'un mois, tous prêts confondus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct LoanMonth {
    pub principal_cents: Cents,
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
}

impl LoanMonth {
    /// Ce qui sort du compte : capital + intérêts + assurance.
    pub fn total_cents(&self) -> Cents {
        self.principal_cents + self.interest_cents + self.insurance_cents
    }

    /// Intérêts et assurance : l'argent qui ne revient pas.
    pub fn cost_cents(&self) -> Cents {
        self.interest_cents + self.insurance_cents
    }

    pub fn scaled(self, w: f64) -> Self {
        let s = |c: Cents| (c as f64 * w).round() as Cents;
        Self {
            principal_cents: s(self.principal_cents),
            interest_cents: s(self.interest_cents),
            insurance_cents: s(self.insurance_cents),
        }
    }

    pub fn add(&mut self, o: Self) {
        self.principal_cents += o.principal_cents;
        self.interest_cents += o.interest_cents;
        self.insurance_cents += o.insurance_cents;
    }
}

impl Loan {
    /// Crédit amortissable simple (sans assurance ni options).
    pub fn simple(amount_cents: Cents, rate_pct: f64, months: u32, start_date: NaiveDate) -> Self {
        Self {
            label: String::new(),
            kind: LoanKind::Amortissable,
            amount_cents,
            rate_pct,
            months,
            start_date,
            deferral: Deferral::Aucun,
            deferral_months: 0,
            steps: vec![],
            insurance: None,
            fees_cents: 0,
            guarantee_cents: 0,
            prepayments: vec![],
            bank_schedule: vec![],
        }
    }

    fn monthly_rate(&self) -> f64 {
        self.rate_pct / 100.0 / 12.0
    }

    fn deferral_len(&self) -> u32 {
        if self.deferral == Deferral::Aucun {
            0
        } else {
            self.deferral_months.min(self.months.saturating_sub(1))
        }
    }

    fn insurance_at(&self, remaining: Cents) -> Cents {
        self.insurance
            .as_ref()
            .map_or(0, |i| i.monthly(self.amount_cents, remaining))
    }

    /// Le tableau de la banque contient-il l'assurance ?
    fn bank_has_insurance(&self) -> bool {
        self.bank_schedule.iter().any(|r| r.insurance_cents != 0)
    }

    /// Tableau d'amortissement complet, échéance par échéance.
    pub fn schedule(&self) -> Vec<ScheduleRow> {
        let bank = &self.bank_schedule;
        let n = if bank.is_empty() {
            self.months
        } else {
            bank.len() as u32
        };
        let r = self.monthly_rate();
        let deferral = self.deferral_len();
        let mut prepays: Vec<&Prepayment> = self
            .prepayments
            .iter()
            .filter(|p| p.amount_cents > 0)
            .collect();
        prepays.sort_by_key(|p| p.date);
        let mut next_prepay = 0;
        let bank_insurance = self.bank_has_insurance();

        let mut balance = self.amount_cents;
        let mut payment: Option<Cents> = None;
        let mut phase = usize::MAX;
        let mut diverged = false;
        let mut rows = Vec::with_capacity(n as usize);
        for k in 1..=n {
            if balance <= 0 {
                break;
            }
            let before = balance;
            let mut row = if let (false, Some(b)) = (diverged, bank.get(k as usize - 1)) {
                let mut row = b.clone();
                if !bank_insurance {
                    row.insurance_cents = self.insurance_at(before);
                }
                payment = Some(b.payment_cents);
                balance = b.remaining_cents;
                row
            } else {
                let date = add_months(self.start_date, k);
                let interest = (balance as f64 * r).round() as Cents;
                let left = n - k + 1;
                // Phase en cours : 0 = différé, 1..=paliers, puis amortissement libre.
                let (this_phase, step_payment) = if k <= deferral {
                    (0, None)
                } else {
                    let mut at = deferral;
                    let mut found = (self.steps.len() + 1, None);
                    for (i, s) in self.steps.iter().enumerate() {
                        if k <= at + s.months {
                            found = (i + 1, Some(s.payment_cents));
                            break;
                        }
                        at += s.months;
                    }
                    found
                };
                if this_phase != phase {
                    // Après un remboursement anticipé sur le tableau de la banque, la
                    // mensualité de la banque continue (si on l'a gardée).
                    let inherited =
                        phase == usize::MAX && payment.is_some() && step_payment.is_none();
                    phase = this_phase;
                    if !inherited {
                        payment = None;
                    }
                }
                let (principal, paid_interest) = if k <= deferral {
                    match self.deferral {
                        Deferral::Total => (-interest, 0),
                        _ => (0, interest),
                    }
                } else if self.kind == LoanKind::InFine {
                    (if k == n { balance } else { 0 }, interest)
                } else {
                    let p = step_payment.unwrap_or_else(|| {
                        *payment.get_or_insert_with(|| annuity(balance, r, left))
                    });
                    let principal = if k == n {
                        balance
                    } else {
                        (p - interest).clamp(0, balance)
                    };
                    (principal, interest)
                };
                balance -= principal;
                ScheduleRow {
                    date,
                    payment_cents: principal + paid_interest,
                    principal_cents: principal,
                    interest_cents: interest,
                    insurance_cents: self.insurance_at(before),
                    prepaid_cents: 0,
                    penalty_cents: 0,
                    remaining_cents: balance,
                }
            };
            // Différé total : les intérêts ne sont pas payés mais ajoutés au capital.
            if row.principal_cents < 0 {
                row.payment_cents = 0;
            }
            while let Some(p) = prepays.get(next_prepay).filter(|p| p.date <= row.date) {
                let amount = p.amount_cents.min(balance);
                balance -= amount;
                row.prepaid_cents += amount;
                row.penalty_cents += p.penalty_cents;
                row.remaining_cents = balance;
                if !p.keep_payment {
                    payment = None;
                }
                diverged = true;
                next_prepay += 1;
            }
            rows.push(row);
        }
        rows
    }

    /// Ligne en cours à une date : la dernière échéance passée.
    pub(crate) fn row_at(rows: &[ScheduleRow], date: NaiveDate) -> Option<&ScheduleRow> {
        let idx = rows.partition_point(|r| r.date <= date);
        idx.checked_sub(1).map(|i| &rows[i])
    }

    /// Capital restant dû à une date (0 avant le déblocage et après la dernière échéance).
    pub fn remaining_cents(&self, date: NaiveDate) -> Cents {
        if date < self.start_date {
            return 0;
        }
        self.curve().remaining_cents(date)
    }

    /// Tableau calculé une fois, pour lire le capital restant dû à de nombreuses
    /// dates (historique du patrimoine : un point par mois de crédit) sans
    /// recalculer tout le tableau à chaque date.
    pub fn curve(&self) -> RemainingCurve {
        RemainingCurve {
            start: self.start_date,
            amount_cents: self.amount_cents,
            rows: self.schedule(),
        }
    }

    /// Échéance du mois de `date` (la prochaine si le prêt n'a pas commencé à
    /// rembourser, rien s'il est terminé).
    pub fn month_at(&self, date: NaiveDate) -> LoanMonth {
        let rows = self.schedule();
        let idx = rows.partition_point(|r| r.date <= date);
        let row = match idx {
            0 => rows.first(),
            i if i == rows.len() => rows.last().filter(|r| add_months(r.date, 1) > date),
            i => Some(&rows[i - 1]),
        };
        row.map_or_else(LoanMonth::default, |r| LoanMonth {
            principal_cents: r.principal_cents.max(0),
            interest_cents: r.payment_cents - r.principal_cents.max(0),
            insurance_cents: r.insurance_cents,
        })
    }

    /// Mensualité actuelle hors assurance (compatibilité : première échéance
    /// d'amortissement si le prêt n'a pas commencé).
    pub fn payment_cents(&self) -> Cents {
        let rows = self.schedule();
        rows.get(self.deferral_len() as usize)
            .or(rows.last())
            .map_or(0, |r| r.payment_cents)
    }

    /// Date de la dernière échéance.
    pub fn end_date(&self) -> NaiveDate {
        self.schedule().last().map_or(self.start_date, |r| r.date)
    }

    /// Coût total des intérêts sur toute la durée.
    pub fn total_interest_cents(&self) -> Cents {
        self.schedule().iter().map(|r| r.interest_cents).sum()
    }

    /// Taux annuel effectif global (TAEG) : intérêts, assurance et frais compris.
    pub fn taeg(&self) -> Option<f64> {
        let rows = self.schedule();
        let received = (self.amount_cents - self.fees_cents - self.guarantee_cents) as f64;
        if rows.is_empty() || received <= 0.0 {
            return None;
        }
        let month_index = |d: NaiveDate| {
            ((d.year() - self.start_date.year()) * 12 + d.month() as i32
                - self.start_date.month() as i32)
                .max(0) as f64
        };
        let flows: Vec<(f64, f64)> = rows
            .iter()
            .map(|r| {
                (
                    month_index(r.date),
                    (r.payment_cents + r.insurance_cents + r.prepaid_cents + r.penalty_cents)
                        as f64,
                )
            })
            .collect();
        let npv = |m: f64| {
            received
                - flows
                    .iter()
                    .map(|(t, f)| f / (1.0 + m).powf(*t))
                    .sum::<f64>()
        };
        // Coûts nuls : TAEG nul.
        if npv(0.0) >= 0.0 {
            return Some(0.0);
        }
        let (mut lo, mut hi) = (0.0, 0.05);
        if npv(hi) < 0.0 {
            return None;
        }
        for _ in 0..80 {
            let mid = (lo + hi) / 2.0;
            if npv(mid) < 0.0 { lo = mid } else { hi = mid }
        }
        Some(((1.0 + lo).powi(12) - 1.0) * 100.0)
    }
}

/// Contrôles bloquants d'un prêt (les avertissements sont dans l'interface).
pub fn validate(l: &Loan) -> crate::error::Result<()> {
    let invalid = |m: &str| {
        Err(crate::error::Error::Invalid(format!(
            "crédit{} : {m}",
            if l.label.is_empty() {
                String::new()
            } else {
                format!(" « {} »", l.label)
            }
        )))
    };
    if l.amount_cents <= 0 || l.months == 0 || l.months > 600 {
        return invalid("montant et durée doivent être renseignés (durée ≤ 50 ans)");
    }
    if !(0.0..30.0).contains(&l.rate_pct) {
        return invalid("taux invalide");
    }
    if l.deferral != Deferral::Aucun && l.deferral_months >= l.months {
        return invalid("le différé doit être plus court que la durée du prêt");
    }
    if l.steps.iter().any(|s| s.months == 0 || s.payment_cents < 0) {
        return invalid("palier invalide");
    }
    if [l.fees_cents, l.guarantee_cents].iter().any(|c| *c < 0)
        || l.prepayments
            .iter()
            .any(|p| p.amount_cents < 0 || p.penalty_cents < 0)
    {
        return invalid("montants négatifs");
    }
    if let Some(i) = &l.insurance {
        if !(0.0..5.0).contains(&i.rate_pct) || i.monthly_cents.is_some_and(|m| m < 0) {
            return invalid("assurance invalide");
        }
        if i.borrowers
            .iter()
            .any(|b| !(0.0..=100.0).contains(&b.quota_pct))
        {
            return invalid("une quotité d'assurance est comprise entre 0 et 100 % par personne");
        }
    }
    Ok(())
}

/// Totaux d'une année du tableau.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct YearRow {
    pub year: i32,
    pub principal_cents: Cents,
    pub interest_cents: Cents,
    pub insurance_cents: Cents,
    pub prepaid_cents: Cents,
    pub remaining_cents: Cents,
}

/// Couverture décès d'un emprunteur aujourd'hui.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coverage {
    pub person_id: Option<i64>,
    pub quota_pct: f64,
    /// Capital que l'assurance rembourserait en cas de décès aujourd'hui.
    pub covered_cents: Cents,
}

/// Tout ce que la fiche d'un prêt affiche (montants du prêt entier).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoanSummary {
    pub index: usize,
    pub label: String,
    pub kind: LoanKind,
    pub amount_cents: Cents,
    pub rate_pct: f64,
    pub remaining_cents: Cents,
    /// Échéance du mois en cours.
    pub month: LoanMonth,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// Déjà payé depuis le début.
    pub paid_principal_cents: Cents,
    pub paid_interest_cents: Cents,
    pub paid_insurance_cents: Cents,
    pub total_interest_cents: Cents,
    pub total_insurance_cents: Cents,
    /// Frais de dossier, garantie et indemnités de remboursement anticipé.
    pub fees_cents: Cents,
    /// Intérêts + assurance + frais : ce que le crédit coûte au total.
    pub total_cost_cents: Cents,
    pub taeg: Option<f64>,
    pub from_bank: bool,
    pub payments_left: u32,
    pub coverage: Vec<Coverage>,
    /// Assurance calculée sur le capital emprunté : taux annuel équivalent par
    /// assuré, pour signaler qu'en changer (loi Lemoine) pourrait coûter moins.
    pub insurance_initial_rate_pct: Option<f64>,
    pub by_year: Vec<YearRow>,
    pub rows: Vec<ScheduleRow>,
}

/// « Et si je remboursais X € maintenant ? »
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PrepaySimulation {
    pub interest_saved_cents: Cents,
    pub insurance_saved_cents: Cents,
    /// Indemnités maximales (6 mois d'intérêts, au plus 3 % du restant dû).
    pub penalty_cents: Cents,
    pub end_date: NaiveDate,
    pub new_end_date: NaiveDate,
    pub payment_cents: Cents,
    pub new_payment_cents: Cents,
}

/// Simule un remboursement anticipé à une date, avec le même moteur que le reste.
pub fn simulate_prepayment(
    loan: &Loan,
    date: NaiveDate,
    amount_cents: Cents,
    keep_payment: bool,
) -> PrepaySimulation {
    let before = loan.schedule();
    let remaining = loan.remaining_cents(date);
    let amount = amount_cents.clamp(0, remaining);
    let penalty = if matches!(loan.kind, LoanKind::Ptz | LoanKind::Employeur) {
        0
    } else {
        ((amount as f64 * loan.rate_pct / 100.0 / 2.0).min(remaining as f64 * 0.03)).round()
            as Cents
    };
    let mut l = loan.clone();
    l.prepayments.push(Prepayment {
        date,
        amount_cents: amount,
        keep_payment,
        penalty_cents: 0,
    });
    let after = l.schedule();
    let sum = |rows: &[ScheduleRow], f: fn(&ScheduleRow) -> Cents| {
        rows.iter().filter(|r| r.date > date).map(f).sum::<Cents>()
    };
    let next = |rows: &[ScheduleRow]| {
        rows.iter()
            .find(|r| r.date > date && r.remaining_cents >= 0)
            .map_or(0, |r| r.payment_cents + r.insurance_cents)
    };
    let later = |rows: &[ScheduleRow]| {
        rows.iter()
            .filter(|r| r.date > date)
            .nth(1)
            .map_or(0, |r| r.payment_cents + r.insurance_cents)
    };
    PrepaySimulation {
        interest_saved_cents: sum(&before, |r| r.interest_cents)
            - sum(&after, |r| r.interest_cents),
        insurance_saved_cents: sum(&before, |r| r.insurance_cents)
            - sum(&after, |r| r.insurance_cents),
        penalty_cents: penalty,
        end_date: before.last().map_or(loan.start_date, |r| r.date),
        new_end_date: after
            .iter()
            .rev()
            .find(|r| r.payment_cents > 0 || r.prepaid_cents > 0)
            .map_or(loan.start_date, |r| r.date),
        payment_cents: next(&before),
        new_payment_cents: if keep_payment {
            next(&before)
        } else {
            later(&after)
        },
    }
}

pub fn summary(index: usize, loan: &Loan, today: NaiveDate) -> LoanSummary {
    let rows = loan.schedule();
    let past: Vec<&ScheduleRow> = rows.iter().filter(|r| r.date <= today).collect();
    let sum =
        |f: fn(&ScheduleRow) -> Cents, rs: &[&ScheduleRow]| rs.iter().map(|r| f(r)).sum::<Cents>();
    let all: Vec<&ScheduleRow> = rows.iter().collect();
    let remaining = loan.remaining_cents(today);
    let fees = loan.fees_cents + loan.guarantee_cents + sum(|r| r.penalty_cents, &all);
    let total_interest = sum(|r| r.interest_cents, &all);
    let total_insurance = sum(|r| r.insurance_cents, &all);
    let mut by_year: Vec<YearRow> = vec![];
    for r in &rows {
        let y = r.date.year();
        if by_year.last().is_none_or(|l| l.year != y) {
            by_year.push(YearRow {
                year: y,
                principal_cents: 0,
                interest_cents: 0,
                insurance_cents: 0,
                prepaid_cents: 0,
                remaining_cents: 0,
            });
        }
        let l = by_year.last_mut().expect("année");
        l.principal_cents += r.principal_cents;
        l.interest_cents += r.interest_cents;
        l.insurance_cents += r.insurance_cents;
        l.prepaid_cents += r.prepaid_cents;
        l.remaining_cents = r.remaining_cents;
    }
    let coverage = loan
        .insurance
        .as_ref()
        .map(|i| {
            let borrowers = if i.borrowers.is_empty() {
                vec![Borrower {
                    person_id: None,
                    quota_pct: 100.0,
                }]
            } else {
                i.borrowers.clone()
            };
            borrowers
                .into_iter()
                .map(|b| Coverage {
                    person_id: b.person_id,
                    quota_pct: b.quota_pct,
                    covered_cents: (remaining as f64 * (b.quota_pct / 100.0).min(1.0)).round()
                        as Cents,
                })
                .collect()
        })
        .unwrap_or_default();
    let insurance_initial_rate_pct = loan
        .insurance
        .as_ref()
        .filter(|i| i.base == InsuranceBase::Initial && loan.amount_cents > 0)
        .map(|i| match i.monthly_cents {
            Some(m) => {
                m as f64 * 12.0 / loan.amount_cents as f64 * 100.0 / i.total_quota().max(0.01)
            }
            None => i.rate_pct,
        });
    LoanSummary {
        index,
        label: loan.label.clone(),
        kind: loan.kind,
        amount_cents: loan.amount_cents,
        rate_pct: loan.rate_pct,
        remaining_cents: remaining,
        month: loan.month_at(today),
        start_date: loan.start_date,
        end_date: rows.last().map_or(loan.start_date, |r| r.date),
        // différé total : les intérêts s'ajoutent au capital, rien n'est encore remboursé
        paid_principal_cents: (loan.amount_cents - remaining).max(0),
        paid_interest_cents: sum(|r| r.payment_cents - r.principal_cents.max(0), &past),
        paid_insurance_cents: sum(|r| r.insurance_cents, &past),
        total_interest_cents: total_interest,
        total_insurance_cents: total_insurance,
        fees_cents: fees,
        total_cost_cents: total_interest + total_insurance + fees,
        taeg: loan.taeg(),
        from_bank: !loan.bank_schedule.is_empty(),
        payments_left: (rows.len() - past.len()) as u32,
        coverage,
        insurance_initial_rate_pct,
        by_year,
        rows,
    }
}

/// Capital restant dû d'un prêt, tableau d'amortissement déjà calculé (voir `Loan::curve`).
#[derive(Debug, Clone)]
pub struct RemainingCurve {
    start: NaiveDate,
    amount_cents: Cents,
    rows: Vec<ScheduleRow>,
}

impl RemainingCurve {
    /// Même résultat que `Loan::remaining_cents`.
    pub fn remaining_cents(&self, date: NaiveDate) -> Cents {
        if date < self.start {
            return 0;
        }
        Loan::row_at(&self.rows, date)
            .map_or(self.amount_cents, |r| r.remaining_cents)
            .max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn classic_schedule_starts_with_interest() {
        let l = Loan::simple(200_000_00, 3.0, 240, d("2020-01-15"));
        let rows = l.schedule();
        assert_eq!(rows.len(), 240);
        // mensualité classique : 1 109,20 €
        assert_eq!(rows[0].payment_cents, 1_109_20);
        // 1re échéance : 500 € d'intérêts, 609,20 € de capital
        assert_eq!(rows[0].interest_cents, 500_00);
        assert_eq!(rows[0].principal_cents, 609_20);
        // la dernière solde le prêt
        assert_eq!(rows[239].remaining_cents, 0);
        let paid: Cents = rows.iter().map(|r| r.principal_cents).sum();
        assert_eq!(paid, 200_000_00);
        assert_eq!(l.remaining_cents(d("2020-01-01")), 0);
        assert_eq!(l.remaining_cents(d("2020-01-15")), 200_000_00);
        assert_eq!(l.remaining_cents(d("2020-02-14")), 200_000_00);
        assert_eq!(l.remaining_cents(d("2020-02-15")), 200_000_00 - 609_20);
        let r = l.remaining_cents(d("2030-01-15"));
        assert!((r - 114_880_00).abs() < 100_00, "{r}");
        assert_eq!(l.remaining_cents(d("2040-01-15")), 0);
        assert_eq!(l.payment_cents(), 1_109_20);
    }

    #[test]
    fn insurance_on_initial_or_remaining_capital() {
        let mut l = Loan::simple(200_000_00, 3.0, 240, d("2020-01-15"));
        l.insurance = Some(Insurance {
            rate_pct: 0.30,
            base: InsuranceBase::Initial,
            monthly_cents: None,
            borrowers: vec![
                Borrower {
                    person_id: Some(1),
                    quota_pct: 100.0,
                },
                Borrower {
                    person_id: Some(2),
                    quota_pct: 100.0,
                },
            ],
        });
        let rows = l.schedule();
        // 0,30 % × 200 000 / 12 × 2 assurés = 100 € par mois, constant
        assert!(rows.iter().all(|r| r.insurance_cents == 100_00));
        let m = l.month_at(d("2020-03-01"));
        assert_eq!(m.total_cents(), 1_209_20);
        l.insurance.as_mut().unwrap().base = InsuranceBase::Restant;
        let rows = l.schedule();
        assert_eq!(rows[0].insurance_cents, 100_00);
        assert!(rows[200].insurance_cents < 30_00);
        let s = summary(0, &l, d("2020-03-20"));
        assert_eq!(s.coverage[0].covered_cents, s.remaining_cents);
        assert!(s.taeg.unwrap() > 3.0);
    }

    #[test]
    fn deferral_partial_and_total() {
        let mut l = Loan::simple(100_000_00, 0.0, 120, d("2024-01-01"));
        l.kind = LoanKind::Ptz;
        l.deferral = Deferral::Total;
        l.deferral_months = 60;
        let rows = l.schedule();
        assert!(
            rows[..60]
                .iter()
                .all(|r| r.payment_cents == 0 && r.remaining_cents == 100_000_00)
        );
        assert_eq!(rows[60].payment_cents, 1_666_67);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);

        let mut l = Loan::simple(100_000_00, 2.4, 120, d("2024-01-01"));
        l.deferral = Deferral::Total;
        l.deferral_months = 12;
        let rows = l.schedule();
        // les intérêts s'ajoutent au capital
        assert_eq!(rows[0].remaining_cents, 100_200_00);
        assert_eq!(rows[0].payment_cents, 0);
        assert!(rows[11].remaining_cents > 102_000_00);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
        assert_eq!(l.month_at(d("2024-03-01")).principal_cents, 0);

        l.deferral = Deferral::Partiel;
        let rows = l.schedule();
        assert_eq!(rows[0].payment_cents, 200_00);
        assert_eq!(rows[11].remaining_cents, 100_000_00);
        assert_eq!(rows.len(), 120);
    }

    #[test]
    fn steps_then_annuity() {
        let mut l = Loan::simple(100_000_00, 3.0, 120, d("2024-01-01"));
        l.steps = vec![LoanStep {
            months: 24,
            payment_cents: 500_00,
        }];
        let rows = l.schedule();
        assert_eq!(rows[0].payment_cents, 500_00);
        assert_eq!(rows[23].payment_cents, 500_00);
        assert!(rows[24].payment_cents > 1_000_00);
        assert_eq!(rows.len(), 120);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
    }

    #[test]
    fn in_fine() {
        let mut l = Loan::simple(50_000_00, 4.0, 24, d("2024-01-01"));
        l.kind = LoanKind::InFine;
        let rows = l.schedule();
        assert_eq!(rows[0].payment_cents, 166_67);
        assert_eq!(rows[22].remaining_cents, 50_000_00);
        assert_eq!(rows[23].principal_cents, 50_000_00);
    }

    #[test]
    fn prepayment_shortens_or_lowers() {
        let base = Loan::simple(200_000_00, 3.0, 240, d("2020-01-15"));
        let mut l = base.clone();
        l.prepayments = vec![Prepayment {
            date: d("2025-01-20"),
            amount_cents: 30_000_00,
            keep_payment: true,
            penalty_cents: 900_00,
        }];
        let rows = l.schedule();
        assert!(rows.len() < 240);
        assert_eq!(rows[100].payment_cents, 1_109_20);
        // appliqué à l'échéance qui suit (15/02/2025)
        assert_eq!(
            l.remaining_cents(d("2025-02-01")),
            base.remaining_cents(d("2025-02-01"))
        );
        let before = base.remaining_cents(d("2025-02-20"));
        assert_eq!(l.remaining_cents(d("2025-02-20")), before - 30_000_00);
        assert!(l.total_interest_cents() < base.total_interest_cents());

        l.prepayments[0].keep_payment = false;
        let rows = l.schedule();
        assert_eq!(rows.len(), 240);
        assert!(rows[100].payment_cents < 1_000_00);
        let s = summary(0, &l, d("2026-01-01"));
        assert_eq!(s.fees_cents, 900_00);
    }

    #[test]
    fn bank_schedule_is_authoritative_until_prepayment() {
        let computed = Loan::simple(10_000_00, 1.2, 12, d("2024-01-01")).schedule();
        let mut bank = computed.clone();
        // la banque arrondit un peu différemment et facture 5 € d'assurance
        for r in &mut bank {
            r.insurance_cents = 5_00;
        }
        bank[0].interest_cents += 1;
        bank[0].payment_cents += 1;
        let mut l = Loan::simple(10_000_00, 1.2, 12, d("2024-01-01"));
        l.bank_schedule = bank.clone();
        assert_eq!(l.schedule(), bank);
        assert_eq!(l.month_at(d("2024-02-10")).insurance_cents, 5_00);
        l.prepayments = vec![Prepayment {
            date: d("2024-06-01"),
            amount_cents: 2_000_00,
            keep_payment: true,
            penalty_cents: 0,
        }];
        let rows = l.schedule();
        assert_eq!(rows[4].remaining_cents, bank[4].remaining_cents - 2_000_00);
        assert!(rows.len() < 12);
        assert_eq!(rows.last().unwrap().remaining_cents, 0);
    }

    #[test]
    fn old_loans_deserialize() {
        let l: Loan = serde_json::from_str(
            r#"{"amount_cents":100,"rate_pct":1.0,"months":12,"start_date":"2024-01-01"}"#,
        )
        .unwrap();
        assert_eq!(l, Loan::simple(100, 1.0, 12, d("2024-01-01")));
    }

    #[test]
    fn simulation_remboursement_anticipe() {
        let mut l = Loan::simple(200_000_00, 3.5, 300, d("2024-01-05"));
        l.insurance = Some(Insurance {
            rate_pct: 0.3,
            base: InsuranceBase::Initial,
            monthly_cents: None,
            borrowers: vec![],
        });
        let sim = simulate_prepayment(&l, d("2026-06-10"), 30_000_00, true);
        // même mensualité : le prêt finit plus tôt, intérêts et assurance économisés
        assert!(sim.new_end_date < sim.end_date);
        assert!(
            sim.interest_saved_cents > 10_000_00,
            "{}",
            sim.interest_saved_cents
        );
        assert!(sim.insurance_saved_cents > 0);
        // indemnités : 6 mois d'intérêts sur 30 000 € à 3,5 % = 525 €
        assert_eq!(sim.penalty_cents, 525_00);
        // même durée : la mensualité baisse, la fin ne bouge pas
        let sim = simulate_prepayment(&l, d("2026-06-10"), 30_000_00, false);
        assert_eq!(sim.new_end_date, sim.end_date);
        assert!(sim.new_payment_cents < sim.payment_cents);
        // assurance sur le capital initial : taux signalé
        assert_eq!(
            summary(0, &l, d("2026-06-10")).insurance_initial_rate_pct,
            Some(0.3)
        );
        // PTZ : pas d'indemnités
        l.kind = LoanKind::Ptz;
        assert_eq!(
            simulate_prepayment(&l, d("2026-06-10"), 30_000_00, true).penalty_cents,
            0
        );
    }
}
