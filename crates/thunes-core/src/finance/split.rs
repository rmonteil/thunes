//! Ventilation d'une opération sur plusieurs catégories.
//!
//! Deux sources, une seule mécanique :
//! - la ventilation saisie à la main sur une opération (parts en euros, la
//!   somme vaut exactement le montant de l'opération) ;
//! - la ventilation d'une règle (« Carrefour : 30 % Maison, le reste en
//!   Alimentation »), appliquée à chaque opération que la règle trouve.
//!
//! [`expand_splits`] remplace chaque opération ventilée par ses parts, chacune
//! avec sa catégorie : budget, dépenses, compte commun, revenus passifs et
//! prévisions lisent ainsi les parts sans rien savoir de la ventilation.

use serde::{Deserialize, Serialize};

use super::categorize::{Categorizer, OpCategory, Operation, Rule};
use crate::error::{Error, Result};
use crate::model::Cents;

/// Nombre maximum de parts d'une opération (au-delà, c'est une erreur de saisie).
pub const MAX_PARTS: usize = 20;

/// Une part d'une opération ventilée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitPart {
    /// Montant signé, du même signe que l'opération.
    pub amount_cents: Cents,
    pub category: OpCategory,
    /// Catégorie personnalisée rangée sous `category`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Part découpée par une règle : un pourcentage ou un montant fixe.
/// Le reste de l'opération va dans la catégorie principale de la règle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleShare {
    pub category: OpCategory,
    /// Catégorie personnalisée rangée sous `category`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<u32>,
    /// Pourcentage du montant (0 à 100, exclus 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    /// Montant fixe en centimes, positif (le signe suit l'opération).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_cents: Option<Cents>,
}

/// Repère d'une part produite par [`expand_splits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitInfo {
    /// Rang de la part (0 = première).
    pub index: u16,
    /// Montant total de l'opération d'origine.
    pub total_cents: Cents,
}

/// Vérifie une ventilation saisie : au moins deux parts, non nulles, du signe
/// de l'opération, dont la somme vaut exactement le montant.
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
        let sens = if total < 0 {
            "des sorties"
        } else {
            "des entrées"
        };
        return bad(format!("toutes les parts sont {sens}, comme l'opération"));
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

/// Vérifie les parts d'une règle.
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

/// Parts d'une opération de montant `total` selon une règle : d'abord les
/// montants fixes, puis les pourcentages, et le reste dans `rest`.
/// Les parts nulles sont omises ; la somme vaut toujours `total`.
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

/// Comme [`share_amounts`], avec la catégorie personnalisée de chaque part
/// (deux parts ne fusionnent que si elles ont la même catégorie personnalisée).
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

/// Remplace chaque opération ventilée (à la main, ou par une règle à parts)
/// par ses parts, chacune avec sa catégorie fixée.
///
/// Une catégorie choisie à la main l'emporte sur la ventilation d'une règle,
/// comme sur sa catégorie.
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

    const ALIM: OpCategory = OpCategory::Depense(ExpenseKind::Alimentation);
    const MAISON: OpCategory = OpCategory::Depense(ExpenseKind::Logement);
    const LOISIRS: OpCategory = OpCategory::Depense(ExpenseKind::Loisirs);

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
        assert!(validate_parts(-5000, &[part(-3000, ALIM), part(-2000, MAISON)]).is_ok());
        let e = validate_parts(-5000, &[part(-3000, ALIM), part(-1000, MAISON)])
            .unwrap_err()
            .to_string();
        assert!(e.contains("il reste -10,00 €"), "{e}");
        assert!(validate_parts(-5000, &[part(-5000, ALIM)]).is_err());
        assert!(validate_parts(-5000, &[part(-6000, ALIM), part(1000, MAISON)]).is_err());
        assert!(validate_parts(-5000, &[part(-5000, ALIM), part(0, MAISON)]).is_err());
    }

    #[test]
    fn rule_shares_cover_the_whole_amount() {
        // 30 % maison, le reste alimentation, sur 100,01 € : rien ne se perd à l'arrondi.
        let shares = [RuleShare {
            category: MAISON,
            custom: None,
            percent: Some(30.0),
            amount_cents: None,
        }];
        let v = share_amounts(-10001, &shares, ALIM);
        assert_eq!(v, vec![(-3000, MAISON), (-7001, ALIM)]);
        // Montant fixe d'abord, pourcentage sur le reste.
        let shares = [
            RuleShare {
                category: LOISIRS,
                custom: None,
                percent: None,
                amount_cents: Some(1000),
            },
            RuleShare {
                category: MAISON,
                custom: None,
                percent: Some(50.0),
                amount_cents: None,
            },
        ];
        assert_eq!(
            share_amounts(-5000, &shares, ALIM),
            vec![(-1000, LOISIRS), (-2000, MAISON), (-2000, ALIM)]
        );
        // Montant fixe plus grand que l'opération : plafonné, pas de part négative.
        let shares = [RuleShare {
            category: LOISIRS,
            custom: None,
            percent: None,
            amount_cents: Some(9000),
        }];
        assert_eq!(share_amounts(-5000, &shares, ALIM), vec![(-5000, LOISIRS)]);
        assert!(
            validate_shares(&[RuleShare {
                category: LOISIRS,
                custom: None,
                percent: Some(120.0),
                amount_cents: None
            }])
            .is_err()
        );
        assert!(
            validate_shares(&[RuleShare {
                category: LOISIRS,
                custom: None,
                percent: Some(10.0),
                amount_cents: Some(3)
            }])
            .is_err()
        );
    }

    #[test]
    fn expands_manual_and_rule_splits() {
        let mut rule = Rule::contains("CARREFOUR", ALIM);
        rule.kind = MatchKind::Contient;
        rule.shares = vec![RuleShare {
            category: MAISON,
            custom: None,
            percent: Some(25.0),
            amount_cents: None,
        }];
        let mut manual = op("FNAC", -5000);
        manual.splits = vec![part(-3000, LOISIRS), part(-2000, MAISON)];
        let mut forced = op("CARREFOUR MARKET", -2000);
        forced.category = Some(LOISIRS);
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
                ("CARREFOUR MARKET", -2000, Some(MAISON), Some(0)),
                ("CARREFOUR MARKET", -6000, Some(ALIM), Some(1)),
                ("FNAC", -3000, Some(LOISIRS), Some(0)),
                ("FNAC", -2000, Some(MAISON), Some(1)),
                // Catégorie choisie à la main : la règle ne ventile pas.
                ("CARREFOUR MARKET", -2000, Some(LOISIRS), None),
                ("SNCF", -4000, None, None),
            ]
        );
        assert_eq!(out[0].split.unwrap().total_cents, -8000);
    }
}
