//! Revenus passifs : ce que le patrimoine rapporte sans travailler.
//!
//! Trois sources, chacune lue à un seul endroit :
//! - **intérêts des livrets**, calculés à la quinzaine comme le font les banques
//!   (taux réglementés historiques, versement au 31 décembre) à partir des
//!   opérations du livret, sinon de ses valeurs successives ;
//! - **loyers** encaissés (opérations classées « Loyers »), sinon ceux du budget ;
//! - **dividendes** et coupons (table des opérations de bourse), sinon les
//!   opérations classées « Dividendes », sinon le budget.
//!
//! Le module ne lit rien lui-même : la couche Tauri lui passe les données du
//! périmètre choisi (personnes) et les dépenses de référence (`finance::ExpenseBasis`).

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use crate::finance::categorize::{OpCategory, Operation, normalize};
use crate::finance::profile::{ExpenseKind, FinanceProfile, IncomeKind};
use crate::model::{Account, AccountKind, Cents, Valuation};
use crate::realestate::{Property, Usage};
use crate::securities::{SecTx, TxKind};

pub mod rates;
#[cfg(test)]
mod tests;

pub use rates::{RateSource, livret_rate};

/// Années affichées dans l'historique (année en cours comprise).
pub const YEARS_SHOWN: i32 = 6;
/// Mois affichés dans la vue mensuelle.
pub const MONTHS_SHOWN: u32 = 24;
/// Années de projection.
pub const PROJECTION_YEARS: i32 = 10;

/// Prélèvement forfaitaire sur les intérêts imposables : livrets bancaires (31,4 %
/// depuis la hausse de la CSG de 2026) ; PEL et CEL restent à 30 % (12,8 + 17,2).
pub const PFU_LIVRET: f64 = 0.314;
pub const PFU_PEL: f64 = 0.30;
/// Loyers : charges non récupérables, taxe foncière et assurance, forfait en
/// part du loyer brut quand elles ne sont pas connues.
pub const RENT_CHARGES_SHARE: f64 = 0.20;
/// Micro-foncier : 70 % du loyer imposé au barème et aux prélèvements sociaux
/// (17,2 % : les revenus fonciers sont exclus de la hausse de CSG de 2026).
pub const RENT_TAXABLE_SHARE: f64 = 0.70;
pub const RENT_SOCIAL_RATE: f64 = 0.172;

pub struct Inputs<'a> {
    pub accounts: &'a [Account],
    pub valuations: &'a [Valuation],
    /// Opérations bancaires de tous les comptes (au moins depuis le début de l'historique affiché).
    pub operations: &'a [Operation],
    /// Catégorie de chaque opération (même ordre), celle de la page Opérations.
    pub categories: &'a [OpCategory],
    pub properties: &'a [Property],
    pub sec_txs: &'a [SecTx],
    pub profile: &'a FinanceProfile,
    /// Poids de chaque compte dans le périmètre (0..1).
    pub weights: &'a std::collections::HashMap<i64, f64>,
    /// Personnes retenues (pour les revenus du budget).
    pub persons: &'a [i64],
    pub today: NaiveDate,
    /// Dépenses mensuelles de référence (`Indicators.expenses`).
    pub expenses_monthly_cents: Cents,
    /// Revenu que le patrimoine pourrait verser selon la règle des 4 % (`Indicators.fire`).
    pub fire_possible_monthly_cents: Cents,
    pub fire_target_cents: Cents,
    pub fire_progress: Option<f64>,
    /// Tranche marginale d'imposition du foyer (impôt des loyers).
    pub tmi: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Split {
    pub interest_cents: Cents,
    pub rents_cents: Cents,
    pub dividends_cents: Cents,
    pub total_cents: Cents,
}

impl Split {
    fn new(i: f64, r: f64, d: f64) -> Self {
        let (i, r, d) = (c(i), c(r), c(d));
        Self {
            interest_cents: i,
            rents_cents: r,
            dividends_cents: d,
            total_cents: i + r + d,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Month {
    /// « 2026-03 ».
    pub month: String,
    #[serde(flatten)]
    pub split: Split,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Year {
    pub year: i32,
    #[serde(flatten)]
    pub split: Split,
    /// Année en cours : la fin de l'année est estimée.
    pub estimated: bool,
    /// Ce qui est déjà acquis ou encaissé (année en cours), le reste est estimé.
    pub done_cents: Cents,
    /// Intérêts lus sur les relevés (versement du 31 décembre) pour au moins un livret.
    pub interest_from_bank: bool,
    /// Historique incomplet : un livret n'est connu que depuis une date de l'année.
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Livret {
    pub account_id: i64,
    pub name: String,
    pub institution: String,
    pub kind: AccountKind,
    /// Solde du jour (part du périmètre).
    pub balance_cents: Cents,
    /// Taux en vigueur aujourd'hui.
    pub rate: f64,
    pub rate_source: RateSource,
    /// Intérêts acquis depuis le 1er janvier (versés le 31 décembre).
    pub earned_ytd_cents: Cents,
    /// Intérêts attendus au 31 décembre (acquis + reste de l'année au solde actuel).
    pub this_year_cents: Cents,
    /// Intérêts des 12 prochains mois au solde et au taux actuels.
    pub next_12m_cents: Cents,
    /// Intérêts versés l'an dernier d'après le relevé, s'ils y figurent.
    pub last_year_paid_cents: Option<Cents>,
    /// Estimation de l'an dernier, pour comparer au relevé.
    pub last_year_estimated_cents: Option<Cents>,
    /// Intérêts soumis à l'impôt (prélèvement forfaitaire), sinon exonérés.
    pub tax_rate: f64,
    /// Date depuis laquelle le solde est connu.
    pub known_since: Option<NaiveDate>,
    /// Rapporte moins que l'inflation retenue.
    pub below_inflation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Encaissements réels (opérations, avis de dividende).
    Operations,
    /// Revenus déclarés dans le budget.
    Budget,
    Aucune,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Line {
    pub label: String,
    pub last_12m_cents: Cents,
    pub count: u32,
    pub last_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Rents {
    pub source: Source,
    pub last_12m_cents: Cents,
    /// Loyer mensuel retenu (moyenne 12 mois, ou budget).
    pub monthly_cents: Cents,
    /// Biens en location du périmètre.
    pub rental_properties: u32,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Dividends {
    pub source: Source,
    /// Net encaissé sur 12 mois.
    pub last_12m_cents: Cents,
    /// Brut (avant retenues et prélèvements) quand l'avis le donne.
    pub last_12m_gross_cents: Cents,
    pub last_12m_tax_cents: Cents,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Tip {
    pub title: String,
    pub detail: String,
    /// Page à ouvrir : (vue, onglet).
    pub view: Option<String>,
    pub tab: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Report {
    pub as_of: NaiveDate,
    /// Moyenne mensuelle des 12 derniers mois (intérêts acquis, loyers et dividendes encaissés).
    pub monthly_cents: Cents,
    pub last_12m: Split,
    pub next_12m: Split,
    pub months: Vec<Month>,
    pub years: Vec<Year>,
    pub projection: Vec<Year>,
    pub livrets: Vec<Livret>,
    pub rents: Rents,
    pub dividends: Dividends,
    pub expenses_monthly_cents: Cents,
    /// Revenus passifs des 12 prochains mois après impôts et charges : intérêts
    /// nets de leurs prélèvements, loyers nets d'un forfait de charges et du
    /// micro-foncier à la tranche du foyer, dividendes déjà nets.
    pub next_12m_after_tax: Split,
    /// Part des dépenses couvertes par les revenus passifs des 12 prochains
    /// mois, après impôts et charges.
    pub coverage: Option<f64>,
    /// La même, avec les montants bruts (loyers avant charges et impôts).
    pub coverage_gross: Option<f64>,
    pub fire_possible_monthly_cents: Cents,
    pub fire_target_cents: Cents,
    pub fire_progress: Option<f64>,
    /// Prochain début de quinzaine (1er ou 16) et dernier jour pour verser avant.
    pub next_quinzaine: NaiveDate,
    pub deposit_by: NaiveDate,
    pub inflation: f64,
    pub tips: Vec<Tip>,
    /// Rien à montrer : ni livret, ni loyer, ni dividende.
    pub empty: bool,
}

fn c(x: f64) -> Cents {
    x.round() as Cents
}

fn ym(d: NaiveDate) -> (i32, u32) {
    (d.year(), d.month())
}

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("date valide")
}

fn add_months(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let idx = y * 12 + m as i32 - 1 + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

/// Débuts de quinzaine (1er et 16) d'une année.
pub fn quinzaines(year: i32) -> impl Iterator<Item = NaiveDate> {
    (1..=12).flat_map(move |m| [date(year, m, 1), date(year, m, 16)])
}

/// Premier début de quinzaine strictement après `d`.
pub fn next_quinzaine(d: NaiveDate) -> NaiveDate {
    if d.day() < 16 {
        date(d.year(), d.month(), 16)
    } else {
        let (y, m) = add_months(d.year(), d.month(), 1);
        date(y, m, 1)
    }
}

// ------------------------------------------------------------------ solde des livrets

/// Historique de solde d'un livret : un point de départ connu, puis des mouvements.
#[derive(Debug, Clone, Default)]
pub struct Ledger {
    /// Premier jour où le solde est connu (en fin de journée).
    pub start: Option<NaiveDate>,
    pub start_cents: Cents,
    /// Mouvements datés, triés (versements > 0, retraits < 0).
    pub moves: Vec<(NaiveDate, Cents)>,
}

impl Ledger {
    /// Construit l'historique : les opérations si le compte en a (ancrées sur la
    /// dernière valeur connue), sinon les écarts entre valeurs successives.
    pub fn build(vals: &[&Valuation], ops: &[&Operation]) -> Self {
        let mut vals: Vec<&Valuation> = vals.to_vec();
        vals.sort_by_key(|v| v.date);
        let mut ops: Vec<&Operation> = ops.to_vec();
        ops.sort_by_key(|o| o.date);
        let from_values = |vals: &[&Valuation]| -> Ledger {
            let Some(first) = vals.first() else {
                return Ledger::default();
            };
            let mut moves = vec![];
            let mut prev = first.value_cents;
            for v in &vals[1..] {
                if v.value_cents != prev {
                    moves.push((v.date, v.value_cents - prev));
                }
                prev = v.value_cents;
            }
            Ledger {
                start: Some(first.date),
                start_cents: first.value_cents,
                moves,
            }
        };
        let (Some(anchor), Some(first_op)) = (vals.last(), ops.first()) else {
            return from_values(&vals);
        };
        // Solde juste avant la première opération.
        let before: Cents = anchor.value_cents
            - ops
                .iter()
                .filter(|o| o.date <= anchor.date)
                .map(|o| o.amount_cents)
                .sum::<Cents>();
        let day_before = first_op.date - Duration::days(1);
        let older: Vec<&Valuation> = vals
            .iter()
            .copied()
            .filter(|v| v.date <= day_before)
            .collect();
        let mut led = if older.is_empty() {
            Ledger {
                start: Some(day_before),
                start_cents: before,
                moves: vec![],
            }
        } else {
            let mut l = from_values(&older);
            let at = l.balance_at(day_before).unwrap_or(before);
            if at != before {
                l.moves.push((day_before, before - at));
            }
            l
        };
        led.moves
            .extend(ops.iter().map(|o| (o.date, o.amount_cents)));
        led.moves.sort_by_key(|m| m.0);
        led
    }

    /// Solde en fin de journée, `None` avant le début connu.
    pub fn balance_at(&self, d: NaiveDate) -> Option<Cents> {
        let start = self.start?;
        if d < start {
            return None;
        }
        Some(
            self.start_cents
                + self
                    .moves
                    .iter()
                    .take_while(|m| m.0 <= d)
                    .map(|m| m.1)
                    .sum::<Cents>(),
        )
    }

    /// Solde qui porte intérêt pendant la quinzaine qui commence le jour `s` :
    /// le solde de la veille, moins les retraits de la quinzaine (un retrait
    /// arrête de rapporter dès le début de sa quinzaine ; un versement ne
    /// rapporte qu'à partir de la suivante).
    pub fn earning(&self, s: NaiveDate) -> Option<Cents> {
        let base = self.balance_at(s - Duration::days(1))?;
        let end = next_quinzaine(s);
        let out: Cents = self
            .moves
            .iter()
            .filter(|m| m.0 >= s && m.0 < end && m.1 < 0)
            .map(|m| m.1)
            .sum();
        Some((base + out).max(0))
    }
}

/// Intérêts acquis chaque quinzaine d'une année : (début de quinzaine, intérêts en centimes, solde connu).
fn year_accruals(
    led: &Ledger,
    year: i32,
    rate: impl Fn(NaiveDate) -> f64,
    today: NaiveDate,
    current: Cents,
) -> Vec<(NaiveDate, f64, bool)> {
    quinzaines(year)
        .map(|s| {
            let r = rate(s);
            if s > today {
                // À venir : solde du jour, taux du jour.
                (s, current as f64 * r / 24.0, false)
            } else {
                match led.earning(s) {
                    Some(e) => (s, e as f64 * r / 24.0, true),
                    None => (s, 0.0, false),
                }
            }
        })
        .collect()
}

/// Intérêts versés par la banque pour une année, lus sur les opérations du livret
/// (« INTERETS », fin décembre ou début janvier).
fn paid_interest(ops: &[&Operation]) -> BTreeMap<i32, Cents> {
    let mut out = BTreeMap::new();
    for o in ops.iter().filter(|o| o.amount_cents > 0) {
        let l = normalize(&o.full_label());
        if !(l.contains("INTERET") || l.contains("INT CREDITEURS") || l.contains("REMUNERATION")) {
            continue;
        }
        let year = match (o.date.month(), o.date.day()) {
            (12, d) if d >= 20 => o.date.year(),
            (1, d) if d <= 15 => o.date.year() - 1,
            _ => continue,
        };
        *out.entry(year).or_insert(0) += o.amount_cents;
    }
    out
}

fn is_livret(kind: AccountKind) -> bool {
    kind.is_cash() && kind != AccountKind::CompteCourant
}

// ------------------------------------------------------------------ calcul

pub fn report(inp: &Inputs) -> Report {
    let today = inp.today;
    let year = today.year();
    let first_year = year - YEARS_SHOWN + 1;
    let (ty, tm) = ym(today);
    let first_month = add_months(ty, tm, -(MONTHS_SHOWN as i32) + 1);
    let month_keys: Vec<(i32, u32)> = (0..MONTHS_SHOWN as i32)
        .map(|i| add_months(first_month.0, first_month.1, i))
        .collect();
    let ttm_from = today - Duration::days(365);
    let w = |id: i64| inp.weights.get(&id).copied().unwrap_or(0.0);

    // Montants par mois et par année : [intérêts, loyers, dividendes].
    let mut by_month: BTreeMap<(i32, u32), [f64; 3]> = BTreeMap::new();
    let mut by_year: BTreeMap<i32, [f64; 3]> = BTreeMap::new();
    let mut done_year = [0.0f64; 3];
    let mut last_12m = [0.0f64; 3];
    let mut next_12m = [0.0f64; 3];
    let mut interest_from_bank: HashSet<i32> = HashSet::new();
    let mut partial: HashSet<i32> = HashSet::new();

    // ---- intérêts des livrets
    let mut livrets = vec![];
    for a in inp.accounts.iter().filter(|a| is_livret(a.kind)) {
        let weight = w(a.id);
        if weight <= 0.0 {
            continue;
        }
        let vals: Vec<&Valuation> = inp
            .valuations
            .iter()
            .filter(|v| v.account_id == a.id)
            .collect();
        let ops: Vec<&Operation> = inp
            .operations
            .iter()
            .filter(|o| o.account_id == a.id)
            .collect();
        let led = Ledger::build(&vals, &ops);
        let Some(start) = led.start else { continue };
        let current = led.balance_at(today).unwrap_or(0).max(0);
        if a.archived && current == 0 && led.moves.is_empty() {
            continue;
        }
        let meta = inp.profile.accounts.get(&a.id);
        let rate_at = |d: NaiveDate| livret_rate(a.kind, d, meta).0;
        let (rate_now, rate_source) = livret_rate(a.kind, today, meta);
        let paid = paid_interest(&ops);
        let mut ytd = 0.0;
        let mut this_year = 0.0;
        let mut last_year_est = None;
        for y in first_year..=year {
            if date(y, 12, 31) < start {
                continue;
            }
            let acc = year_accruals(&led, y, rate_at, today, current);
            let mut est: f64 = acc.iter().map(|q| q.1).sum();
            let known_from = acc.iter().find(|q| q.2).map(|q| q.0);
            if y == year {
                // Début d'année inconnu : on suppose le premier solde connu.
                if let Some(k) = known_from {
                    for q in acc.iter().filter(|q| q.0 < k) {
                        est += led.start_cents.max(0) as f64 * rate_at(q.0) / 24.0;
                    }
                }
            } else if known_from.is_none_or(|k| k > date(y, 1, 1)) {
                partial.insert(y);
            }
            if y == year - 1 {
                last_year_est = Some(c(est * weight));
            }
            // Relevé de la banque : il fait foi ; la répartition par mois garde la forme estimée.
            let scale = match paid.get(&y) {
                Some(&p) if y < year && est > 0.0 => {
                    interest_from_bank.insert(y);
                    p as f64 / est
                }
                Some(&p) if y < year => {
                    interest_from_bank.insert(y);
                    by_month.entry((y, 12)).or_default()[0] += p as f64 * weight;
                    by_year.entry(y).or_default()[0] += p as f64 * weight;
                    0.0
                }
                _ => 1.0,
            };
            for (s, v, _) in &acc {
                let v = v * scale * weight;
                if *s <= today {
                    by_month.entry(ym(*s)).or_default()[0] += v;
                    if *s > ttm_from {
                        last_12m[0] += v;
                    }
                    if y == year {
                        done_year[0] += v;
                        ytd += v;
                    }
                }
                by_year.entry(y).or_default()[0] += if y == year && *s > today { 0.0 } else { v };
            }
            if y == year {
                let rest: f64 = acc
                    .iter()
                    .filter(|q| q.0 > today)
                    .map(|q| q.1 * weight)
                    .sum();
                let assumed: f64 = known_from
                    .map(|k| {
                        acc.iter()
                            .filter(|q| q.0 < k)
                            .map(|q| led.start_cents.max(0) as f64 * rate_at(q.0) / 24.0 * weight)
                            .sum()
                    })
                    .unwrap_or(0.0);
                by_year.entry(y).or_default()[0] += rest + assumed;
                this_year = ytd + rest + assumed;
            }
        }
        let next = current as f64 * rate_now * weight;
        next_12m[0] += next;
        livrets.push(Livret {
            account_id: a.id,
            name: a.name.clone(),
            institution: a.institution.clone(),
            kind: a.kind,
            balance_cents: c(current as f64 * weight),
            rate: rate_now,
            rate_source,
            earned_ytd_cents: c(ytd),
            this_year_cents: c(this_year),
            next_12m_cents: c(next),
            last_year_paid_cents: paid.get(&(year - 1)).map(|p| c(*p as f64 * weight)),
            last_year_estimated_cents: last_year_est,
            tax_rate: rates::tax_rate(a.kind, meta.and_then(|m| m.opened_on), today),
            known_since: Some(start),
            below_inflation: rate_now < inp.profile.inflation && current > 0,
        });
    }
    livrets.sort_by(|a, b| b.balance_cents.cmp(&a.balance_cents));

    // ---- loyers et dividendes encaissés
    let rental: Vec<&Property> = inp
        .properties
        .iter()
        .filter(|p| p.usage == Usage::Locatif && w(p.account_id) > 0.0)
        .collect();
    let has_rental = !rental.is_empty();
    // Dividendes des avis d'opéré / relevés de coupons.
    let div_txs: Vec<&SecTx> = inp
        .sec_txs
        .iter()
        .filter(|t| t.kind == TxKind::Dividende && w(t.account_id) > 0.0)
        .collect();
    let accounts_with_div_txs: HashSet<i64> = div_txs.iter().map(|t| t.account_id).collect();
    let mut rent_lines: BTreeMap<String, Line> = BTreeMap::new();
    let mut div_lines: BTreeMap<String, Line> = BTreeMap::new();
    let add_line = |lines: &mut BTreeMap<String, Line>, label: &str, d: NaiveDate, amount: f64| {
        let l = lines.entry(label.to_owned()).or_insert(Line {
            label: label.to_owned(),
            last_12m_cents: 0,
            count: 0,
            last_date: None,
        });
        if d > ttm_from {
            l.last_12m_cents += c(amount);
            l.count += 1;
        }
        l.last_date = Some(l.last_date.map_or(d, |x| x.max(d)));
    };
    let mut rent_ops = 0usize;
    let mut book = |kind: usize, d: NaiveDate, amount: f64| {
        if d > today {
            return;
        }
        by_month.entry(ym(d)).or_default()[kind] += amount;
        by_year.entry(d.year()).or_default()[kind] += amount;
        if d.year() == year {
            done_year[kind] += amount;
        }
        if d > ttm_from {
            last_12m[kind] += amount;
        }
    };
    let mut gross_12m = 0.0;
    let mut tax_12m = 0.0;
    for t in &div_txs {
        let amount = t.net_cents as f64 * w(t.account_id);
        book(2, t.date, amount);
        add_line(&mut div_lines, &t.name, t.date, amount);
        if t.date > ttm_from && t.date <= today {
            gross_12m +=
                t.gross_cents.unwrap_or(t.net_cents + t.tax_cents) as f64 * w(t.account_id);
            tax_12m += t.tax_cents as f64 * w(t.account_id);
        }
    }
    for (o, cat) in inp.operations.iter().zip(inp.categories) {
        if o.amount_cents <= 0 || w(o.account_id) <= 0.0 {
            continue;
        }
        let amount = o.amount_cents as f64 * w(o.account_id);
        let label = o
            .counterparty
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| o.label.clone());
        match cat {
            OpCategory::Revenu(IncomeKind::Loyers) => {}
            // « LOYER » est d'abord une dépense ; reçu, c'est un loyer si le foyer loue un bien.
            OpCategory::Depense(ExpenseKind::Logement)
                if has_rental && normalize(&o.label).contains("LOYER") => {}
            OpCategory::Revenu(IncomeKind::Dividendes) => {
                let dup = accounts_with_div_txs.contains(&o.account_id)
                    || div_txs.iter().any(|t| {
                        t.net_cents == o.amount_cents && (t.date - o.date).num_days().abs() <= 7
                    });
                if !dup {
                    book(2, o.date, amount);
                    add_line(&mut div_lines, &label, o.date, amount);
                }
                continue;
            }
            _ => continue,
        }
        book(1, o.date, amount);
        add_line(&mut rent_lines, &label, o.date, amount);
        rent_ops += 1;
    }

    // Budget : seulement quand rien n'a été encaissé sur 12 mois.
    let budget_monthly = |k: IncomeKind| -> f64 {
        inp.profile
            .incomes
            .iter()
            .filter(|l| l.kind == k && l.person_id.is_none_or(|p| inp.persons.contains(&p)))
            .map(|l| l.frequency.monthly(l.amount_cents))
            .sum()
    };
    let months_left = 12 - today.month() as i32;
    let mut rest_of_year = [0.0f64; 3];
    let rent_source = if last_12m[1] > 0.0 {
        Source::Operations
    } else if budget_monthly(IncomeKind::Loyers) > 0.0 {
        Source::Budget
    } else {
        Source::Aucune
    };
    let rent_monthly = match rent_source {
        Source::Operations => last_12m[1] / 12.0,
        Source::Budget => budget_monthly(IncomeKind::Loyers),
        Source::Aucune => 0.0,
    };
    next_12m[1] = rent_monthly * 12.0;
    rest_of_year[1] = rent_monthly * months_left as f64;
    if rent_source == Source::Budget {
        // Le budget sert aussi d'historique récent : 12 mois au loyer déclaré.
        for &(y, m) in month_keys.iter().filter(|k| **k <= (ty, tm)).rev().take(12) {
            by_month.entry((y, m)).or_default()[1] += rent_monthly;
        }
        last_12m[1] = rent_monthly * 12.0;
        done_year[1] = rent_monthly * today.month() as f64;
        by_year.entry(year).or_default()[1] += done_year[1];
    }
    let div_source = if last_12m[2] > 0.0 {
        Source::Operations
    } else if budget_monthly(IncomeKind::Dividendes) > 0.0 {
        Source::Budget
    } else {
        Source::Aucune
    };
    match div_source {
        Source::Operations => {
            next_12m[2] = last_12m[2];
            // Fin d'année : les dividendes de la même période l'an dernier.
            let from = date(year - 1, today.month(), today.day().min(28));
            let to = date(year - 1, 12, 31);
            rest_of_year[2] = div_txs
                .iter()
                .filter(|t| t.date > from && t.date <= to)
                .map(|t| t.net_cents as f64 * w(t.account_id))
                .sum::<f64>()
                + inp
                    .operations
                    .iter()
                    .zip(inp.categories)
                    .filter(|(o, cat)| {
                        **cat == OpCategory::Revenu(IncomeKind::Dividendes)
                            && o.amount_cents > 0
                            && o.date > from
                            && o.date <= to
                            && !accounts_with_div_txs.contains(&o.account_id)
                    })
                    .map(|(o, _)| o.amount_cents as f64 * w(o.account_id))
                    .sum::<f64>();
        }
        Source::Budget => {
            let m = budget_monthly(IncomeKind::Dividendes);
            next_12m[2] = m * 12.0;
            last_12m[2] = m * 12.0;
            rest_of_year[2] = m * months_left as f64;
            done_year[2] = m * today.month() as f64;
            by_year.entry(year).or_default()[2] += done_year[2];
        }
        Source::Aucune => {}
    }
    for k in 1..3 {
        by_year.entry(year).or_default()[k] += rest_of_year[k];
    }

    // ---- assemblage
    let split = |a: [f64; 3]| Split::new(a[0], a[1], a[2]);
    let months: Vec<Month> = month_keys
        .iter()
        .map(|&(y, m)| Month {
            month: format!("{y}-{m:02}"),
            split: split(by_month.get(&(y, m)).copied().unwrap_or_default()),
        })
        .collect();
    let mut years: Vec<Year> = (first_year..=year)
        .map(|y| {
            let s = split(by_year.get(&y).copied().unwrap_or_default());
            Year {
                year: y,
                split: s,
                estimated: y == year,
                done_cents: if y == year {
                    split(done_year).total_cents
                } else {
                    s.total_cents
                },
                interest_from_bank: interest_from_bank.contains(&y),
                partial: partial.contains(&y),
            }
        })
        .collect();
    while years.len() > 1 && years[0].split.total_cents == 0 {
        years.remove(0);
    }

    // Projection : livrets capitalisés au taux du jour, loyers et dividendes indexés sur l'inflation.
    let infl = inp.profile.inflation;
    let mut balances: Vec<(f64, f64)> = livrets
        .iter()
        .map(|l| (l.balance_cents as f64, l.rate))
        .collect();
    let mut projection = vec![];
    for i in 1..=PROJECTION_YEARS {
        let interest: f64 = balances.iter().map(|(b, r)| b * r).sum();
        for (b, r) in balances.iter_mut() {
            *b *= 1.0 + *r;
        }
        let g = (1.0 + infl).powi(i - 1);
        let s = Split::new(interest, next_12m[1] * g, next_12m[2] * g);
        projection.push(Year {
            year: year + i,
            split: s,
            estimated: true,
            done_cents: 0,
            interest_from_bank: false,
            partial: false,
        });
    }

    let next = split(next_12m);
    let after_tax = after_tax(inp, &livrets, next_12m);
    let cover = |total: Cents| {
        (inp.expenses_monthly_cents > 0)
            .then(|| total as f64 / 12.0 / inp.expenses_monthly_cents as f64)
    };
    let coverage = cover(after_tax.total_cents);
    let coverage_gross = cover(next.total_cents);
    let nq = next_quinzaine(today);
    let deposit_by = nq - Duration::days(1);

    let tips = tips(inp, &livrets, &rental, rent_ops, nq, deposit_by, &after_tax);

    let empty = livrets.is_empty()
        && rent_source == Source::Aucune
        && div_source == Source::Aucune
        && !has_rental;
    let sorted = |m: BTreeMap<String, Line>| {
        let mut v: Vec<Line> = m.into_values().filter(|l| l.last_12m_cents > 0).collect();
        v.sort_by(|a, b| b.last_12m_cents.cmp(&a.last_12m_cents));
        v
    };
    let rent_lines = sorted(rent_lines);
    let div_lines = sorted(div_lines);
    Report {
        as_of: today,
        monthly_cents: c((last_12m[0] + last_12m[1] + last_12m[2]) / 12.0),
        last_12m: split(last_12m),
        next_12m: next,
        months,
        years,
        projection,
        livrets,
        rents: Rents {
            source: rent_source,
            last_12m_cents: c(last_12m[1]),
            monthly_cents: c(rent_monthly),
            rental_properties: rental.len() as u32,
            lines: rent_lines,
        },
        dividends: Dividends {
            source: div_source,
            last_12m_cents: c(last_12m[2]),
            last_12m_gross_cents: c(gross_12m),
            last_12m_tax_cents: c(tax_12m),
            lines: div_lines,
        },
        expenses_monthly_cents: inp.expenses_monthly_cents,
        next_12m_after_tax: after_tax,
        coverage,
        coverage_gross,
        fire_possible_monthly_cents: inp.fire_possible_monthly_cents,
        fire_target_cents: inp.fire_target_cents,
        fire_progress: inp.fire_progress,
        next_quinzaine: nq,
        deposit_by,
        inflation: infl,
        tips,
        empty,
    }
}

/// Revenus passifs des 12 prochains mois après impôts et charges.
fn after_tax(inp: &Inputs, livrets: &[Livret], next_12m: [f64; 3]) -> Split {
    let interest: f64 = livrets
        .iter()
        .map(|l| l.next_12m_cents as f64 * (1.0 - l.tax_rate))
        .sum();
    let rents = next_12m[1];
    let rents_net = rents * (1.0 - RENT_CHARGES_SHARE)
        - rents * RENT_TAXABLE_SHARE * (inp.tmi.max(0.0) + RENT_SOCIAL_RATE);
    Split::new(interest, rents_net.max(0.0), next_12m[2])
}

fn fr_date(d: NaiveDate) -> String {
    const M: [&str; 12] = [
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
    let day = if d.day() == 1 {
        "1er".to_owned()
    } else {
        d.day().to_string()
    };
    format!("{day} {}", M[d.month0() as usize])
}

fn tips(
    inp: &Inputs,
    livrets: &[Livret],
    rental: &[&Property],
    rent_ops: usize,
    nq: NaiveDate,
    deposit_by: NaiveDate,
    next: &Split,
) -> Vec<Tip> {
    let mut out = vec![];
    let tip = |title: String, detail: String, view: Option<&str>, tab: Option<&str>| Tip {
        title,
        detail,
        view: view.map(str::to_owned),
        tab: tab.map(str::to_owned),
    };
    if !livrets.is_empty() {
        out.push(tip(
            format!("Verse sur tes livrets au plus tard le {}", fr_date(deposit_by)),
            format!(
                "Les intérêts se comptent par quinzaine (du 1er au 15, du 16 à la fin du mois). Un versement rapporte à partir de la quinzaine suivante : fait le {}, il rapporte dès le {}. Pour un retrait, c'est l'inverse : il cesse de rapporter dès le début de sa quinzaine, donc retirer le 1er ou le 16 ne fait rien perdre. Selon les banques, la date de valeur peut décaler d'un jour.",
                fr_date(deposit_by),
                fr_date(nq)
            ),
            None,
            None,
        ));
    }
    if let Some(l) = livrets
        .iter()
        .filter(|l| l.below_inflation && l.balance_cents >= 1_000_00)
        .max_by_key(|l| l.balance_cents)
    {
        out.push(tip(
            format!("{} rapporte moins que l'inflation", l.name),
            format!(
                "Son taux ({}) est sous l'inflation retenue ({}) : l'argent garde sa sécurité mais perd un peu de pouvoir d'achat chaque année. Garde-y ton épargne de précaution, et regarde ton plan d'épargne pour le reste.",
                pct(l.rate),
                pct(inp.profile.inflation)
            ),
            Some("objectifs"),
            Some("plan"),
        ));
    }
    if let Some(l) = livrets
        .iter()
        .filter(|l| l.tax_rate > 0.0 && l.balance_cents > 0)
        .max_by_key(|l| l.balance_cents)
    {
        out.push(tip(
            format!("Les intérêts de {} sont imposés", l.name),
            format!(
                "Ils supportent {} de prélèvements : les montants affichés sont bruts. Le Livret A, le LDDS, le LEP et le Livret jeune sont exonérés : remplis-les d'abord si tu as encore de la place.",
                pct(l.tax_rate)
            ),
            Some("patrimoine"),
            Some("comptes"),
        ));
    }
    if !rental.is_empty() && rent_ops == 0 {
        out.push(tip(
            "Aucun loyer encaissé trouvé".into(),
            "Tu as un bien en location, mais aucune opération n'est classée « Loyers ». Classe un virement de ton locataire dans la catégorie Loyers (une règle se propose pour les suivants), ou saisis le loyer dans ton budget.".into(),
            Some("budget"),
            Some("operations"),
        ));
    }
    // Écart calculé après impôts et charges : c'est ce qui paie les dépenses.
    if inp.expenses_monthly_cents > 0 && next.total_cents > 0 {
        let monthly = next.total_cents as f64 / 12.0;
        let gap = inp.expenses_monthly_cents as f64 - monthly;
        if gap > 0.0 && inp.profile.withdrawal_rate > 0.0 {
            out.push(tip(
                format!("Il manque {} par mois pour couvrir tes dépenses", crate::finance::euros(c(gap))),
                format!(
                    "Avec la règle des {} retenue pour l'indépendance financière, un patrimoine supplémentaire d'environ {} placé couvrirait l'écart. Ton plan d'épargne calcule quand tu pourrais l'atteindre.",
                    pct(inp.profile.withdrawal_rate),
                    crate::finance::euros(c(gap * 12.0 / inp.profile.withdrawal_rate))
                ),
                Some("objectifs"),
                Some("plan"),
            ));
        }
    }
    out
}

fn pct(x: f64) -> String {
    let s = format!("{:.2}", x * 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{} %", s.replace('.', ","))
}
