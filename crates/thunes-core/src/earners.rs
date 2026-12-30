//! Who earned what in a month, income by income, and how Thunes knows it:
//! what the person checks (and corrects) when a figure filtered on them looks
//! like the whole household's.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::finance::categorize::OpCategory;
use crate::ledger::{Attribution, Flow, category_key, income_key};
use crate::model::Cents;
use crate::store::OperationRow;

/// Setting that keeps the earners chosen by hand.
pub const SETTINGS_KEY: &str = "income.earners";

/// « This income is earned by this person », chosen by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assigned {
    pub account_id: i64,
    /// [`income_key`] of the label.
    pub key: String,
    pub person_id: i64,
}

/// How the earner was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Chosen by hand.
    Chosen,
    /// First name or employer in the label.
    Label,
    /// Only holder of the account.
    Holder,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Source {
    pub account_id: i64,
    /// Label of the latest transaction, given back to choose the earner.
    pub label: String,
    pub category_key: String,
    pub amount_cents: Cents,
    pub person_id: Option<i64>,
    pub how: How,
}

/// An account in one person's name that also receives another member's money:
/// probably a joint account whose holders were never entered.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MaybeJoint {
    pub account_id: i64,
    pub holder_id: i64,
    pub others: Vec<i64>,
}

/// Income of the household between two dates, one line per account and label,
/// largest first.
pub fn sources(
    rows: &[OperationRow],
    pieces: &[Vec<(Cents, OpCategory)>],
    at: &Attribution,
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<Source> {
    let mut found: HashMap<(i64, String, String), Source> = HashMap::new();
    for (r, ps) in rows.iter().zip(pieces) {
        if r.amount_cents <= 0 || r.date < from || r.date > to {
            continue;
        }
        let flow = Flow::from(r);
        for (a, c) in ps {
            if *a <= 0 || !matches!(c, OpCategory::Income(_)) {
                continue;
            }
            let text = flow.text();
            let key = income_key(&text);
            let category = category_key(c);
            let person_id = at.earner_of(&flow);
            let how = if at.assigned.contains_key(&(r.account_id, key.clone())) {
                How::Chosen
            } else if person_id.is_none() {
                How::Unknown
            } else if at.in_label(&text).is_some() {
                How::Label
            } else {
                How::Holder
            };
            found
                .entry((r.account_id, key, category.clone()))
                .or_insert_with(|| Source {
                    account_id: r.account_id,
                    label: text.trim().to_owned(),
                    category_key: category,
                    amount_cents: 0,
                    person_id,
                    how,
                })
                .amount_cents += a;
        }
    }
    let mut out: Vec<Source> = found.into_values().collect();
    out.sort_by(|a, b| {
        b.amount_cents
            .cmp(&a.amount_cents)
            .then_with(|| a.label.cmp(&b.label))
            .then(a.account_id.cmp(&b.account_id))
    });
    out
}

/// Accounts in one person's name that received someone else's income between
/// two dates (a simple transfer from a partner says nothing).
pub fn maybe_joint(
    rows: &[OperationRow],
    pieces: &[Vec<(Cents, OpCategory)>],
    at: &Attribution,
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<MaybeJoint> {
    let mut found: BTreeMap<i64, (i64, BTreeSet<i64>)> = BTreeMap::new();
    for (r, ps) in rows.iter().zip(pieces) {
        let Some(holder) = at.sole_owner.get(&r.account_id) else {
            continue;
        };
        if r.amount_cents <= 0 || r.date < from || r.date > to {
            continue;
        }
        let who = match ps[..] {
            [(_, OpCategory::Income(_))] => at.earner_of(&Flow::from(r)),
            _ => None,
        };
        if let Some(p) = who.filter(|p| p != holder) {
            found
                .entry(r.account_id)
                .or_insert((*holder, BTreeSet::new()))
                .1
                .insert(p);
        }
    }
    found
        .into_iter()
        .map(|(account_id, (holder_id, others))| MaybeJoint {
            account_id,
            holder_id,
            others: others.into_iter().collect(),
        })
        .collect()
}
