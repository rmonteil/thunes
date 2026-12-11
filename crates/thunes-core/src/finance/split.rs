//! Splitting a transaction across several categories.
//!
//! Two sources, a single mechanism:
//! - the split entered by hand on a transaction (shares in euros, the sum
//!   equals exactly the transaction amount);
//! - a rule's split ("Carrefour: 30 % Home, the rest in Groceries"),
//!   applied to every transaction the rule matches.
//!
//! [`expand_splits`] replaces each split transaction with its shares, each
//! with its own category: budget, expenses, joint account, passive income and
//! forecasts thus read the shares without knowing anything about the split.

use serde::{Deserialize, Serialize};

use super::categorize::{Categorizer, OpCategory, Operation, Rule};
use crate::error::{Error, Result};
use crate::model::Cents;

/// Maximum number of shares of a transaction (beyond that, it's an input error).
pub const MAX_PARTS: usize = 20;

/// One share of a split transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitPart {
    /// Signed amount, with the same sign as the transaction.
    pub amount_cents: Cents,
    pub category: OpCategory,
    /// Custom category filed under `category`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Share carved out by a rule: a percentage or a fixed amount.
/// The rest of the transaction goes to the rule's main category.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleShare {
    pub category: OpCategory,
    /// Custom category filed under `category`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<u32>,
    /// Percentage of the amount (0 to 100, 0 excluded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    /// Fixed amount in cents, positive (the sign follows the transaction).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_cents: Option<Cents>,
}

/// Marker of a share produced by [`expand_splits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitInfo {
    /// Index of the share (0 = first).
    pub index: u16,
    /// Total amount of the original transaction.
    pub total_cents: Cents,
}

/// Checks an entered split: at least two non-zero shares, with the sign of
/// the transaction, whose sum equals exactly the amount.
pub fn validate_parts(total: Cents, parts: &[SplitPart]) -> Result<()> {
    let bad = |m: String| Err(Error::Invalid(m));
    if parts.len() < 2 {
        return bad("une ventilation compte au moins deux parts".into());
    }
    if parts.len() > MAX_PARTS {
        return bad(format!("{MAX_PARTS} parts au maximum"));
    }
    if total == 0 {
        return bad("une opération à 0 € ne se ventile pas".into());
    }
    if parts.iter().any(|p| p.amount_cents == 0) {
        return bad("chaque part doit avoir un montant".into());
    }
    if parts
        .iter()
        .any(|p| p.amount_cents.signum() != total.signum())
    {
        let direction = if total < 0 {
            "des sorties"
        } else {
            "des entrées"
        };
        return bad(format!(
            "toutes les parts sont {direction}, comme l'opération"
        ));
    }
    let sum: Cents = parts.iter().map(|p| p.amount_cents).sum();
    if sum != total {
        return bad(format!(
            "les parts font {} € au lieu de {} € : il reste {} € à répartir",
            euros(sum),
            euros(total),
            euros(total - sum)
        ));
    }
    Ok(())
}

fn euros(c: Cents) -> String {
    let s = format!("{:.2}", c.abs() as f64 / 100.0).replace('.', ",");
    if c < 0 { format!("-{s}") } else { s }
}

/// Checks a rule's shares.
pub fn validate_shares(shares: &[RuleShare]) -> Result<()> {
    let bad = |m: &str| Err(Error::Invalid(m.into()));
    if shares.len() > MAX_PARTS {
        return bad("trop de parts dans la règle");
    }
    let mut percent = 0.0;
    for s in shares {
        match (s.percent, s.amount_cents) {
            (Some(p), None) if p > 0.0 && p <= 100.0 => percent += p,
            (None, Some(a)) if a > 0 => {}
            (Some(_), None) => return bad("un pourcentage de part est compris entre 0 et 100"),
            (None, Some(_)) => return bad("un montant de part est positif"),
            _ => return bad("chaque part a soit un pourcentage, soit un montant"),
        }
    }
    if percent > 100.0 + 1e-9 {
        return bad("les pourcentages des parts dépassent 100 %");
    }
    Ok(())
}

/// Shares of a transaction of amount `total` according to a rule: first the
/// fixed amounts, then the percentages, and the rest in `rest`.
/// Zero shares are omitted; the sum always equals `total`.
pub fn share_amounts(
    total: Cents,
    shares: &[RuleShare],
    rest: OpCategory,
) -> Vec<(Cents, OpCategory)> {
    share_amounts_custom(total, shares, (rest, None))
        .into_iter()
        .map(|(a, c, _)| (a, c))
        .collect()
}

/// Like [`share_amounts`], with the custom category of each share
/// (two shares are merged only if they have the same custom category).
pub fn share_amounts_custom(
    total: Cents,
    shares: &[RuleShare],
    rest: (OpCategory, Option<u32>),
) -> Vec<(Cents, OpCategory, Option<u32>)> {
    type Ref = (OpCategory, Option<u32>);
    let sign = total.signum();
    let abs = total.abs();
    let mut left = abs;
    let mut out: Vec<(Cents, Ref)> = Vec::new();
    let push = |a: Cents, c: Ref, out: &mut Vec<(Cents, Ref)>| {
        if a == 0 {
            return;
        }
        match out.iter_mut().find(|(_, oc)| *oc == c) {
            Some(e) => e.0 += a,
            None => out.push((a, c)),
        }
    };
    for s in shares.iter().filter(|s| s.amount_cents.is_some()) {
        let a = s.amount_cents.unwrap_or(0).clamp(0, left);
        left -= a;
        push(a, (s.category, s.custom), &mut out);
    }
    let base = left;
    for s in shares.iter().filter(|s| s.amount_cents.is_none()) {
        let a = ((base as f64) * s.percent.unwrap_or(0.0) / 100.0).round() as Cents;
        let a = a.clamp(0, left);
        left -= a;
        push(a, (s.category, s.custom), &mut out);
    }
    push(left, rest, &mut out);
    out.into_iter()
        .map(|(a, (c, cu))| (a * sign, c, cu))
        .collect()
}

/// Replaces each split transaction (by hand, or by a rule with shares)
/// with its shares, each with its category set.
///
/// A category chosen by hand wins over a rule's split, as it does over the
/// rule's category.
pub fn expand_splits(ops: Vec<Operation>, rules: &[Rule]) -> Vec<Operation> {
    let with_shares = rules.iter().any(|r| !r.shares.is_empty());
    let cat = with_shares.then(|| Categorizer::new(rules));
    let mut out = Vec::with_capacity(ops.len());
    for mut o in ops {
        let parts: Vec<(Cents, OpCategory)> = if !o.splits.is_empty() {
            std::mem::take(&mut o.splits)
                .into_iter()
                .map(|p| (p.amount_cents, p.category))
                .collect()
        } else if let (Some(c), None) = (&cat, o.category) {
            c.rule_split(&o).unwrap_or_default()
        } else {
            vec![]
        };
        if parts.len() < 2 {
            out.push(o);
            continue;
        }
        let total = o.amount_cents;
        for (i, (amount, category)) in parts.into_iter().enumerate() {
            out.push(Operation {
                amount_cents: amount,
                category: Some(category),
                split: Some(SplitInfo {
                    index: i as u16,
                    total_cents: total,
                }),
                ..o.clone()
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::categorize::MatchKind;
    use crate::finance::profile::ExpenseKind;
    use chrono::NaiveDate;

    const GROCERIES: OpCategory = OpCategory::Expense(ExpenseKind::Groceries);
    const HOUSING: OpCategory = OpCategory::Expense(ExpenseKind::Housing);
    const LEISURE: OpCategory = OpCategory::Expense(ExpenseKind::Leisure);

    fn part(a: Cents, c: OpCategory) -> SplitPart {
        SplitPart {
            amount_cents: a,
            category: c,
            custom: None,
            note: String::new(),
        }
    }

    fn op(label: &str, amount: Cents) -> Operation {
        Operation {
            account_id: 1,
            date: NaiveDate::from_ymd_opt(2026, 11, 3).unwrap(),
            label: label.into(),
            counterparty: None,
            amount_cents: amount,
            category: None,
            splits: vec![],
            split: None,
        }
    }

    #[test]
    fn parts_must_add_up() {
        assert!(validate_parts(-5000, &[part(-3000, GROCERIES), part(-2000, HOUSING)]).is_ok());
        let e = validate_parts(-5000, &[part(-3000, GROCERIES), part(-1000, HOUSING)])
            .unwrap_err()
            .to_string();
        assert!(e.contains("il reste -10,00 €"), "{e}");
        assert!(validate_parts(-5000, &[part(-5000, GROCERIES)]).is_err());
        assert!(validate_parts(-5000, &[part(-6000, GROCERIES), part(1000, HOUSING)]).is_err());
        assert!(validate_parts(-5000, &[part(-5000, GROCERIES), part(0, HOUSING)]).is_err());
    }

    #[test]
    fn rule_shares_cover_the_whole_amount() {
        // 30 % home, the rest groceries, on €100.01: nothing is lost to rounding.
        let shares = [RuleShare {
            category: HOUSING,
            custom: None,
            percent: Some(30.0),
            amount_cents: None,
        }];
        let v = share_amounts(-10001, &shares, GROCERIES);
        assert_eq!(v, vec![(-3000, HOUSING), (-7001, GROCERIES)]);
        // Fixed amount first, percentage on the rest.
        let shares = [
            RuleShare {
                category: LEISURE,
                custom: None,
                percent: None,
                amount_cents: Some(1000),
            },
            RuleShare {
                category: HOUSING,
                custom: None,
                percent: Some(50.0),
                amount_cents: None,
            },
        ];
        assert_eq!(
            share_amounts(-5000, &shares, GROCERIES),
            vec![(-1000, LEISURE), (-2000, HOUSING), (-2000, GROCERIES)]
        );
        // Fixed amount larger than the transaction: capped, no negative share.
        let shares = [RuleShare {
            category: LEISURE,
            custom: None,
            percent: None,
            amount_cents: Some(9000),
        }];
        assert_eq!(
            share_amounts(-5000, &shares, GROCERIES),
            vec![(-5000, LEISURE)]
        );
        assert!(
            validate_shares(&[RuleShare {
                category: LEISURE,
                custom: None,
                percent: Some(120.0),
                amount_cents: None
            }])
            .is_err()
        );
        assert!(
            validate_shares(&[RuleShare {
                category: LEISURE,
                custom: None,
                percent: Some(10.0),
                amount_cents: Some(3)
            }])
            .is_err()
        );
    }

    #[test]
    fn expands_manual_and_rule_splits() {
        let mut rule = Rule::contains("CARREFOUR", GROCERIES);
        rule.kind = MatchKind::Contains;
        rule.shares = vec![RuleShare {
            category: HOUSING,
            custom: None,
            percent: Some(25.0),
            amount_cents: None,
        }];
        let mut manual = op("FNAC", -5000);
        manual.splits = vec![part(-3000, LEISURE), part(-2000, HOUSING)];
        let mut forced = op("CARREFOUR MARKET", -2000);
        forced.category = Some(LEISURE);
        let ops = vec![
            op("CARREFOUR MARKET", -8000),
            manual,
            forced,
            op("SNCF", -4000),
        ];
        let out = expand_splits(ops, &[rule]);
        let v: Vec<(&str, Cents, Option<OpCategory>, Option<u16>)> = out
            .iter()
            .map(|o| {
                (
                    o.label.as_str(),
                    o.amount_cents,
                    o.category,
                    o.split.map(|s| s.index),
                )
            })
            .collect();
        assert_eq!(
            v,
            vec![
                ("CARREFOUR MARKET", -2000, Some(HOUSING), Some(0)),
                ("CARREFOUR MARKET", -6000, Some(GROCERIES), Some(1)),
                ("FNAC", -3000, Some(LEISURE), Some(0)),
                ("FNAC", -2000, Some(HOUSING), Some(1)),
                // Category chosen by hand: the rule does not split.
                ("CARREFOUR MARKET", -2000, Some(LEISURE), None),
                ("SNCF", -4000, None, None),
            ]
        );
        assert_eq!(out[0].split.unwrap().total_cents, -8000);
    }
}
