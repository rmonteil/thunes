//! Bilan du mois : ce qui a bougé pendant un mois, en une page.
//!
//! Pas de nouveau calcul de fond : les flux viennent du moteur des opérations
//! (`ledger::overview`, le même que Budget › Vue d'ensemble et la liste des
//! opérations), le patrimoine du tableau de bord (`analytics`), l'épargne
//! réellement constituée de `finance::Measured`, le budget prévu de
//! `finance::Budget`. Ce module compare ces chiffres d'un mois à l'autre,
//! repère ce qui sort de l'habitude et l'écrit en quelques phrases.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::finance::categorize::KindAmount;
use crate::finance::categorize::{OpCategory, Rule, label_stem, normalize};
use crate::finance::euros;
use crate::finance::profile::ExpenseKind;
use crate::ledger::{self, Filter, MonthStat, category_key};
use crate::model::{Category, Cents};
use crate::store::OperationRow;

/// Mois d'historique regardés pour juger de l'habitude.
pub const HISTORY_MONTHS: u32 = 6;
/// Mois précédents qui servent de moyenne de référence.
pub const AVERAGE_MONTHS: usize = 3;
/// Une dépense ponctuelle est inhabituelle à partir de ce montant…
pub const UNUSUAL_OP_MIN_CENTS: Cents = 100_00;
/// … et une dépense jamais vue à partir de celui-ci.
pub const NEW_OP_MIN_CENTS: Cents = 150_00;
/// Un poste est inhabituel s'il dépasse sa moyenne d'au moins ce montant…
pub const UNUSUAL_CAT_MIN_CENTS: Cents = 50_00;
/// … et d'au moins cette part.
pub const UNUSUAL_CAT_SHARE: f64 = 0.3;
/// Jours du mois suivant pendant lesquels le bilan est signalé dans « À faire ».
pub const NOTICE_DAYS: u32 = 10;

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

/// « 2026-11 ».
pub fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// « novembre ».
pub fn month_name(d: NaiveDate) -> &'static str {
    MONTHS_FR[d.month0() as usize]
}

/// « d'octobre », « de novembre » : élision devant une voyelle.
pub fn of_month(d: NaiveDate) -> String {
    let n = month_name(d);
    if n.starts_with(['a', 'o']) {
        format!("d'{n}")
    } else {
        format!("de {n}")
    }
}

/// Premier jour du mois d'une date.
pub fn first_day(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Dernier jour du mois d'une date.
pub fn last_day(d: NaiveDate) -> NaiveDate {
    first_day(d)
        .checked_add_months(Months::new(1))
        .and_then(|n| n.pred_opt())
        .unwrap_or(d)
}

/// « 2026-11 » → 1er novembre 2026.
pub fn parse_month(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d").ok()
}

/// Mois dont on fait le bilan par défaut : le dernier mois terminé.
pub fn default_month(today: NaiveDate) -> NaiveDate {
    first_day(today)
        .checked_sub_months(Months::new(1))
        .unwrap_or(today)
}

// ------------------------------------------------------------------ entrées

/// Patrimoine net à une date (tableau de bord du même périmètre).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Worth {
    pub total_cents: Cents,
    pub by_category: BTreeMap<Category, Cents>,
}

pub struct Inputs<'a> {
    /// Un jour du mois dont on fait le bilan.
    pub month: NaiveDate,
    pub today: NaiveDate,
    /// Toutes les opérations (le périmètre est donné par `weights`).
    pub rows: &'a [OperationRow],
    pub rules: &'a [Rule],
    pub weights: &'a HashMap<i64, f64>,
    /// Patrimoine net la veille du mois et à sa fin (ou aujourd'hui pour le mois
    /// en cours). `None` : aucune valeur connue à cette date.
    pub worth_start: Option<Worth>,
    pub worth_end: Option<Worth>,
    /// Épargne réellement constituée ce mois-là d'après le patrimoine
    /// (`finance::Measured`, plus-values exclues), si elle est mesurable.
    pub measured_savings_cents: Option<Cents>,
    /// Budget prévu par poste, par mois (`finance::Budget::expenses_by_kind`).
    pub planned: &'a [KindAmount<ExpenseKind>],
}

// ------------------------------------------------------------------ sorties

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CategoryDelta {
    pub category: Category,
    pub start_cents: Cents,
    pub end_cents: Cents,
    pub delta_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WorthChange {
    pub start_cents: Cents,
    pub end_cents: Cents,
    pub delta_cents: Cents,
    pub pct: Option<f64>,
    /// Épargne constituée (versements, capital remboursé) : la part de la
    /// variation qui vient de toi.
    pub savings_cents: Option<Cents>,
    /// Le reste : marchés, cryptos, réévaluation des biens.
    pub market_cents: Option<Cents>,
    /// Les catégories qui ont le plus bougé d'abord.
    pub by_category: Vec<CategoryDelta>,
}

/// Totaux d'un mois d'opérations.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Totals {
    pub month: String,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    /// Versements vers des placements repérés dans les opérations.
    pub placed_cents: Cents,
    /// Revenus − dépenses.
    pub left_cents: Cents,
    pub rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Flows {
    pub current: Totals,
    /// Mois précédent, s'il a des opérations.
    pub previous: Option<Totals>,
    /// Moyenne des mois précédents (jusqu'à 3) qui ont des opérations.
    pub average: Option<Totals>,
    pub average_months: u32,
}

/// Un poste de dépense ou de revenu du mois.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Line {
    /// Clé de catégorie (« depense:alimentation »), celle des opérations.
    pub key: String,
    pub amount_cents: Cents,
    pub previous_cents: Option<Cents>,
    pub average_cents: Option<Cents>,
    /// Budget prévu pour ce poste.
    pub planned_cents: Option<Cents>,
    /// Le poste sort de l'habitude (voir `UNUSUAL_CAT_*`).
    pub unusual: bool,
}

/// Une dépense ponctuelle qui sort de l'habitude.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UnusualOp {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub category_key: String,
    /// Montant positif (part du périmètre).
    pub amount_cents: Cents,
    /// Montant habituel pour ce libellé (médiane), absent s'il n'a jamais été vu.
    pub usual_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BudgetCheck {
    pub planned_cents: Cents,
    pub spent_cents: Cents,
    /// Postes au-dessus du prévu (clé, dépassement), le plus gros d'abord.
    pub over: Vec<(String, Cents)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Recap {
    /// « 2026-11 ».
    pub month: String,
    /// « novembre 2026 ».
    pub label: String,
    pub from: NaiveDate,
    /// Dernier jour du mois, ou aujourd'hui pour le mois en cours.
    pub to: NaiveDate,
    /// Le mois est terminé.
    pub complete: bool,
    pub worth: Option<WorthChange>,
    /// Absent sans aucune opération ce mois-là.
    pub flows: Option<Flows>,
    pub expenses: Vec<Line>,
    pub incomes: Vec<Line>,
    pub unusual_ops: Vec<UnusualOp>,
    pub budget: Option<BudgetCheck>,
    /// L'essentiel en quelques phrases, le plus important d'abord.
    pub highlights: Vec<String>,
    /// Assez d'historique pour juger de l'habitude (au moins 2 mois avant).
    pub has_history: bool,
}

// ------------------------------------------------------------------ calcul

fn totals(m: &MonthStat) -> Totals {
    let left = m.income_cents - m.expense_cents;
    Totals {
        month: m.month.clone(),
        income_cents: m.income_cents,
        expense_cents: m.expense_cents,
        placed_cents: m.savings_cents,
        left_cents: left,
        rate: (m.income_cents > 0).then(|| left as f64 / m.income_cents as f64),
    }
}

fn has_ops(m: &MonthStat) -> bool {
    m.income_cents != 0 || m.expense_cents != 0 || m.savings_cents != 0
}

fn median(v: &mut [Cents]) -> Option<Cents> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2
    })
}

/// Libellé court d'un poste, pour les phrases.
pub fn key_label(key: &str) -> String {
    let l = match key {
        "depense:logement" => "loyer et charges",
        "depense:credit_immo" => "crédit immobilier",
        "depense:credit_conso" => "crédit conso",
        "depense:impots" => "impôts",
        "depense:urssaf" => "cotisations URSSAF",
        "depense:assurances" => "assurances",
        "depense:energie" => "énergie",
        "depense:telecom" => "internet et téléphone",
        "depense:transport" => "transport",
        "depense:alimentation" => "courses",
        "depense:enfants" => "enfants",
        "depense:sante" => "santé",
        "depense:abonnements" => "abonnements",
        "depense:shopping" => "shopping",
        "depense:restaurants" => "restaurants",
        "depense:loisirs" => "loisirs",
        "depense:vacances" => "vacances",
        "depense:dons" => "dons",
        "depense:autre" => "autres dépenses",
        "inconnu" => "dépenses non classées",
        "revenu:salaire" => "salaire",
        "revenu:prime" => "prime",
        "revenu:treizieme_mois" => "13e mois",
        "revenu:interessement" => "intéressement",
        "revenu:independant" => "revenus d'indépendant",
        "revenu:loyers" => "loyers",
        "revenu:dividendes" => "dividendes et intérêts",
        "revenu:pension" => "pension",
        "revenu:allocations" => "allocations",
        _ => "autres revenus",
    };
    l.to_owned()
}

/// « 2,7 % » (une décimale, comme à l'écran), « 28 % » si elle est nulle.
fn pct_str(x: f64) -> String {
    let t = (x * 1000.0).round().abs() as i64;
    if t % 10 == 0 {
        format!("{} %", t / 10)
    } else {
        format!("{},{} %", t / 10, t % 10)
    }
}

/// Nom de l'opération pour regrouper ses répétitions : la contrepartie, sinon le libellé.
fn op_name(r: &OperationRow) -> String {
    r.counterparty
        .as_deref()
        .map(normalize)
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| label_stem(&r.label))
}

pub fn recap(inp: &Inputs) -> Recap {
    let from = first_day(inp.month);
    let end = last_day(inp.month);
    let complete = inp.today > end;
    let to = if complete { end } else { inp.today.max(from) };
    let history_from = from
        .checked_sub_months(Months::new(HISTORY_MONTHS))
        .unwrap_or(from);
    let key = month_key(from);

    // Flux : le moteur des opérations, sur le mois et les mois d'avant.
    let span = ledger::overview(
        inp.rows,
        inp.rules,
        inp.weights,
        &Filter {
            from: Some(history_from),
            to: Some(to),
            limit: Some(0),
            ..Default::default()
        },
    );
    let this = span
        .months
        .iter()
        .find(|m| m.month == key)
        .filter(|m| has_ops(m));
    let before: Vec<&MonthStat> = span
        .months
        .iter()
        .filter(|m| m.month < key && has_ops(m))
        .collect();
    let prev_key = month_key(from.checked_sub_months(Months::new(1)).unwrap_or(from));
    let previous = before.iter().find(|m| m.month == prev_key).copied();
    let recent: Vec<&MonthStat> = before.iter().rev().take(AVERAGE_MONTHS).copied().collect();
    let has_history = before.len() >= 2;

    let flows = this.map(|m| {
        let n = recent.len() as Cents;
        let average = (n > 0).then(|| {
            let inc = recent.iter().map(|m| m.income_cents).sum::<Cents>() / n;
            let exp = recent.iter().map(|m| m.expense_cents).sum::<Cents>() / n;
            let sav = recent.iter().map(|m| m.savings_cents).sum::<Cents>() / n;
            totals(&MonthStat {
                month: "moyenne".into(),
                income_cents: inc,
                expense_cents: exp,
                savings_cents: sav,
                by_category: BTreeMap::new(),
            })
        });
        Flows {
            current: totals(m),
            previous: previous.map(totals),
            average,
            average_months: recent.len() as u32,
        }
    });

    // Postes de dépense : réel, mois précédent, moyenne, prévu.
    let planned: HashMap<String, Cents> = inp
        .planned
        .iter()
        .filter(|k| k.amount_cents > 0)
        .map(|k| (category_key(&OpCategory::Depense(k.kind)), k.amount_cents))
        .collect();
    let mut keys: Vec<String> = this
        .map(|m| m.by_category.keys().cloned().collect())
        .unwrap_or_default();
    for k in recent
        .iter()
        .flat_map(|m| m.by_category.keys())
        .chain(planned.keys())
    {
        if !keys.contains(k) {
            keys.push(k.clone());
        }
    }
    let mut expenses: Vec<Line> = if this.is_some() {
        keys.iter()
            .map(|k| {
                let amount = this
                    .and_then(|m| m.by_category.get(k))
                    .copied()
                    .unwrap_or(0);
                let average = (!recent.is_empty()).then(|| {
                    recent
                        .iter()
                        .map(|m| m.by_category.get(k).copied().unwrap_or(0))
                        .sum::<Cents>()
                        / recent.len() as Cents
                });
                let unusual = has_history
                    && complete
                    && average.is_some_and(|a| {
                        // Un poste nouveau se voit déjà dans les dépenses inhabituelles.
                        let over = amount - a;
                        a > 0
                            && over >= UNUSUAL_CAT_MIN_CENTS
                            && over as f64 >= a as f64 * UNUSUAL_CAT_SHARE
                    });
                Line {
                    key: k.clone(),
                    amount_cents: amount,
                    previous_cents: previous.map(|m| m.by_category.get(k).copied().unwrap_or(0)),
                    average_cents: average,
                    planned_cents: planned.get(k).copied(),
                    unusual,
                }
            })
            .filter(|l| {
                l.amount_cents != 0
                    || l.planned_cents.is_some()
                    || l.average_cents.unwrap_or(0) != 0
            })
            .collect()
    } else {
        vec![]
    };
    expenses.sort_by_key(|l| (std::cmp::Reverse(l.amount_cents), l.key.clone()));

    // Revenus du mois par poste, comparés au mois précédent.
    let month_ov = |from: NaiveDate, to: NaiveDate| {
        ledger::overview(
            inp.rows,
            inp.rules,
            inp.weights,
            &Filter {
                from: Some(from),
                to: Some(to),
                limit: Some(0),
                ..Default::default()
            },
        )
    };
    let mut incomes = vec![];
    if let Some(m) = this {
        let cur = month_ov(from, to);
        let prev_from = from.checked_sub_months(Months::new(1)).unwrap_or(from);
        let prev = previous.map(|_| month_ov(prev_from, from.pred_opt().unwrap_or(from)));
        let by_key = |ov: &ledger::Overview| -> BTreeMap<String, Cents> {
            let mut out: BTreeMap<String, Cents> = ov
                .categories
                .iter()
                .filter(|c| c.key.starts_with("revenu:"))
                .map(|c| (c.key.clone(), c.total_cents))
                .collect();
            // Le reste des rentrées (crédits non classés) : « autres revenus ».
            let rest = ov.income_cents - out.values().sum::<Cents>();
            if rest != 0 {
                *out.entry("revenu:autre".into()).or_default() += rest;
            }
            out.retain(|_, v| *v != 0);
            out
        };
        let cur_k = by_key(&cur);
        let prev_k = prev.as_ref().map(by_key);
        for (k, v) in &cur_k {
            incomes.push(Line {
                key: k.clone(),
                amount_cents: *v,
                previous_cents: prev_k.as_ref().map(|p| p.get(k).copied().unwrap_or(0)),
                average_cents: None,
                planned_cents: None,
                unusual: false,
            });
        }
        // Un revenu habituel absent ce mois-ci se voit aussi.
        if let Some(p) = &prev_k {
            for (k, v) in p.iter().filter(|(k, _)| !cur_k.contains_key(*k)) {
                incomes.push(Line {
                    key: k.clone(),
                    amount_cents: 0,
                    previous_cents: Some(*v),
                    average_cents: None,
                    planned_cents: None,
                    unusual: false,
                });
            }
        }
        incomes.sort_by_key(|l| (std::cmp::Reverse(l.amount_cents), l.key.clone()));
        debug_assert_eq!(cur.income_cents, m.income_cents);
    }

    // Dépenses ponctuelles inhabituelles : bien plus chères que d'habitude pour
    // le même libellé, ou jamais vues et importantes.
    let mut unusual_ops = vec![];
    if this.is_some() && has_history && complete {
        // Parts de chaque opération (une opération ventilée compte pour chacune de ses parts).
        let pieces = ledger::categorize_pieces(inp.rows, inp.rules);
        let mut seen: HashMap<String, Vec<Cents>> = HashMap::new();
        let mut candidates = vec![];
        for (r, parts) in inp.rows.iter().zip(&pieces) {
            let w = inp.weights.get(&r.account_id).copied().unwrap_or(0.0);
            if w <= 0.0 || r.date < history_from || r.date > to {
                continue;
            }
            for (cents, c) in parts {
                if *cents >= 0
                    || matches!(
                        c,
                        OpCategory::Interne | OpCategory::Epargne | OpCategory::Revenu(_)
                    )
                {
                    continue;
                }
                let amount = -(*cents as f64 * w).round() as Cents;
                if r.date < from {
                    seen.entry(op_name(r)).or_default().push(amount);
                } else {
                    candidates.push((r, c, amount));
                }
            }
        }
        for (r, c, amount) in candidates {
            let usual = seen.get_mut(&op_name(r)).and_then(|v| median(v));
            let flagged = match usual {
                Some(u) => {
                    amount >= UNUSUAL_OP_MIN_CENTS
                        && amount >= 2 * u
                        && amount - u >= UNUSUAL_CAT_MIN_CENTS
                }
                None => amount >= NEW_OP_MIN_CENTS,
            };
            if flagged {
                unusual_ops.push(UnusualOp {
                    id: r.id,
                    account_id: r.account_id,
                    date: r.date,
                    label: r
                        .counterparty
                        .clone()
                        .filter(|c| !c.trim().is_empty())
                        .unwrap_or_else(|| r.label.clone()),
                    category_key: category_key(c),
                    amount_cents: amount,
                    usual_cents: usual,
                });
            }
        }
        unusual_ops.sort_by_key(|o| (std::cmp::Reverse(o.amount_cents), o.id));
        unusual_ops.truncate(5);
    }

    // Budget prévu contre réel.
    let budget = (this.is_some() && !planned.is_empty()).then(|| {
        let mut over: Vec<(String, Cents)> = expenses
            .iter()
            .filter_map(|l| {
                let p = l.planned_cents?;
                let d = l.amount_cents - p;
                (d >= 20_00 && d as f64 >= p as f64 * 0.1).then(|| (l.key.clone(), d))
            })
            .collect();
        over.sort_by_key(|(_, d)| std::cmp::Reverse(*d));
        BudgetCheck {
            planned_cents: planned.values().sum(),
            spent_cents: this.map_or(0, |m| m.expense_cents),
            over,
        }
    });

    // Patrimoine : variation et part qui vient de l'épargne.
    let worth = match (&inp.worth_start, &inp.worth_end) {
        (Some(a), Some(b)) => {
            let delta = b.total_cents - a.total_cents;
            let mut by_category: Vec<CategoryDelta> = a
                .by_category
                .keys()
                .chain(b.by_category.keys())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .map(|c| {
                    let s = a.by_category.get(c).copied().unwrap_or(0);
                    let e = b.by_category.get(c).copied().unwrap_or(0);
                    CategoryDelta {
                        category: *c,
                        start_cents: s,
                        end_cents: e,
                        delta_cents: e - s,
                    }
                })
                .filter(|d| d.delta_cents != 0)
                .collect();
            by_category.sort_by_key(|d| std::cmp::Reverse(d.delta_cents.abs()));
            let savings = inp.measured_savings_cents.filter(|_| complete);
            Some(WorthChange {
                start_cents: a.total_cents,
                end_cents: b.total_cents,
                delta_cents: delta,
                pct: (a.total_cents != 0).then(|| delta as f64 / a.total_cents.abs() as f64),
                savings_cents: savings,
                market_cents: savings.map(|s| delta - s),
                by_category,
            })
        }
        _ => None,
    };

    let mut r = Recap {
        month: key,
        label: format!("{} {}", month_name(from), from.year()),
        from,
        to,
        complete,
        worth,
        flows,
        expenses,
        incomes,
        unusual_ops,
        budget,
        highlights: vec![],
        has_history,
    };
    r.highlights = highlights(&r, from);
    r
}

/// L'essentiel du mois en phrases courtes.
fn highlights(r: &Recap, from: NaiveDate) -> Vec<String> {
    let mut out = vec![];
    let prev = from.checked_sub_months(Months::new(1)).unwrap_or(from);
    let since = if r.complete {
        ""
    } else {
        " depuis le début du mois"
    };

    if let Some(w) = &r.worth {
        let verb = if w.delta_cents >= 0 {
            "gagné"
        } else {
            "perdu"
        };
        let pct = w
            .pct
            .map(|p| {
                format!(
                    " ({}{})",
                    if w.delta_cents >= 0 { "+" } else { "-" },
                    pct_str(p)
                )
            })
            .unwrap_or_default();
        let split = match (w.savings_cents, w.market_cents) {
            (Some(s), Some(m)) if s != 0 || m != 0 => {
                let mk = if m >= 0 {
                    format!("{} de hausse des marchés et des biens", euros(m))
                } else {
                    format!("{} de baisse des marchés et des biens", euros(-m))
                };
                if s >= 0 {
                    format!(
                        " : {} d'épargne (versements et crédits remboursés) et {mk}",
                        euros(s)
                    )
                } else {
                    format!(" : {} puisés dans ton épargne et {mk}", euros(-s))
                }
            }
            _ => String::new(),
        };
        out.push(format!(
            "Ton patrimoine net a {verb} {}{pct}{since}{split}.",
            euros(w.delta_cents.abs())
        ));
    }

    if let Some(f) = &r.flows {
        let c = &f.current;
        let cmp = match &f.previous {
            Some(p) if r.complete && p.expense_cents > 0 => {
                let d = c.expense_cents - p.expense_cents;
                if d.abs() < 10_00 {
                    format!(", autant qu'en {}", month_name(prev))
                } else {
                    format!(
                        ", {} de {} qu'en {}",
                        euros(d.abs()),
                        if d > 0 { "plus" } else { "moins" },
                        month_name(prev)
                    )
                }
            }
            _ => String::new(),
        };
        out.push(format!(
            "Tu as dépensé {}{since}{cmp}.",
            euros(c.expense_cents)
        ));
        if c.income_cents > 0 {
            if c.left_cents >= 0 {
                out.push(format!(
                    "Il te reste {} sur {} de revenus{}.",
                    euros(c.left_cents),
                    euros(c.income_cents),
                    c.rate
                        .map(|x| format!(", soit {} mis de côté", pct_str(x)))
                        .unwrap_or_default()
                ));
            } else {
                out.push(format!(
                    "Tes dépenses ont dépassé tes revenus ({}) de {}.",
                    euros(c.income_cents),
                    euros(-c.left_cents)
                ));
            }
        }
    }

    if let Some(l) = r
        .expenses
        .iter()
        .filter(|l| l.unusual)
        .max_by_key(|l| l.amount_cents - l.average_cents.unwrap_or(0))
    {
        let a = l.average_cents.unwrap_or(0);
        out.push(format!(
            "Poste en hausse : {}, {} au lieu de {} d'habitude.",
            key_label(&l.key),
            euros(l.amount_cents),
            euros(a)
        ));
    }
    if let Some(o) = r.unusual_ops.first() {
        let usual = o
            .usual_cents
            .map(|u| format!(" (d'habitude {})", euros(u)))
            .unwrap_or_else(|| " (nouvelle dépense)".into());
        out.push(format!(
            "Dépense inhabituelle : {} le {}, {}{usual}.",
            o.label.trim(),
            o.date.format("%d/%m"),
            euros(o.amount_cents)
        ));
    }
    if let Some(b) = r.budget.as_ref().filter(|_| r.complete) {
        match b.over.first() {
            Some((k, d)) => out.push(format!(
                "Budget dépassé sur {} poste{} ; le plus gros : {} (+{}).",
                b.over.len(),
                if b.over.len() > 1 { "s" } else { "" },
                key_label(k),
                euros(*d)
            )),
            None if b.spent_cents <= b.planned_cents => out.push(format!(
                "Budget tenu : {} dépensés pour {} prévus.",
                euros(b.spent_cents),
                euros(b.planned_cents)
            )),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests;
