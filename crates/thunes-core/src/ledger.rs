//! "Opérations" page: filters, statistics and series for the charts.
//! Pure function: receives all the transactions and returns the filtered view.
//!
//! Conventions (the same as the indicators):
//! - an "income" credit is income, an "expense" debit an expense;
//! - a refund (credit in an expense category) reduces the expense;
//! - an unknown debit counts as an "Other" expense, an unknown credit as income;
//! - transfers to investments are savings, not an expense;
//! - transfers between one's own accounts are neutral (hidden by default).

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{
    Categorizer, OpCategory, Operation, Rule, label_stem, normalize, rule_matches,
};
use crate::finance::custom::custom_key;
use crate::finance::profile::{ExpenseKind, IncomeKind};
use crate::finance::split::expand_splits;
use crate::funding::{JointAccount, SplitView};
use crate::model::Cents;
use crate::store::OperationRow;

/// Stable text key of a category: "depense:alimentation", "epargne"…
pub fn category_key(c: &OpCategory) -> String {
    let kind = |v: serde_json::Value| v.as_str().unwrap_or("autre").to_owned();
    match c {
        OpCategory::Income(k) => format!(
            "revenu:{}",
            kind(serde_json::to_value(k).unwrap_or_default())
        ),
        OpCategory::Expense(k) => format!(
            "depense:{}",
            kind(serde_json::to_value(k).unwrap_or_default())
        ),
        OpCategory::Savings => "epargne".into(),
        OpCategory::Internal => "interne".into(),
        OpCategory::Unknown => "inconnu".into(),
    }
}

/// Inverse of [`category_key`].
pub fn parse_category_key(key: &str) -> Option<OpCategory> {
    let quoted = |s: &str| serde_json::Value::String(s.to_owned());
    match key.split_once(':') {
        Some(("revenu", k)) => serde_json::from_value::<IncomeKind>(quoted(k))
            .ok()
            .map(OpCategory::Income),
        Some(("depense", k)) => serde_json::from_value::<ExpenseKind>(quoted(k))
            .ok()
            .map(OpCategory::Expense),
        _ => match key {
            "epargne" => Some(OpCategory::Savings),
            "interne" => Some(OpCategory::Internal),
            "inconnu" => Some(OpCategory::Unknown),
            _ => None,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    #[serde(rename = "tout")]
    All,
    Credits,
    Debits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    DateDesc,
    DateAsc,
    #[serde(rename = "montant_asc")]
    AmountAsc,
    #[serde(rename = "montant_desc")]
    AmountDesc,
}

/// Filters of the page. Everything is optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// Selected accounts (empty = all those in scope).
    pub accounts: Vec<i64>,
    /// Selected category keys (empty = all).
    pub categories: Vec<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    /// Bounds on the absolute value, in cents.
    pub min_cents: Option<Cents>,
    pub max_cents: Option<Cents>,
    /// Search in the label, the counterparty and the note (accent-insensitive).
    pub text: String,
    pub direction: Direction,
    /// Also shows transfers between one's accounts.
    pub include_internal: bool,
    /// Only transactions without a recognized category.
    pub uncategorized: bool,
    /// Only transactions carrying all these tags.
    pub tags: Vec<String>,
    /// Only the expenses marked exceptional.
    pub exceptional: bool,
    pub sort: Sort,
    pub offset: usize,
    /// Number of rows returned (default 200).
    pub limit: Option<usize>,
    /// Starts at the first month the history fully covers: for averages.
    pub full_months: bool,
    /// Current day (set by the backend): its month is not over, so it doesn't
    /// count in the averages.
    #[serde(skip)]
    pub today: Option<NaiveDate>,
    /// Who earns what (set by the backend, never sent by the screens).
    #[serde(skip)]
    pub attribution: Option<Attribution>,
}

/// Key of the money that household members put into the accounts (« apports
/// du foyer »): a partner's transfer to the joint account, for instance. It is
/// neither income nor spending.
pub const CONTRIBUTION_KEY: &str = "apport";

/// Who earns what, so that income is counted for the person who earns it and
/// not for the account it lands on.
///
/// - A salary paid into a joint account counts in full for its earner when
///   only some people are selected (not half for each holder).
/// - Unclassified money received whose label names a household member
///   (« VIREMENT DE LEA ») is a contribution, not income.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attribution {
    /// Household members and the normalized words that name them in a label
    /// (first name, employers read on their payslips).
    pub people: Vec<Earner>,
    /// Selected people (empty = the whole household).
    pub scope: HashSet<i64>,
    /// Accounts held by a single household member (never a joint account).
    pub sole_owner: HashMap<i64, i64>,
    /// Incomes the user gave to someone by hand: (account, [`income_key`]) → person.
    pub assigned: HashMap<(i64, String), i64>,
    /// Accounts several members fund, and the split of each month. Only used
    /// when some people are selected (the whole household needs no split).
    pub joint: HashMap<i64, JointAccount>,
    /// Transfers between a member and a joint account ([`Flow::key`]) → person.
    pub joint_from: HashMap<FlowKey, i64>,
}

/// What identifies a transaction in both shapes (stored row, [`Operation`]).
pub type FlowKey = (i64, NaiveDate, Cents, String);

/// The fields of a transaction that say whose money it is.
#[derive(Debug, Clone, Copy)]
pub struct Flow<'a> {
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: &'a str,
    pub counterparty: Option<&'a str>,
    pub amount_cents: Cents,
}

impl<'a> From<&'a OperationRow> for Flow<'a> {
    fn from(r: &'a OperationRow) -> Self {
        Flow {
            account_id: r.account_id,
            date: r.date,
            label: &r.label,
            counterparty: r.counterparty.as_deref(),
            amount_cents: r.amount_cents,
        }
    }
}

impl<'a> From<&'a Operation> for Flow<'a> {
    fn from(o: &'a Operation) -> Self {
        Flow {
            account_id: o.account_id,
            date: o.date,
            label: &o.label,
            counterparty: o.counterparty.as_deref(),
            amount_cents: o.amount_cents,
        }
    }
}

impl Flow<'_> {
    /// Label followed by the counterparty.
    pub fn text(&self) -> String {
        match self.counterparty {
            Some(c) => format!("{} {c}", self.label),
            None => self.label.to_owned(),
        }
    }

    pub fn key(&self) -> FlowKey {
        (
            self.account_id,
            self.date,
            self.amount_cents,
            self.text().trim().to_owned(),
        )
    }
}

/// An income label without what changes every month (dates, references):
/// « VIR SALAIRE ACME 11/2026 » → « VIR SALAIRE ACME ».
pub fn income_key(label: &str) -> String {
    const MONTHS: [&str; 12] = [
        "JANVIER",
        "FEVRIER",
        "MARS",
        "AVRIL",
        "MAI",
        "JUIN",
        "JUILLET",
        "AOUT",
        "SEPTEMBRE",
        "OCTOBRE",
        "NOVEMBRE",
        "DECEMBRE",
    ];
    normalize(label)
        .split(' ')
        .filter(|w| !w.is_empty() && !w.chars().any(|c| c.is_ascii_digit()) && !MONTHS.contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Earner {
    pub person_id: i64,
    /// Normalized first name (whole word in the label).
    pub name: String,
    /// Normalized employers (contained in the label).
    pub employers: Vec<String>,
}

/// Words too common in a label to name someone.
const NOT_A_NAME: [&str; 8] = ["MOI", "VIR", "CB", "DE", "LA", "LE", "LES", "DES"];

impl Attribution {
    fn has_word(text: &str, word: &str) -> bool {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|w| w == word)
    }

    /// The only household member named in a label (first name), if any.
    pub fn named_in(&self, label: &str) -> Option<i64> {
        let t = normalize(label);
        let mut found = self.people.iter().filter(|p| {
            p.name.chars().count() >= 3
                && !NOT_A_NAME.contains(&p.name.as_str())
                && Self::has_word(&t, &p.name)
        });
        let first = found.next()?;
        found.next().is_none().then_some(first.person_id)
    }

    /// Who earns an income received with this label on this account: the
    /// person named in the label, otherwise the one whose employer it names,
    /// otherwise the sole holder of the account.
    pub fn earner_in(&self, label: &str, account_id: i64) -> Option<i64> {
        self.in_label(label)
            .or_else(|| self.sole_owner.get(&account_id).copied())
    }

    /// The person a label points to, by first name or by employer.
    pub fn in_label(&self, label: &str) -> Option<i64> {
        if let Some(p) = self.named_in(label) {
            return Some(p);
        }
        let t = normalize(label);
        let mut by_employer = self.people.iter().filter(|p| {
            p.employers
                .iter()
                .any(|e| e.chars().count() >= 3 && t.contains(e.as_str()))
        });
        if let Some(first) = by_employer.next()
            && by_employer.next().is_none()
        {
            return Some(first.person_id);
        }
        None
    }

    /// Who sent an unclassified credit: the member named in the label, or
    /// found otherwise on a joint account (planned amount).
    pub fn contributor(&self, f: &Flow) -> Option<i64> {
        self.named_in(&f.text())
            .or_else(|| self.joint_from.get(&f.key()).copied())
    }

    /// Who earns an income: the person chosen by hand, otherwise [`Self::earner_in`].
    pub fn earner_of(&self, f: &Flow) -> Option<i64> {
        let text = f.text();
        if !self.assigned.is_empty()
            && let Some(p) = self.assigned.get(&(f.account_id, income_key(&text)))
        {
            return Some(*p);
        }
        self.earner_in(&text, f.account_id)
    }

    /// Part of a transaction that counts for the selected people. `w`: their
    /// share of the account.
    ///
    /// - income belongs in full to whoever earns it, on any account;
    /// - on a joint account, a transfer from or to a member is theirs: it
    ///   cancels out with the other leg, so the money put in is never counted
    ///   on top of the expenses it pays;
    /// - the rest of a joint account follows what each person puts in that month.
    pub fn weight(&self, f: &Flow, c: &OpCategory, w: f64) -> f64 {
        if self.scope.is_empty() {
            return w;
        }
        let of = |p: i64| if self.scope.contains(&p) { 1.0 } else { 0.0 };
        if matches!(c, OpCategory::Income(_))
            && f.amount_cents > 0
            && let Some(p) = self.earner_of(f)
        {
            return of(p);
        }
        let Some(joint) = self.joint.get(&f.account_id) else {
            return w;
        };
        if matches!(c, OpCategory::Internal | OpCategory::Unknown)
            && let Some(p) = self.joint_from.get(&f.key())
        {
            return of(*p);
        }
        joint.weight(&month_key(f.date), &self.scope)
    }

    /// The selected people fund a joint account with someone else.
    pub fn splits_joint(&self) -> bool {
        self.joint.values().any(|j| {
            j.people.iter().any(|p| self.scope.contains(p))
                && j.people.iter().any(|p| !self.scope.contains(p))
        })
    }

    /// How the joint accounts of the selection are split in a month
    /// (« 2026-11 »), to say it on screen.
    pub fn split_views(&self, month: &str) -> Vec<SplitView> {
        let mut out: Vec<SplitView> = self
            .joint
            .iter()
            .filter(|(_, j)| {
                j.people.iter().any(|p| self.scope.contains(p))
                    && j.people.iter().any(|p| !self.scope.contains(p))
            })
            .filter_map(|(id, j)| {
                Some(SplitView {
                    account_id: *id,
                    month: month.to_owned(),
                    weight: j.weight(month, &self.scope),
                    split: j.split(month)?.clone(),
                })
            })
            .collect();
        out.sort_by_key(|v| v.account_id);
        out
    }

    /// Money received, unclassified, naming a household member: their contribution.
    fn contribution(&self, r: &OperationRow, ps: &[Piece]) -> Option<i64> {
        if r.amount_cents <= 0 || r.category.is_some() || !r.splits.is_empty() {
            return None;
        }
        if !matches!(ps, [(_, OpCategory::Unknown, None)]) {
            return None;
        }
        self.contributor(&Flow::from(r))
    }
}

/// Employer of a payslip as searched in a bank label: normalized, legal form removed
/// (« EXEMPLE SAS » → « EXEMPLE »).
pub fn employer_key(employer: &str) -> String {
    const FORMS: [&str; 9] = [
        "SAS", "SASU", "SARL", "SA", "EURL", "SCI", "SNC", "SE", "GROUPE",
    ];
    normalize(employer)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !FORMS.contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Key of a transaction split across several categories.
pub const SPLIT_KEY: &str = "ventilee";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LedgerOp {
    #[serde(flatten)]
    pub row: OperationRow,
    /// Selected category (manual, rule or detection); "ventilee" if
    /// the transaction is split across several categories.
    pub category_key: String,
    /// Chosen by hand (category or split).
    pub manual: bool,
    /// Parts of a split transaction (empty otherwise), in order.
    pub parts: Vec<LedgerPart>,
    /// Split by a rule (and not by hand).
    pub split_by_rule: bool,
    /// Position, in the list of rules, of the rule that gives the transaction its
    /// category (None: classified by hand, by Thunes, or to classify).
    pub rule_index: Option<usize>,
    /// Refund: money received classified in an expense category, which it
    /// reduces (in full or in part).
    pub refund: bool,
    /// Unclassified money received from this household member: counted as
    /// their contribution (« apport »), not as income.
    pub contribution_from: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LedgerPart {
    pub amount_cents: Cents,
    pub category_key: String,
    pub note: String,
}

/// Total of the transactions with a tag (within the current filters, excluding the tag filter).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TagStat {
    pub tag: String,
    pub count: usize,
    /// Signed sum, transfers between one's accounts excluded.
    pub total_cents: Cents,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    pub first: NaiveDate,
    pub last: NaiveDate,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MonthStat {
    /// "2026-11"
    pub month: String,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    pub savings_cents: Cents,
    /// Money put in by household members (see [`CONTRIBUTION_KEY`]) and the scope
    /// share of transfers between accounts held differently.
    pub co_holders_cents: Cents,
    /// Part of `co_holders_cents` that is the selected people's own money,
    /// coming from an account Thunes does not follow.
    pub from_untracked_cents: Cents,
    /// Expenses by category (key → positive amount).
    pub by_category: BTreeMap<String, Cents>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CategoryStat {
    pub key: String,
    /// Signed sum of the transactions.
    pub total_cents: Cents,
    pub count: usize,
    /// Average per covered month (positive for an expense).
    pub monthly_cents: Cents,
    /// Part of `total_cents` from expenses marked exceptional (positive):
    /// a usual month is `monthly_cents` minus its monthly share.
    pub exceptional_cents: Cents,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CounterpartyStat {
    pub label: String,
    pub total_cents: Cents,
    pub count: usize,
}

/// Coverage of an account's history.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coverage {
    pub account_id: i64,
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub count: usize,
    pub from_bank: usize,
    pub from_import: usize,
    /// Months without any transaction between the first and the last (likely gaps).
    pub gaps: Vec<String>,
    /// Months without transactions that the user marked "sans relevé": no longer flagged.
    pub quiet: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Overview {
    /// The requested page.
    pub operations: Vec<LedgerOp>,
    /// Total number of transactions matching the filters.
    pub total: usize,
    pub income_cents: Cents,
    pub expense_cents: Cents,
    pub savings_cents: Cents,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    pub months: Vec<MonthStat>,
    /// Averages over the complete months only ([`Self::months_counted`]).
    pub avg_income_cents: Cents,
    pub avg_expense_cents: Cents,
    pub months_counted: usize,
    /// No complete month: the averages are the totals to date, no conclusion to
    /// draw from them yet.
    pub in_progress: bool,
    /// What was put aside, per month (whole scope only, set by [`crate::store`]).
    pub saved: Option<crate::finance::Saved>,
    pub categories: Vec<CategoryStat>,
    pub top_counterparties: Vec<CounterpartyStat>,
    pub largest_expenses: Vec<LedgerOp>,
    pub coverage: Vec<Coverage>,
    /// Share of expenses (by amount) without a recognized category.
    pub unknown_share: f64,
    /// Totals per tag, according to the filters (except the tag filter).
    pub tag_stats: Vec<TagStat>,
    /// All tags in scope, most used first (for autocompletion).
    pub all_tags: Vec<String>,
    /// Breakdown per custom category ("perso:7"): these amounts are
    /// also counted in the parent category of `categories`.
    pub subcategories: Vec<CategoryStat>,
    /// Refunds already deducted from expenses (credits classified as expenses), as a positive amount.
    pub refunds_cents: Cents,
    /// Unclassified money received, counted as income for lack of anything better: often
    /// refunds (health insurance, returned purchase, a friend's share) to classify.
    pub unknown_income_cents: Cents,
    /// Number of transactions behind `unknown_income_cents`.
    pub unknown_income_count: usize,
    /// Money put in by household members (« VIREMENT DE LEA » on the joint
    /// account): not income, but it does fund the spending. Not in `income_cents`.
    pub contributions_cents: Cents,
    /// Part of `contributions_cents` sent by a selected person (or anyone, for
    /// the whole household): their own money coming from an account Thunes
    /// does not follow, not something the others brought in.
    pub from_untracked_cents: Cents,
    /// `contributions_cents` plus the scope share of the transfers between accounts
    /// held differently (from one's own account to a joint one, half of it
    /// now belongs to the other holder): what the other people brought in
    /// (positive) or received (negative). Zero for the whole household.
    pub co_holders_cents: Cents,
    pub avg_co_holders_cents: Cents,
    /// Income by earner and category (`None`: not attributed, a joint account's rent for instance).
    pub income_by_person: Vec<PersonIncome>,
    /// Expenses marked exceptional within `expense_cents` (positive) and how many.
    pub exceptional_cents: Cents,
    pub exceptional_count: usize,
    /// Joint accounts whose expenses are counted by what each person puts in
    /// (split of the last month shown), when some people are selected.
    pub joint_splits: Vec<SplitView>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PersonIncome {
    pub person_id: Option<i64>,
    /// Income category key (« revenu:salaire »).
    pub key: String,
    pub income_cents: Cents,
}

impl Overview {
    /// Removes from the gaps the months marked "sans relevé" (same engine as "À faire").
    pub fn with_quiet_months(mut self, quiet: &crate::gaps::QuietMonths) -> Self {
        for c in &mut self.coverage {
            if let Some(q) = quiet.get(&c.account_id) {
                let (gaps, marked): (Vec<String>, Vec<String>) = std::mem::take(&mut c.gaps)
                    .into_iter()
                    .partition(|m| !q.contains(m));
                c.gaps = gaps;
                c.quiet = marked;
            }
        }
        self
    }
}

fn month_key(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

fn months_between(a: NaiveDate, b: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let mut m = NaiveDate::from_ymd_opt(a.year(), a.month(), 1).expect("valid date");
    while m <= b {
        out.push(month_key(m));
        m = m
            .checked_add_months(chrono::Months::new(1))
            .expect("valid date");
    }
    out
}

/// Flows of a transaction: (income, expense, savings), in cents.
fn flows(c: &OpCategory, amount: Cents) -> (Cents, Cents, Cents) {
    match c {
        OpCategory::Internal => (0, 0, 0),
        OpCategory::Savings => (0, 0, -amount),
        OpCategory::Income(_) => (amount, 0, 0),
        OpCategory::Expense(_) => (0, -amount, 0),
        OpCategory::Unknown if amount < 0 => (0, -amount, 0),
        OpCategory::Unknown => (amount, 0, 0),
    }
}

/// Spending per day between two dates (both included), scope share, with the
/// same rules as [`overview`]: transfers between one's accounts excluded,
/// refunds deducted, unclassified debits counted as spending.
pub fn daily_expenses(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    attribution: Option<&Attribution>,
    from: NaiveDate,
    to: NaiveDate,
) -> BTreeMap<NaiveDate, Cents> {
    daily_expenses_where(rows, rules, weights, attribution, from, to, |_| true)
}

/// [`daily_expenses`] restricted to the categories `keep` accepts (the
/// budgeted items of the spending pace, for instance).
pub fn daily_expenses_where(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    attribution: Option<&Attribution>,
    from: NaiveDate,
    to: NaiveDate,
    keep: impl Fn(&OpCategory) -> bool,
) -> BTreeMap<NaiveDate, Cents> {
    let mut out: BTreeMap<NaiveDate, Cents> = BTreeMap::new();
    for (r, ps) in rows.iter().zip(categorize_pieces(rows, rules)) {
        let w = weights.get(&r.account_id).copied().unwrap_or(0.0);
        if w <= 0.0 || r.date < from || r.date > to {
            continue;
        }
        for (a, c) in ps {
            if !keep(&c) {
                continue;
            }
            let w = attribution.map_or(w, |at| at.weight(&Flow::from(r), &c, w));
            let part = if w >= 1.0 {
                a
            } else {
                (a as f64 * w).round() as Cents
            };
            let (_, exp, _) = flows(&c, part);
            if exp != 0 {
                *out.entry(r.date).or_default() += exp;
            }
        }
    }
    out
}

/// Parts of each transaction, categorized: a single part for an
/// ordinary transaction, several for a split transaction (by hand or
/// by a rule with shares). Internal transfers are detected along the way.
pub fn categorize_pieces(rows: &[OperationRow], rules: &[Rule]) -> Vec<Vec<(Cents, OpCategory)>> {
    let ops: Vec<Operation> = rows.iter().map(as_operation).collect();
    let expanded = expand_splits(ops, rules);
    let cats = Categorizer::new(rules).categorize(&expanded);
    let mut out: Vec<Vec<(Cents, OpCategory)>> = Vec::with_capacity(rows.len());
    for (o, c) in expanded.iter().zip(cats) {
        match o.split {
            Some(s) if s.index > 0 => {
                if let Some(last) = out.last_mut() {
                    last.push((o.amount_cents, c));
                }
            }
            _ => out.push(vec![(o.amount_cents, c)]),
        }
    }
    out
}

/// Category of each transaction (the biggest part for a split transaction).
pub fn categorize_all(rows: &[OperationRow], rules: &[Rule]) -> Vec<OpCategory> {
    categorize_pieces(rows, rules)
        .into_iter()
        .map(|p| {
            p.iter()
                .max_by_key(|(a, _)| a.abs())
                .map_or(OpCategory::Unknown, |(_, c)| *c)
        })
        .collect()
}

/// Part of a transaction: amount, category and custom category.
pub type Piece = (Cents, OpCategory, Option<u32>);

/// Key of a part: "perso:7" for a custom category, otherwise that of the category.
fn piece_key(p: &Piece) -> String {
    match p.2 {
        Some(id) => custom_key(id),
        None => category_key(&p.1),
    }
}

/// Like [`categorize_pieces`], with the custom category of each part:
/// the one chosen by hand (transaction or split part), otherwise that of
/// the rule that classifies it. It is kept only if the part does have the
/// parent category (a detected internal transfer wins, for example).
pub fn categorize_pieces_custom(rows: &[OperationRow], rules: &[Rule]) -> Vec<Vec<Piece>> {
    let pieces = categorize_pieces(rows, rules);
    let has_custom = rows
        .iter()
        .any(|r| r.custom.is_some() || r.splits.iter().any(|p| p.custom.is_some()))
        || rules
            .iter()
            .any(|r| r.custom.is_some() || r.shares.iter().any(|s| s.custom.is_some()));
    if !has_custom {
        return pieces
            .into_iter()
            .map(|ps| ps.into_iter().map(|(a, c)| (a, c, None)).collect())
            .collect();
    }
    let cat = Categorizer::new(rules);
    rows.iter()
        .zip(pieces)
        .map(|(r, ps)| {
            let refs: Vec<(OpCategory, Option<u32>)> = if ps.len() > 1 && !r.splits.is_empty() {
                r.splits.iter().map(|p| (p.category, p.custom)).collect()
            } else if let Some(c) = r.category {
                vec![(c, r.custom)]
            } else {
                cat.rule_refs(&as_operation(r)).unwrap_or_default()
            };
            let same = refs.len() == ps.len();
            ps.into_iter()
                .enumerate()
                .map(|(i, (a, c))| {
                    let cu = same
                        .then(|| refs[i])
                        .filter(|(rc, _)| *rc == c)
                        .and_then(|(_, cu)| cu);
                    (a, c, cu)
                })
                .collect()
        })
        .collect()
}

fn pieces_key(pieces: &[Piece]) -> String {
    match pieces {
        [one] => piece_key(one),
        [] => category_key(&OpCategory::Unknown),
        _ => SPLIT_KEY.into(),
    }
}

/// Builds the filtered view.
///
/// `weights`: accounts of the chosen scope (people, asset classes) and
/// the share of each. The list shows whole transactions; totals, averages
/// and categories are counted up to the share (joint account at 50%
/// for one person), like the indicators.
///
/// A split transaction counts part by part: filtering a category shows
/// the transaction, but only the amounts of the parts in that category enter
/// the totals.
pub fn overview(
    rows: &[OperationRow],
    rules: &[Rule],
    weights: &HashMap<i64, f64>,
    f: &Filter,
) -> Overview {
    let allowed: HashSet<i64> = weights
        .iter()
        .filter(|(_, w)| **w > 0.0)
        .map(|(id, _)| *id)
        .collect();
    let at = f.attribution.as_ref();
    let pieces = categorize_pieces_custom(rows, rules);
    let part = |r: &OperationRow, cents: Cents, c: &OpCategory| -> Cents {
        let own = weights.get(&r.account_id).copied().unwrap_or(0.0);
        let w = at.map_or(own, |at| at.weight(&Flow::from(r), c, own));
        if w >= 1.0 {
            cents
        } else {
            (cents as f64 * w).round() as Cents
        }
    };
    // A salary paid into someone else's account is still its earner's income.
    let earned_elsewhere = |r: &OperationRow, ps: &[Piece]| -> bool {
        r.amount_cents > 0
            && weights.contains_key(&r.account_id)
            && at.is_some_and(|at| {
                !at.scope.is_empty()
                    && ps
                        .iter()
                        .any(|(_, c, _)| matches!(c, OpCategory::Income(_)))
                    && at
                        .earner_of(&Flow::from(r))
                        .is_some_and(|p| at.scope.contains(&p))
            })
    };
    // Contributions of household members, by transaction id.
    let contributions: HashMap<i64, i64> = match at {
        Some(at) => rows
            .iter()
            .zip(&pieces)
            .filter_map(|(r, ps)| at.contribution(r, ps).map(|p| (r.id, p)))
            .collect(),
        None => HashMap::new(),
    };
    let is_contribution = |r: &OperationRow, c: &OpCategory, a: Cents| {
        a > 0 && *c == OpCategory::Unknown && contributions.contains_key(&r.id)
    };
    let text = normalize(f.text.trim());
    let wanted: HashSet<&str> = f.categories.iter().map(String::as_str).collect();
    let accounts: HashSet<i64> = f.accounts.iter().copied().collect();
    let wanted_tags: Vec<String> = f
        .tags
        .iter()
        .map(|t| normalize(t))
        .filter(|t| !t.is_empty())
        .collect();

    // Coverage: over the whole history of the scope, independently of the other filters.
    let mut cov: BTreeMap<i64, (NaiveDate, NaiveDate, usize, usize, HashSet<String>)> =
        BTreeMap::new();
    let mut tag_use: HashMap<String, (String, usize)> = HashMap::new();
    for r in rows.iter().filter(|r| allowed.contains(&r.account_id)) {
        let e = cov
            .entry(r.account_id)
            .or_insert((r.date, r.date, 0, 0, HashSet::new()));
        e.0 = e.0.min(r.date);
        e.1 = e.1.max(r.date);
        if r.source == "banque" {
            e.2 += 1;
        } else {
            e.3 += 1;
        }
        e.4.insert(month_key(r.date));
        for t in &r.tags {
            tag_use
                .entry(normalize(t))
                .or_insert_with(|| (t.clone(), 0))
                .1 += 1;
        }
    }
    // Averages start at the first month fully covered, if there is a later one.
    let current = f.today.map(|d| d.with_day(1).unwrap_or(d));
    let full_from = cov
        .values()
        .map(|c| c.0)
        .min()
        .map(crate::finance::categorize::first_full_month)
        .filter(|d| {
            let end = match (f.to, current) {
                (Some(t), Some(c)) => t.min(c.pred_opt().unwrap_or(c)),
                (t, c) => t.or(c).unwrap_or(NaiveDate::MAX),
            };
            *d <= end
        });
    let raised;
    let f = match full_from.filter(|d| f.full_months && f.from.is_none_or(|x| *d > x)) {
        Some(d) => {
            raised = Filter {
                from: Some(d),
                ..f.clone()
            };
            &raised
        }
        None => f,
    };
    let coverage = cov
        .into_iter()
        .map(
            |(account_id, (first, last, from_bank, from_import, months))| Coverage {
                account_id,
                first,
                last,
                count: from_bank + from_import,
                from_bank,
                from_import,
                gaps: crate::gaps::statement_holes(first, last, |m| months.contains(m), None).0,
                quiet: Vec::new(),
            },
        )
        .collect();
    let mut all_tags: Vec<(String, usize)> = tag_use.into_values().collect();
    all_tags.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| normalize(&a.0).cmp(&normalize(&b.0)))
    });

    // Counted parts of a selected transaction: those of the requested categories.
    let counted = |r: &OperationRow, ps: &[Piece]| -> Vec<Piece> {
        ps.iter()
            .filter(|(a, c, cu)| {
                let contribution = is_contribution(r, c, *a);
                let key = if contribution {
                    CONTRIBUTION_KEY.to_owned()
                } else {
                    category_key(c)
                };
                (wanted.is_empty()
                    || wanted.contains(key.as_str())
                    || cu.is_some_and(|id| wanted.contains(custom_key(id).as_str())))
                    && (!f.uncategorized || (*c == OpCategory::Unknown && !contribution))
                    && (f.include_internal
                        || *c != OpCategory::Internal
                        || wanted.contains("interne"))
            })
            .copied()
            .collect()
    };

    let base: Vec<(&OperationRow, &Vec<Piece>)> = rows
        .iter()
        .zip(&pieces)
        .filter(|(r, ps)| {
            (allowed.contains(&r.account_id) || earned_elsewhere(r, ps))
                && (accounts.is_empty() || accounts.contains(&r.account_id))
                && !counted(r, ps).is_empty()
                && f.from.is_none_or(|d| r.date >= d)
                && f.to.is_none_or(|d| r.date <= d)
                && (!f.exceptional || r.exceptional)
                && f.min_cents.is_none_or(|m| r.amount_cents.abs() >= m)
                && f.max_cents.is_none_or(|m| r.amount_cents.abs() <= m)
                && match f.direction {
                    Direction::All => true,
                    Direction::Credits => r.amount_cents > 0,
                    Direction::Debits => r.amount_cents < 0,
                }
                && (text.is_empty()
                    || normalize(&r.label).contains(&text)
                    || r.counterparty
                        .as_deref()
                        .is_some_and(|c| normalize(c).contains(&text))
                    || normalize(&r.note).contains(&text)
                    || r.splits.iter().any(|p| normalize(&p.note).contains(&text))
                    || r.tags.iter().any(|t| normalize(t).contains(&text)))
        })
        .collect();

    // Totals per tag, before the tag filter: the list of
    // tags is also used to choose the one to filter.
    let mut by_tag: HashMap<String, TagStat> = HashMap::new();
    for (r, ps) in &base {
        if r.tags.is_empty() {
            continue;
        }
        let (mut inc, mut exp, mut tot) = (0, 0, 0);
        for (a, c, _) in counted(r, ps) {
            if is_contribution(r, &c, a) {
                tot += part(r, a, &c);
                continue;
            }
            let (i, e, _) = flows(&c, part(r, a, &c));
            inc += i;
            exp += e;
            if c != OpCategory::Internal {
                tot += part(r, a, &c);
            }
        }
        for t in &r.tags {
            let s = by_tag.entry(normalize(t)).or_insert_with(|| TagStat {
                tag: t.clone(),
                count: 0,
                total_cents: 0,
                income_cents: 0,
                expense_cents: 0,
                first: r.date,
                last: r.date,
            });
            s.count += 1;
            s.total_cents += tot;
            s.income_cents += inc;
            s.expense_cents += exp;
            s.first = s.first.min(r.date);
            s.last = s.last.max(r.date);
        }
    }
    let mut tag_stats: Vec<TagStat> = by_tag.into_values().collect();
    tag_stats.sort_by(|a, b| {
        b.expense_cents
            .cmp(&a.expense_cents)
            .then(b.count.cmp(&a.count))
            .then_with(|| a.tag.cmp(&b.tag))
    });

    let mut selected: Vec<(&OperationRow, &Vec<Piece>)> = base
        .into_iter()
        .filter(|(r, _)| {
            wanted_tags
                .iter()
                .all(|w| r.tags.iter().any(|t| normalize(t) == *w))
        })
        .collect();

    let mut o = Overview {
        coverage,
        tag_stats,
        all_tags: all_tags.into_iter().map(|(t, _)| t).collect(),
        ..Default::default()
    };
    o.total = selected.len();
    let mut months: BTreeMap<String, MonthStat> = BTreeMap::new();
    let mut by_cat: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut by_custom: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut by_cat_exceptional: HashMap<String, Cents> = HashMap::new();
    let mut by_cp: HashMap<String, (Cents, usize)> = HashMap::new();
    let mut unknown_expense: Cents = 0;
    let mut by_person: BTreeMap<(Option<i64>, String), Cents> = BTreeMap::new();
    for (r, ps) in &selected {
        if r.exceptional && r.amount_cents < 0 {
            o.exceptional_count += 1;
        }
        let mut cp_amount: Cents = 0;
        let mut unknown_income = false;
        for (a, c, cu) in counted(r, ps) {
            if is_contribution(r, &c, a) {
                let v = part(r, a, &c);
                o.contributions_cents += v;
                o.co_holders_cents += v;
                let from = contributions.get(&r.id).copied();
                let own = at.is_some_and(|at| {
                    at.scope.is_empty() || from.is_some_and(|p| at.scope.contains(&p))
                });
                let m = months
                    .entry(month_key(r.date))
                    .or_insert_with(|| MonthStat {
                        month: month_key(r.date),
                        ..Default::default()
                    });
                m.co_holders_cents += v;
                if own {
                    o.from_untracked_cents += v;
                    m.from_untracked_cents += v;
                }
                let e = by_cat.entry(CONTRIBUTION_KEY.to_owned()).or_default();
                e.0 += v;
                e.1 += 1;
                continue;
            }
            let (inc, exp, sav) = flows(&c, part(r, a, &c));
            // Income given to its earner on a shared account: the balance still
            // moves by the account share, the gap goes between co-holders
            // (half of Léa's salary on the joint account is Robin's money,
            // without being his income). Not on an account split by what each
            // person puts in: there, the salary is what its earner put in.
            if a > 0
                && matches!(c, OpCategory::Income(_))
                && !at
                    .is_some_and(|at| !at.scope.is_empty() && at.joint.contains_key(&r.account_id))
            {
                let w = weights.get(&r.account_id).copied().unwrap_or(0.0);
                let share = if w >= 1.0 {
                    a
                } else {
                    (a as f64 * w).round() as Cents
                };
                let gap = share - inc;
                if gap != 0 {
                    o.co_holders_cents += gap;
                    months
                        .entry(month_key(r.date))
                        .or_insert_with(|| MonthStat {
                            month: month_key(r.date),
                            ..Default::default()
                        })
                        .co_holders_cents += gap;
                }
            }
            if inc > 0 && !matches!(c, OpCategory::Unknown) {
                let who = at.and_then(|at| at.earner_of(&Flow::from(*r)));
                *by_person.entry((who, category_key(&c))).or_default() += inc;
            }
            o.income_cents += inc;
            o.expense_cents += exp;
            o.savings_cents += sav;
            if matches!(c, OpCategory::Unknown) {
                unknown_expense += exp;
                if inc > 0 {
                    o.unknown_income_cents += inc;
                    unknown_income = true;
                }
            }
            if matches!(c, OpCategory::Expense(_)) && exp < 0 {
                o.refunds_cents -= exp;
            }
            let m = months
                .entry(month_key(r.date))
                .or_insert_with(|| MonthStat {
                    month: month_key(r.date),
                    ..Default::default()
                });
            m.income_cents += inc;
            m.expense_cents += exp;
            m.savings_cents += sav;
            let key = category_key(&c);
            if exp != 0 {
                *m.by_category.entry(key.clone()).or_default() += exp;
            }
            if r.exceptional && exp != 0 {
                o.exceptional_cents += exp;
                *by_cat_exceptional.entry(key.clone()).or_default() += exp;
            }
            let e = by_cat.entry(key).or_default();
            e.0 += part(r, a, &c);
            e.1 += 1;
            if let Some(id) = cu {
                let e = by_custom.entry(custom_key(id)).or_default();
                e.0 += part(r, a, &c);
                e.1 += 1;
            }
            if a < 0 && !matches!(c, OpCategory::Internal) {
                cp_amount += part(r, a, &c);
            }
        }
        if unknown_income {
            o.unknown_income_count += 1;
        }
        if cp_amount != 0 {
            let name = r
                .counterparty
                .clone()
                .filter(|c| !c.trim().is_empty())
                .map(|c| normalize(&c))
                .unwrap_or_else(|| label_stem(&r.label));
            if !name.is_empty() {
                let e = by_cp.entry(name).or_default();
                e.0 += cp_amount;
                e.1 += 1;
            }
        }
    }
    o.first = selected.iter().map(|(r, _)| r.date).min();
    o.last = selected.iter().map(|(r, _)| r.date).max();
    if let (Some(at), Some(d)) = (at, o.last) {
        o.joint_splits = at.split_views(&month_key(d));
    }
    // Months without transactions shown at zero so the charts don't lie.
    if let (Some(a), Some(b)) = (o.first, o.last) {
        for m in months_between(a, b) {
            months.entry(m.clone()).or_insert_with(|| MonthStat {
                month: m,
                ..Default::default()
            });
        }
    }
    // Transfers between accounts held differently (scope share): only when the
    // list is not narrowed to some categories, accounts, text or tags.
    let plain = wanted.is_empty()
        && accounts.is_empty()
        && text.is_empty()
        && wanted_tags.is_empty()
        && !f.uncategorized
        && !f.exceptional
        && f.min_cents.is_none()
        && f.max_cents.is_none()
        && f.direction == Direction::All;
    // Only a shared account makes them count: otherwise both legs cancel out
    // (or one is missing, the transfer coming from an untracked account).
    let partial =
        weights.values().any(|w| *w > 0.0 && *w < 1.0) || at.is_some_and(Attribution::splits_joint);
    if plain && partial {
        let mut by_month: BTreeMap<String, f64> = BTreeMap::new();
        for (r, ps) in rows.iter().zip(&pieces) {
            if !allowed.contains(&r.account_id)
                || f.from.is_some_and(|d| r.date < d)
                || f.to.is_some_and(|d| r.date > d)
            {
                continue;
            }
            let w = weights.get(&r.account_id).copied().unwrap_or(0.0);
            for (a, c, _) in ps {
                if *c == OpCategory::Internal {
                    let w = at.map_or(w, |at| at.weight(&Flow::from(r), c, w));
                    *by_month.entry(month_key(r.date)).or_default() += *a as f64 * w;
                }
            }
        }
        let total: f64 = by_month.values().sum();
        // Rounding of the shares: not a flow.
        if total.abs() >= 100.0 {
            o.co_holders_cents += total.round() as Cents;
            for (m, v) in by_month {
                months
                    .entry(m.clone())
                    .or_insert_with(|| MonthStat {
                        month: m,
                        ..Default::default()
                    })
                    .co_holders_cents += v.round() as Cents;
            }
        }
    }
    o.income_by_person = by_person
        .into_iter()
        .filter(|(_, v)| *v != 0)
        .map(|((person_id, key), income_cents)| PersonIncome {
            person_id,
            key,
            income_cents,
        })
        .collect();
    // The month in progress and a month the history only partly covers don't count.
    let counted_month = |m: &MonthStat| {
        current.is_none_or(|c| m.month < month_key(c))
            && full_from.is_none_or(|d| m.month >= month_key(d))
    };
    let complete: Vec<&MonthStat> = months.values().filter(|m| counted_month(m)).collect();
    o.months_counted = complete.len();
    o.in_progress = complete.is_empty() && !months.is_empty();
    let n = if complete.is_empty() {
        1
    } else {
        complete.len() as i64
    };
    let average = |get: fn(&MonthStat) -> Cents, total: Cents| -> Cents {
        if complete.is_empty() {
            return total;
        }
        (complete.iter().map(|m| get(m)).sum::<Cents>() as f64 / n as f64).round() as Cents
    };
    o.avg_co_holders_cents = average(|m| m.co_holders_cents, o.co_holders_cents);
    o.avg_income_cents = average(|m| m.income_cents, o.income_cents);
    o.avg_expense_cents = average(|m| m.expense_cents, o.expense_cents);
    drop(complete);
    o.months = months.into_values().collect();
    o.unknown_share = if o.expense_cents > 0 {
        unknown_expense as f64 / o.expense_cents as f64
    } else {
        0.0
    };

    // By category, the totals cover every month shown: so does their average.
    let n = if o.months_counted > 0 {
        o.months.len().max(1) as i64
    } else {
        n
    };
    let mut categories: Vec<CategoryStat> = by_cat
        .into_iter()
        .map(|(key, (total, count))| CategoryStat {
            exceptional_cents: by_cat_exceptional.get(&key).copied().unwrap_or(0),
            key,
            total_cents: total,
            count,
            monthly_cents: -total / n,
        })
        .collect();
    categories.sort_by_key(|c| (c.total_cents, c.key.clone()));
    o.categories = categories;
    let mut subs: Vec<CategoryStat> = by_custom
        .into_iter()
        .map(|(key, (total, count))| CategoryStat {
            key,
            total_cents: total,
            count,
            monthly_cents: -total / n,
            exceptional_cents: 0,
        })
        .collect();
    subs.sort_by_key(|c| (c.total_cents, c.key.clone()));
    o.subcategories = subs;
    let mut cps: Vec<CounterpartyStat> = by_cp
        .into_iter()
        .map(|(label, (total, count))| CounterpartyStat {
            label,
            total_cents: total,
            count,
        })
        .collect();
    cps.sort_by_key(|c| (c.total_cents, c.label.clone()));
    cps.truncate(10);
    o.top_counterparties = cps;

    let cat = Categorizer::new(rules);
    let to_op = |(r, ps): &(&OperationRow, &Vec<Piece>)| {
        let mut op = ledger_op(r, ps, &cat);
        op.contribution_from = contributions.get(&r.id).copied();
        op
    };
    let mut largest: Vec<&(&OperationRow, &Vec<Piece>)> = selected
        .iter()
        .filter(|(r, ps)| {
            r.amount_cents < 0
                && ps
                    .iter()
                    .any(|(_, c, _)| !matches!(c, OpCategory::Internal | OpCategory::Savings))
        })
        .collect();
    largest.sort_by_key(|(r, _)| r.amount_cents);
    o.largest_expenses = largest.into_iter().take(5).map(to_op).collect();

    match f.sort {
        Sort::DateDesc => {
            selected.sort_by(|a, b| b.0.date.cmp(&a.0.date).then(b.0.id.cmp(&a.0.id)))
        }
        Sort::DateAsc => selected.sort_by(|a, b| a.0.date.cmp(&b.0.date).then(a.0.id.cmp(&b.0.id))),
        Sort::AmountAsc => selected.sort_by_key(|(r, _)| (r.amount_cents, r.id)),
        Sort::AmountDesc => {
            selected.sort_by_key(|(r, _)| (std::cmp::Reverse(r.amount_cents), r.id))
        }
    }
    let limit = f.limit.unwrap_or(200).min(5_000);
    o.operations = selected
        .iter()
        .skip(f.offset)
        .take(limit)
        .map(to_op)
        .collect();
    o
}

fn ledger_op(r: &OperationRow, ps: &[Piece], cat: &Categorizer) -> LedgerOp {
    let manual = r.category.is_some() || !r.splits.is_empty();
    // The rule only counts if its category is indeed the selected one (a
    // detected transfer between one's accounts wins, for example).
    let rule_index = if manual {
        None
    } else {
        cat.rule_index(&as_operation(r))
            .filter(|(_, c)| ps.len() > 1 || ps.first().is_some_and(|p| p.1 == *c))
            .map(|(i, _)| i)
    };
    let parts: Vec<LedgerPart> = if ps.len() > 1 {
        ps.iter()
            .enumerate()
            .map(|(i, p)| LedgerPart {
                amount_cents: p.0,
                category_key: piece_key(p),
                note: r.splits.get(i).map(|p| p.note.clone()).unwrap_or_default(),
            })
            .collect()
    } else {
        vec![]
    };
    LedgerOp {
        row: r.clone(),
        category_key: pieces_key(ps),
        manual,
        rule_index,
        split_by_rule: ps.len() > 1 && r.splits.is_empty(),
        refund: ps
            .iter()
            .any(|(a, c, _)| *a > 0 && matches!(c, OpCategory::Expense(_))),
        parts,
        contribution_from: None,
    }
}

/// Transaction affected by a rule, for the preview.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleSample {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub label: String,
    pub counterparty: Option<String>,
    pub amount_cents: Cents,
    /// Current category and category once the rule is saved.
    pub before_key: String,
    pub after_key: String,
    /// Classified by hand: the rule doesn't change it (unless "reclasser aussi").
    pub manual: bool,
}

/// Preview of a rule before saving it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RulePreview {
    /// Transactions whose label and conditions match.
    pub matched: usize,
    /// Of which the category will change.
    pub changed: usize,
    /// Of which classified by hand (keep their category).
    pub manual: usize,
    /// Of which taken by another, more specific rule.
    pub other_rule: usize,
    /// Signed sum of the transactions found.
    pub total_cents: Cents,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
    /// Most recent first (at most `SAMPLES`).
    pub samples: Vec<RuleSample>,
}

const SAMPLES: usize = 50;

/// List of rules after adding (`index` = None) or replacing `rule`.
/// A rule with the same target already present is replaced (no duplicate).
pub fn with_rule(rules: &[Rule], index: Option<usize>, rule: &Rule) -> Vec<Rule> {
    let mut out: Vec<Rule> = rules
        .iter()
        .enumerate()
        .filter(|(i, r)| Some(*i) != index && !r.same_target(rule))
        .map(|(_, r)| r.clone())
        .collect();
    match index {
        Some(i) if i <= out.len() => out.insert(i, rule.clone()),
        _ => out.push(rule.clone()),
    }
    out
}

pub(crate) fn as_operation(r: &OperationRow) -> Operation {
    Operation {
        account_id: r.account_id,
        date: r.date,
        label: r.label.clone(),
        counterparty: r.counterparty.clone(),
        amount_cents: r.amount_cents,
        category: r.category,
        splits: r.splits.clone(),
        split: None,
        exceptional: r.exceptional,
    }
}

/// Identifiers of the hand-classified transactions that the rule would target.
pub fn manual_ids_matching(rows: &[OperationRow], rule: &Rule) -> Vec<i64> {
    rows.iter()
        .filter(|r| {
            (r.category.is_some() || !r.splits.is_empty()) && rule_matches(rule, &as_operation(r))
        })
        .map(|r| r.id)
        .collect()
}

/// What the rule `rule` would change (new, or in place of the one at index `index`).
/// `reclassify`: hand-classified transactions also go back to the rule.
pub fn rule_preview(
    rows: &[OperationRow],
    rules: &[Rule],
    index: Option<usize>,
    rule: &Rule,
    reclassify: bool,
) -> RulePreview {
    let before: Vec<String> = categorize_pieces_custom(rows, rules)
        .iter()
        .map(|p| pieces_key(p))
        .collect();
    let next = with_rule(rules, index, rule);
    let after_rows: Vec<OperationRow>;
    let rows_after: &[OperationRow] = if reclassify {
        after_rows = rows
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if rule_matches(rule, &as_operation(&r)) {
                    r.category = None;
                    r.splits.clear();
                }
                r
            })
            .collect();
        &after_rows
    } else {
        rows
    };
    let after: Vec<String> = categorize_pieces_custom(rows_after, &next)
        .iter()
        .map(|p| pieces_key(p))
        .collect();
    let target = if rule.shares.is_empty() {
        piece_key(&(0, rule.category, rule.custom))
    } else {
        SPLIT_KEY.to_owned()
    };
    let mut p = RulePreview::default();
    let mut idx: Vec<usize> = (0..rows.len())
        .filter(|&i| rule_matches(rule, &as_operation(&rows[i])))
        .collect();
    idx.sort_by(|&a, &b| {
        rows[b]
            .date
            .cmp(&rows[a].date)
            .then(rows[b].id.cmp(&rows[a].id))
    });
    for &i in &idx {
        let r = &rows[i];
        let manual = (r.category.is_some() || !r.splits.is_empty()) && !reclassify;
        p.matched += 1;
        p.total_cents += r.amount_cents;
        p.first = Some(p.first.map_or(r.date, |d| d.min(r.date)));
        p.last = Some(p.last.map_or(r.date, |d| d.max(r.date)));
        if before[i] != after[i] {
            p.changed += 1;
        }
        if manual {
            p.manual += 1;
        } else if after[i] != target && after[i] != category_key(&OpCategory::Internal) {
            p.other_rule += 1;
        }
        if p.samples.len() < SAMPLES {
            p.samples.push(RuleSample {
                id: r.id,
                account_id: r.account_id,
                date: r.date,
                label: r.label.clone(),
                counterparty: r.counterparty.clone(),
                amount_cents: r.amount_cents,
                before_key: before[i].clone(),
                after_key: after[i].clone(),
                manual,
            });
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn row(id: i64, account_id: i64, date: &str, label: &str, amount: Cents) -> OperationRow {
        OperationRow {
            id,
            account_id,
            date: d(date),
            value_date: None,
            label: label.into(),
            counterparty: None,
            amount_cents: amount,
            source: "banque".into(),
            category: None,
            custom: None,
            note: String::new(),
            splits: vec![],
            tags: vec![],
            native: None,
            exceptional: false,
        }
    }

    fn rows() -> Vec<OperationRow> {
        vec![
            row(1, 1, "2026-09-28", "VIR SALAIRE ACME", 300000),
            row(2, 1, "2026-10-02", "PRLV LOYER", -90000),
            row(3, 1, "2026-10-03", "CB CARREFOUR", -12050),
            row(4, 1, "2026-10-05", "VIR VERS LIVRET", -50000),
            row(5, 2, "2026-10-05", "VIR DEPUIS COURANT", 50000),
            row(6, 1, "2026-12-01", "CB TRUC INCONNU", -2000),
            row(7, 3, "2026-12-01", "CB AUTRE PERSONNE", -999),
        ]
    }

    /// Robin (1) and Léa (2). Account 1: Robin's own; 2: joint, 50/50.
    fn couple(scope: &[i64]) -> (Vec<OperationRow>, HashMap<i64, f64>, Filter) {
        let rows = vec![
            row(1, 1, "2026-10-01", "VIR SEPA ACME SALAIRE", 3_000_00),
            // Léa's salary, paid into the joint account.
            row(2, 2, "2026-10-01", "VIR SEPA GLOBEX SALAIRE", 2_500_00),
            // Robin → joint (both legs tracked: internal).
            row(3, 1, "2026-10-03", "VIR VERS COMPTE JOINT", -1_000_00),
            row(4, 2, "2026-10-03", "VIREMENT DE ROBIN", 1_000_00),
            // Léa's own account is not tracked: her transfer is a contribution.
            row(5, 2, "2026-10-04", "VIREMENT DE LEA", 800_00),
            row(6, 2, "2026-10-10", "CB CARREFOUR", -1_200_00),
        ];
        let weights: HashMap<i64, f64> = if scope.is_empty() {
            [(1, 1.0), (2, 1.0)].into()
        } else if scope == [1] {
            [(1, 1.0), (2, 0.5)].into()
        } else {
            [(2, 0.5)].into()
        };
        let at = Attribution {
            people: vec![
                Earner {
                    person_id: 1,
                    name: "ROBIN".into(),
                    employers: vec!["ACME".into()],
                },
                Earner {
                    person_id: 2,
                    name: "LEA".into(),
                    employers: vec!["GLOBEX".into()],
                },
            ],
            scope: scope.iter().copied().collect(),
            sole_owner: [(1, 1)].into(),
            ..Default::default()
        };
        let f = Filter {
            limit: Some(0),
            attribution: Some(at),
            ..Default::default()
        };
        (rows, weights, f)
    }

    #[test]
    fn income_counts_for_whoever_earns_it() {
        // Robin only: his salary in full, nothing of Léa's salary on the joint account.
        let (rows, w, f) = couple(&[1]);
        let o = overview(&rows, &[], &w, &f);
        assert_eq!(o.income_cents, 3_000_00);
        // Léa's transfer is a contribution, not income.
        assert_eq!(o.contributions_cents, 400_00);
        assert_eq!(o.unknown_income_cents, 0);
        // Robin sent 1 000 € to the joint account, half of which is now Léa's;
        // she put in 800 €, half of which is Robin's: −500 + 400 = −100;
        // and half of her salary, paid into the joint account, is his money
        // without being his income: +1 250.
        assert_eq!(o.co_holders_cents, 1_150_00);
        assert_eq!(o.from_untracked_cents, 0);
        // His savings are what his share of the accounts gained: his account
        // +2 000, half of the joint one +1 550.
        assert_eq!(
            o.income_cents + o.co_holders_cents - o.expense_cents,
            3_550_00
        );
        assert_eq!(
            o.income_by_person,
            vec![PersonIncome {
                person_id: Some(1),
                key: "revenu:salaire".into(),
                income_cents: 3_000_00
            }]
        );
        // Léa only: her salary in full, not Robin's.
        let (rows, w, f) = couple(&[2]);
        let o = overview(&rows, &[], &w, &f);
        assert_eq!(o.income_cents, 2_500_00);
        // Her own transfer, from her untracked account: half of it on the joint.
        assert_eq!(o.from_untracked_cents, 400_00);
        // Her share of the joint account gained 1 550 €.
        assert_eq!(
            o.income_cents + o.co_holders_cents - o.expense_cents,
            1_550_00
        );
        // The whole household: both salaries, attributed; the contribution apart.
        let (rows, w, f) = couple(&[]);
        let o = overview(&rows, &[], &w, &f);
        assert_eq!(o.income_cents, 5_500_00);
        assert_eq!(o.contributions_cents, 800_00);
        assert_eq!(o.co_holders_cents, 800_00);
        assert_eq!(o.from_untracked_cents, 800_00);
        let by: Vec<(Option<i64>, Cents)> = o
            .income_by_person
            .iter()
            .map(|x| (x.person_id, x.income_cents))
            .collect();
        assert_eq!(by, vec![(Some(1), 3_000_00), (Some(2), 2_500_00)]);
        // Filtering on the contributions shows Léa's transfer, flagged.
        let mut f2 = f.clone();
        f2.categories = vec![CONTRIBUTION_KEY.into()];
        f2.limit = None;
        let o = overview(&rows, &[], &w, &f2);
        assert_eq!(o.total, 1);
        assert_eq!(o.operations[0].contribution_from, Some(2));
        // Not « à classer » any more.
        let mut f3 = f.clone();
        f3.uncategorized = true;
        assert_eq!(overview(&rows, &[], &w, &f3).total, 0);
    }

    #[test]
    fn without_attribution_nothing_changes() {
        let (rows, w, mut f) = couple(&[1]);
        f.attribution = None;
        let o = overview(&rows, &[], &w, &f);
        // Half of Léa's salary and of her transfer: the old behaviour.
        assert_eq!(o.income_cents, 3_000_00 + 1_250_00 + 400_00);
        assert_eq!(o.contributions_cents, 0);
    }

    #[test]
    fn employer_keys() {
        assert_eq!(employer_key("Exemple SAS"), "EXEMPLE");
        assert_eq!(employer_key("Société Générale"), "SOCIETE GENERALE");
    }

    #[test]
    fn keys_roundtrip() {
        for c in [
            OpCategory::Expense(ExpenseKind::Groceries),
            OpCategory::Income(IncomeKind::Salary),
            OpCategory::Savings,
            OpCategory::Internal,
            OpCategory::Unknown,
        ] {
            assert_eq!(parse_category_key(&category_key(&c)), Some(c));
        }
        assert_eq!(
            category_key(&OpCategory::Expense(ExpenseKind::Mortgage)),
            "depense:credit_immo"
        );
        assert_eq!(parse_category_key("depense:nimporte"), None);
    }

    #[test]
    fn each_operation_names_the_rule_that_classes_it() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let groceries = OpCategory::Expense(ExpenseKind::Groceries);
        let mut rs = rows();
        rs[2].category = None;
        rs.push(OperationRow {
            category: Some(OpCategory::Expense(ExpenseKind::Leisure)),
            ..row(8, 1, "2026-12-02", "CB CARREFOUR CITY", -500)
        });
        let rules = vec![
            Rule::contains("LOYER", OpCategory::Expense(ExpenseKind::Housing)),
            Rule::contains("CARREFOUR", groceries),
            // Transfers between one's accounts win over this rule.
            Rule::contains("LIVRET", groceries),
        ];
        let f = Filter {
            include_internal: true,
            ..Default::default()
        };
        let r = overview(&rs, &rules, &allowed, &f);
        let idx = |id| {
            r.operations
                .iter()
                .find(|o| o.row.id == id)
                .unwrap()
                .rule_index
        };
        assert_eq!(idx(2), Some(0));
        assert_eq!(idx(3), Some(1));
        assert_eq!(idx(8), None, "classée à la main");
        assert_eq!(idx(1), None, "classée par Thunes");
        assert_eq!(idx(4), None, "internal transfer detected");
    }

    #[test]
    fn quiet_months_leave_the_gaps() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rows(), &[], &allowed, &Filter::default());
        let before = all.coverage[0].gaps.clone();
        assert_eq!(before, ["2026-11"]);
        let quiet: crate::gaps::QuietMonths =
            [(all.coverage[0].account_id, ["2026-11".to_string()].into())].into();
        let after = all.with_quiet_months(&quiet);
        assert!(after.coverage[0].gaps.is_empty());
        assert_eq!(after.coverage[0].quiet, ["2026-11"]);
    }

    #[test]
    fn stats_filters_and_pages() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rows(), &[], &allowed, &Filter::default());
        // The transfer between accounts 1 and 2 is neutral and hidden; account 3 is out of scope.
        assert_eq!(all.total, 4);
        assert_eq!(all.income_cents, 300000);
        assert_eq!(all.expense_cents, 90000 + 12050 + 2000);
        assert_eq!(
            all.months
                .iter()
                .map(|m| m.month.as_str())
                .collect::<Vec<_>>(),
            ["2026-09", "2026-10", "2026-11", "2026-12"]
        );
        // The history starts mid-September: averages begin in October.
        assert_eq!(all.months_counted, 3);
        assert_eq!(all.avg_expense_cents, 34_683);
        assert_eq!(all.coverage.len(), 2);
        assert_eq!(all.coverage[0].gaps, ["2026-11"]);
        assert_eq!(all.largest_expenses[0].row.id, 2);
        assert!((all.unknown_share - 2000.0 / 104050.0).abs() < 1e-9);

        let f = Filter {
            include_internal: true,
            ..Default::default()
        };
        assert_eq!(overview(&rows(), &[], &allowed, &f).total, 6);

        let f = Filter {
            text: "carréfour".into(),
            ..Default::default()
        };
        let r = overview(&rows(), &[], &allowed, &f);
        assert_eq!(r.total, 1);
        assert_eq!(r.operations[0].category_key, "depense:alimentation");

        let f = Filter {
            categories: vec!["inconnu".into()],
            ..Default::default()
        };
        assert_eq!(overview(&rows(), &[], &allowed, &f).operations[0].row.id, 6);

        let f = Filter {
            min_cents: Some(50000),
            direction: Direction::Debits,
            ..Default::default()
        };
        assert_eq!(overview(&rows(), &[], &allowed, &f).total, 1);

        let f = Filter {
            from: Some(d("2026-10-01")),
            to: Some(d("2026-10-31")),
            sort: Sort::AmountAsc,
            limit: Some(1),
            offset: 1,
            ..Default::default()
        };
        let r = overview(&rows(), &[], &allowed, &f);
        assert_eq!((r.total, r.operations[0].row.id), (2, 3));
    }

    #[test]
    fn refunds_reduce_expenses_and_unknown_credits_are_flagged() {
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let mut rs = rows();
        rs.push(row(8, 1, "2026-10-10", "CB RESTO LE PETIT", -6000));
        // A friend pays back their share: unclassified, it counts as income and is flagged.
        rs.push(row(9, 1, "2026-10-11", "VIR M DUPONT", 3000));
        // Refund from the health insurer: recognized as Health, it reduces expenses.
        rs.push(row(
            10,
            1,
            "2026-10-12",
            "VIR MUTUELLE GENERALE PRESTATIONS",
            1500,
        ));
        let r = overview(&rs, &[], &allowed, &Filter::default());
        assert_eq!(r.unknown_income_cents, 3000);
        assert_eq!(r.unknown_income_count, 1);
        assert_eq!(r.refunds_cents, 1500);
        assert_eq!(r.income_cents, 300000 + 3000);
        assert_eq!(r.expense_cents, 90000 + 12050 + 2000 + 6000 - 1500);
        let health_refund = r.operations.iter().find(|o| o.row.id == 10).unwrap();
        assert_eq!(health_refund.category_key, "depense:sante");
        assert!(health_refund.refund);

        // Classified by hand as Restaurants: it leaves income and reduces the expense.
        rs[8].category = Some(OpCategory::Expense(ExpenseKind::Restaurants));
        let r = overview(&rs, &[], &allowed, &Filter::default());
        assert_eq!(r.unknown_income_cents, 0);
        assert_eq!(r.refunds_cents, 4500);
        assert_eq!(r.income_cents, 300000);
        assert_eq!(r.expense_cents, 90000 + 12050 + 2000 + 6000 - 1500 - 3000);
        assert!(r.operations.iter().find(|o| o.row.id == 9).unwrap().refund);
        // A health insurance premium (debit) remains an insurance.
        rs.push(row(11, 1, "2026-10-13", "PRLV MUTUELLE GENERALE", -4000));
        let r = overview(&rs, &[], &allowed, &Filter::default());
        let premium = r.operations.iter().find(|o| o.row.id == 11).unwrap();
        assert_eq!(premium.category_key, "depense:assurances");
        assert!(!premium.refund);
    }

    #[test]
    fn custom_categories_show_under_their_parent() {
        use crate::finance::split::{RuleShare, SplitPart};
        let children = OpCategory::Expense(ExpenseKind::Children);
        let groceries = OpCategory::Expense(ExpenseKind::Groceries);
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let mut rs = rows();
        rs.push(row(8, 1, "2026-10-10", "PRLV CANTINE", -8000));
        rs.push(row(9, 1, "2026-10-11", "CB GOUTER", -1000));
        rs.push(row(10, 1, "2026-10-12", "CB LECLERC", -6000));
        rs[7].category = Some(children);
        rs[7].custom = Some(1);
        rs[9].splits = vec![
            SplitPart {
                amount_cents: -4000,
                category: groceries,
                custom: None,
                note: String::new(),
            },
            SplitPart {
                amount_cents: -2000,
                category: children,
                custom: Some(1),
                note: String::new(),
            },
        ];
        let rules = vec![
            Rule {
                custom: Some(1),
                ..Rule::contains("GOUTER", children)
            },
            // Rule with shares: 50% in "Cantine", the rest in Groceries.
            Rule {
                shares: vec![RuleShare {
                    category: children,
                    custom: Some(1),
                    percent: Some(50.0),
                    amount_cents: None,
                }],
                ..Rule::contains("CARREFOUR", groceries)
            },
        ];
        let r = overview(&rs, &rules, &allowed, &Filter::default());
        let key = |id| r.operations.iter().find(|o| o.row.id == id).unwrap();
        assert_eq!(key(8).category_key, "perso:1");
        assert_eq!(key(9).category_key, "perso:1");
        assert_eq!(key(10).parts[1].category_key, "perso:1");
        assert_eq!(key(3).parts[0].category_key, "perso:1");
        // Totals per category stay at the parent level, the breakdown apart.
        let children_total = r
            .categories
            .iter()
            .find(|c| c.key == "depense:enfants")
            .unwrap()
            .total_cents;
        assert_eq!(children_total, -8000 - 1000 - 2000 - 6025);
        assert_eq!(r.subcategories[0].key, "perso:1");
        assert_eq!(r.subcategories[0].total_cents, children_total);
        // Filter the custom category or its parent.
        for k in ["perso:1", "depense:enfants"] {
            let f = Filter {
                categories: vec![k.into()],
                ..Default::default()
            };
            let r = overview(&rs, &rules, &allowed, &f);
            assert_eq!(r.total, 4, "{k}");
            assert_eq!(r.expense_cents, -children_total, "{k}");
        }
        // Preview of a rule towards the custom category.
        let p = rule_preview(
            &rs,
            &[],
            None,
            &Rule {
                custom: Some(1),
                ..Rule::contains("GOUTER", children)
            },
            false,
        );
        assert_eq!(p.samples[0].after_key, "perso:1");
    }

    #[test]
    fn manual_category_wins() {
        let mut rs = rows();
        rs[5].category = Some(OpCategory::Expense(ExpenseKind::Leisure));
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let r = overview(
            &rs,
            &[],
            &allowed,
            &Filter {
                categories: vec!["depense:loisirs".into()],
                ..Default::default()
            },
        );
        assert_eq!(r.total, 1);
        assert!(r.operations[0].manual);
        assert_eq!(r.unknown_share, 0.0);
    }

    #[test]
    fn split_operations_count_part_by_part_and_tags_total() {
        use crate::finance::split::{RuleShare, SplitPart};
        let groceries = OpCategory::Expense(ExpenseKind::Groceries);
        let leisure = OpCategory::Expense(ExpenseKind::Leisure);
        let mut rs = rows();
        // CB CARREFOUR €120.50: €100 of groceries, €20.50 of leisure, tagged "Vacances".
        rs[2].splits = vec![
            SplitPart {
                amount_cents: -10000,
                category: groceries,
                custom: None,
                note: String::new(),
            },
            SplitPart {
                amount_cents: -2050,
                category: leisure,
                custom: None,
                note: "jeu de plage".into(),
            },
        ];
        rs[2].tags = vec!["Vacances".into()];
        rs[5].tags = vec!["vacances".into(), "Pro".into()];
        let allowed: HashMap<i64, f64> = [(1, 1.0), (2, 1.0)].into();
        let all = overview(&rs, &[], &allowed, &Filter::default());
        let op = all.operations.iter().find(|o| o.row.id == 3).unwrap();
        assert_eq!(
            (op.category_key.as_str(), op.manual, op.split_by_rule),
            (SPLIT_KEY, true, false)
        );
        assert_eq!(op.parts[1].note, "jeu de plage");
        assert_eq!(all.expense_cents, 90000 + 12050 + 2000);
        assert_eq!(
            all.categories
                .iter()
                .find(|c| c.key == "depense:loisirs")
                .unwrap()
                .total_cents,
            -2050
        );
        // Filtering a category shows the transaction, but only counts its part.
        let f = Filter {
            categories: vec!["depense:loisirs".into()],
            ..Default::default()
        };
        let r = overview(&rs, &[], &allowed, &f);
        assert_eq!((r.total, r.expense_cents), (1, 2050));
        // Tags: spellings merged, total and filter.
        assert_eq!(
            all.all_tags,
            vec!["Vacances".to_string(), "Pro".to_string()]
        );
        let v = all.tag_stats.iter().find(|t| t.tag == "Vacances").unwrap();
        assert_eq!(
            (v.count, v.expense_cents, v.total_cents),
            (2, 14050, -14050)
        );
        let f = Filter {
            tags: vec!["VACANCES".into(), "pro".into()],
            ..Default::default()
        };
        let r = overview(&rs, &[], &allowed, &f);
        assert_eq!((r.total, r.operations[0].row.id), (1, 6));
        assert_eq!(r.tag_stats.len(), 2, "totals ignore the tag filter");
        let f = Filter {
            text: "plage".into(),
            ..Default::default()
        };
        assert_eq!(overview(&rs, &[], &allowed, &f).total, 1);

        // Rule with shares: 25% leisure, the rest groceries.
        let mut rule = Rule::contains("CB TRUC", groceries);
        rule.shares = vec![RuleShare {
            category: leisure,
            custom: None,
            percent: Some(25.0),
            amount_cents: None,
        }];
        let r = overview(
            &rows(),
            std::slice::from_ref(&rule),
            &allowed,
            &Filter::default(),
        );
        let op = r.operations.iter().find(|o| o.row.id == 6).unwrap();
        assert!(op.split_by_rule && !op.manual);
        assert_eq!(
            op.parts.iter().map(|p| p.amount_cents).collect::<Vec<_>>(),
            vec![-500, -1500]
        );
        let p = rule_preview(&rows(), &[], None, &rule, false);
        assert_eq!(
            (p.matched, p.other_rule, p.samples[0].after_key.as_str()),
            (1, 0, SPLIT_KEY)
        );
    }

    #[test]
    fn rule_preview_counts_changes_and_manual_ops() {
        use crate::finance::categorize::MatchKind;
        let mut rs = rows();
        rs[2].category = Some(OpCategory::Expense(ExpenseKind::Leisure)); // CB CARREFOUR by hand
        rs.push(row(8, 1, "2026-11-03", "CB CARREFOUR MARKET", -3000));
        rs.push(row(9, 1, "2026-11-04", "CB MARCHE CARREFOUR", -1000));
        let r = Rule {
            kind: MatchKind::StartsWith,
            ..Rule::contains("cb carrefour", OpCategory::Expense(ExpenseKind::Groceries))
        };
        let p = rule_preview(&rs, &[], None, &r, false);
        assert_eq!(p.matched, 2);
        assert_eq!(p.manual, 1);
        assert_eq!(p.samples[0].id, 8);
        assert_eq!(p.samples[0].after_key, "depense:alimentation");
        assert_eq!(p.total_cents, -15050);
        let p = rule_preview(&rs, &[], None, &r, true);
        assert_eq!(p.manual, 0);
        assert_eq!(manual_ids_matching(&rs, &r), vec![3]);
        // Replacement: no duplicate with the same target.
        let rules = with_rule(
            &[r.clone()],
            None,
            &Rule {
                category: OpCategory::Savings,
                ..r.clone()
            },
        );
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].category, OpCategory::Savings);
    }
}
