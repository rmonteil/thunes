//! Income tax: progressive scale, quotient familial (with its cap),
//! décote and marginal bracket.
//!
//! Used to quantify advice (PER contribution, invested intéressement, crypto
//! progressive-scale option). If the tax notice is entered, its figures take
//! precedence; otherwise it's an estimate from salaries, flagged as such.

use serde::{Deserialize, Serialize};

use crate::model::Cents;

// The yearly figures (scale, allowances, quotient familial cap, décote)
// live in `crate::rules`, by income year.
use crate::rules;

/// Flat 10% allowance for professional expenses on a person's salaries,
/// between the floor and the cap of the income year.
pub fn salary_allowance(net_taxable_cents: Cents, income_year: i32) -> Cents {
    let r = rules::income_tax(income_year);
    (net_taxable_cents.max(0) / 10).clamp(r.pro_allowance_floor_cents, r.pro_allowance_cap_cents)
}

/// Net taxable income (after the 10% allowance) from a person's salaries.
pub fn taxable_from_salaries(net_taxable_cents: Cents, income_year: i32) -> Cents {
    if net_taxable_cents <= 0 {
        return 0;
    }
    let allowance = salary_allowance(net_taxable_cents, income_year);
    (net_taxable_cents - allowance).max(0)
}

/// Net taxable income from the household's pensions, after the 10% allowance:
/// floor per retiree, cap shared by the whole tax household.
pub fn taxable_from_pensions(pensions_cents: &[Cents], income_year: i32) -> Cents {
    let cap = rules::pension_cap(income_year, false);
    taxable_from_pensions_capped(pensions_cents, income_year, cap)
}

/// Same, with the household's own cap (`rules::pension_cap`).
pub fn taxable_from_pensions_capped(
    pensions_cents: &[Cents],
    income_year: i32,
    cap_cents: Cents,
) -> Cents {
    let r = rules::income_tax(income_year);
    let total: Cents = pensions_cents.iter().map(|p| (*p).max(0)).sum();
    let allowance: Cents = pensions_cents
        .iter()
        .filter(|p| **p > 0)
        .map(|p| (p / 10).max(r.pension_allowance_floor_cents.min(*p)))
        .sum::<Cents>()
        .min(cap_cents);
    (total - allowance).max(0)
}

/// Progressive-scale tax for a number of parts, without cap or décote, and
/// rate of the bracket reached.
fn gross(taxable_cents: Cents, parts: f64, income_year: i32) -> (f64, f64) {
    let parts = parts.max(1.0);
    let per_part = taxable_cents.max(0) as f64 / parts;
    let mut tax = 0.0;
    let mut lower = 0.0;
    let mut marginal = 0.0;
    for (upper, rate) in rules::income_tax(income_year).brackets {
        let upper = upper as f64;
        if per_part > lower {
            tax += (per_part.min(upper) - lower) * rate;
            marginal = rate;
        }
        lower = upper;
    }
    (tax * parts, marginal)
}

/// Why a household has half-parts that don't come from its children: each
/// reason has its own cap (CGI art. 197, I-2; service-public.gouv.fr F2702).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraPart {
    /// Living alone after raising a child alone for five years (box L).
    RaisedAlone,
    /// Disability card, pension of at least 40 %, or veteran.
    DisabledOrVeteran,
}

/// Tax household: number of parts, couple taxed jointly, single parent (box T).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Household {
    pub parts: f64,
    pub couple: bool,
    pub single_parent: bool,
    /// Income year: selects the scale, the quotient cap and the décote.
    pub year: i32,
    /// Half-parts among `parts` with a cap of their own, and why.
    pub extra: Option<(ExtraPart, f64)>,
}

impl Household {
    pub fn base_parts(&self) -> f64 {
        if self.couple { 2.0 } else { 1.0 }
    }

    /// Maximum quotient familial benefit for the half-parts beyond the base.
    pub fn qf_cap(&self) -> f64 {
        let r = rules::income_tax(self.year);
        let half = r.qf_half_part_cap_cents as f64;
        // Quarter parts (shared custody) get half of the half-part cap.
        let halves = ((self.parts - self.base_parts()) * 2.0).max(0.0);
        let special = self.extra.map_or(0.0, |(why, n)| {
            let n = n.clamp(0.0, halves);
            match why {
                ExtraPart::RaisedAlone if n > 0.0 => {
                    (rules::qf_raised_alone_cap(self.year) - r.qf_half_part_cap_cents) as f64
                }
                ExtraPart::DisabledOrVeteran => n * rules::qf_disabled_extra(self.year) as f64,
                ExtraPart::RaisedAlone => 0.0,
            }
        });
        // Box T: the first two half-parts share the single-parent cap (one full
        // child), or half of it each in shared custody (F35120).
        let single = if self.single_parent {
            halves.min(2.0) * (r.qf_single_parent_cap_cents as f64 / 2.0 - half)
        } else {
            0.0
        };
        halves * half + single + special
    }
}

/// Result of the tax computation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Computed {
    /// Tax after cap and décote.
    pub tax_cents: Cents,
    /// Rate of the bracket reached (0, 11, 30, 41 or 45%).
    pub bracket_rate: f64,
    pub qf_capped: bool,
    pub decote_cents: Cents,
}

/// Income tax: progressive scale, quotient familial cap, décote.
pub fn compute(taxable_cents: Cents, h: Household) -> Computed {
    compute_effective(taxable_cents, 0, h)
}

/// Tax with income counted only for the effective rate (CGI art. 197 C,
/// micro income subject to versement libératoire): the progressive-scale tax is
/// computed on R + X, then only the share R / (R + X) is due; the décote
/// applies afterwards. The bracket is the one reached by R + X.
pub fn compute_effective(taxable_cents: Cents, extra_cents: Cents, h: Household) -> Computed {
    let (tax, bracket_rate, qf_capped, decote) = exact(taxable_cents, extra_cents, h);
    Computed {
        // The tax is rounded to the nearest euro (CGI art. 1657).
        tax_cents: (tax / 100.0).round() as Cents * 100,
        bracket_rate,
        qf_capped,
        decote_cents: decote.round() as Cents,
    }
}

/// Tax before rounding, bracket, quotient cap reached, décote.
fn exact(taxable_cents: Cents, extra_cents: Cents, h: Household) -> (f64, f64, bool, f64) {
    let extra = extra_cents.max(0);
    let total = taxable_cents.max(0) + extra;
    let base = h.base_parts().min(h.parts.max(1.0));
    let (t_all, r_all) = gross(total, h.parts, h.year);
    let (t_base, r_base) = gross(total, base, h.year);
    let cap = h.qf_cap();
    let (mut tax, bracket_rate, qf_capped) = if t_base - t_all > cap {
        (t_base - cap, r_base, true)
    } else {
        (t_all, r_all, false)
    };
    if extra > 0 {
        tax = if total > 0 {
            tax * taxable_cents.max(0) as f64 / total as f64
        } else {
            0.0
        };
    }
    let r = rules::income_tax(h.year);
    let limit = if h.couple {
        r.decote_couple_cents
    } else {
        r.decote_single_cents
    } as f64;
    let mut decote = 0.0;
    if tax > 0.0 && tax < limit / r.decote_rate {
        decote = (limit - r.decote_rate * tax).min(tax);
        tax -= decote;
    }
    (tax, bracket_rate, qf_capped, decote)
}

/// Actual marginal rate: extra tax per €1,000 of extra income. The only
/// accurate indicator in the décote (≈ 16%) or cap zone.
pub fn effective_marginal(taxable_cents: Cents, h: Household) -> f64 {
    effective_marginal_with(taxable_cents, 0, h)
}

/// Actual marginal rate, with income counted for the effective rate.
pub fn effective_marginal_with(taxable_cents: Cents, extra_cents: Cents, h: Household) -> f64 {
    let a = exact(taxable_cents, extra_cents, h).0;
    let b = exact(taxable_cents + 1_000_00, extra_cents, h).0;
    ((b - a) / 1_000_00.0).max(0.0)
}

/// Tax avoided by a deduction (PER contribution…), computed bracket by bracket.
pub fn saving_from_deduction(taxable_cents: Cents, deduction_cents: Cents, h: Household) -> Cents {
    saving_from_deduction_with(taxable_cents, 0, deduction_cents, h)
}

/// Tax avoided by a deduction, with income counted for the effective rate.
pub fn saving_from_deduction_with(
    taxable_cents: Cents,
    extra_cents: Cents,
    deduction_cents: Cents,
    h: Household,
) -> Cents {
    let d = deduction_cents.clamp(0, taxable_cents.max(0));
    compute_effective(taxable_cents, extra_cents, h).tax_cents
        - compute_effective(taxable_cents - d, extra_cents, h).tax_cents
}

/// Number of parts: 1 per adult taxed jointly, + 0.5 for each of the first
/// two children, + 1 from the third; + 0.5 for a parent living alone
/// (box T, not cohabiting).
pub fn parts(adults: u32, children: u32, lives_alone: bool) -> f64 {
    let adults = adults.clamp(1, 2) as f64;
    let kids = match children {
        0 => 0.0,
        1 => 0.5,
        2 => 1.0,
        n => 1.0 + (n - 2) as f64,
    };
    let single_parent = if adults == 1.0 && children > 0 && lives_alone {
        0.5
    } else {
        0.0
    };
    adults + kids + single_parent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(parts: f64, couple: bool, single_parent: bool) -> Household {
        Household {
            parts,
            couple,
            single_parent,
            year: 2025,
            extra: None,
        }
    }

    fn h26(parts: f64, couple: bool, single_parent: bool) -> Household {
        Household {
            year: 2026,
            ..h(parts, couple, single_parent)
        }
    }

    /// Official examples for 2026 income (service-public.gouv.fr F1419, F2705,
    /// F35120), rounded to the euro like the tax itself.
    #[test]
    fn official_examples_for_2026_income() {
        for (taxable, house, expected) in [
            (35_000, h26(1.0, false, false), 3_452),
            (70_000, h26(2.0, true, false), 6_905),
            (90_000, h26(2.0, true, false), 12_905),
            (90_000, h26(2.5, true, false), 11_058),
            (70_000, h26(3.0, true, false), 3_788),
            (90_000, h26(3.0, true, false), 9_211),
            (80_000, h26(2.0, false, true), 12_596),
        ] {
            let tax = compute(taxable * 100, house).tax_cents;
            assert!((tax - expected * 100).abs() <= 1_00, "{taxable}: {tax}");
            assert_eq!(tax % 100, 0);
        }
    }

    /// Décote of 2026 income (F34328): €915 or €1,513 less 45.25 % of the tax.
    #[test]
    fn decote_of_2026_income() {
        // Single, €20,000: (20,000 − 11,855) × 11 % = 895.95; décote
        // 915 − 0.4525 × 895.95 = 509.58; tax 386.37, rounded to €386.
        let r = compute(20_000_00, h26(1.0, false, false));
        assert_eq!((r.tax_cents, r.decote_cents), (386_00, 509_58));
        // Couple, €50,000: 2 × (25,000 − 11,855) × 11 % = 2,891.90; décote
        // 1,513 − 0.4525 × 2,891.90 = 204.42; tax 2,687.48, rounded to €2,687.
        let r = compute(50_000_00, h26(2.0, true, false));
        assert_eq!(r.tax_cents, 2_687_00);
        assert!((r.decote_cents - 204_42).abs() <= 1, "{}", r.decote_cents);
        // Above €2,022 of tax for a single person, no décote: €35,000 gives
        // 2,021.25 + 4,770 × 30 % = 3,452.25.
        let r = compute(35_000_00, h26(1.0, false, false));
        assert_eq!((r.tax_cents, r.decote_cents), (3_452_00, 0));
    }

    #[test]
    fn half_parts_have_their_own_caps() {
        let cap = |h: Household| (h.qf_cap() / 100.0).round() as i64;
        // Shared custody: a quarter part is worth half the cap (€924).
        assert_eq!(cap(h26(2.25, true, false)), 924);
        // Single parent: €4,356 for a full child, €2,178 per half-part when shared.
        assert_eq!(cap(h26(2.0, false, true)), 4_356);
        assert_eq!(cap(h26(1.5, false, true)), 2_178);
        assert_eq!(cap(h26(2.5, false, true)), 4_356 + 1_847);
        let extra = |why| Household {
            extra: Some((why, 1.0)),
            ..h26(1.5, false, false)
        };
        // Box L: €1,103. Disability or veteran: €1,847 + €1,841.
        assert_eq!(cap(extra(ExtraPart::RaisedAlone)), 1_103);
        assert_eq!(cap(extra(ExtraPart::DisabledOrVeteran)), 3_688);
    }

    /// Finance act for 2027: €1,000 cap per household from 2026 income (F415).
    #[test]
    fn pension_cap_of_2026_income() {
        let couple = taxable_from_pensions(&[33_000_00, 33_000_00], 2026);
        assert_eq!(couple, 65_000_00);
        let tax = compute(couple, h26(2.0, true, false)).tax_cents;
        assert!((tax - 5_404_50).abs() <= 50, "{tax}");
        let single = taxable_from_pensions(&[30_000_00], 2026);
        assert_eq!(single, 29_000_00);
        let tax = compute(single, h26(1.0, false, false)).tax_cents;
        assert!((tax - 1_824_00).abs() <= 1_00, "{tax}");
        // Household with pensions in 2025 and no tax on that year: €4,537.
        let cap = rules::pension_cap(2026, true);
        assert_eq!(
            taxable_from_pensions_capped(&[33_000_00, 33_000_00], 2026, cap),
            66_000_00 - 4_537_00
        );
    }

    #[test]
    fn scale_2026() {
        // €30,000 for one part: (29,579 − 11,600) × 11% + 421 × 30%, above the décote
        let r = compute(30_000_00, h(1.0, false, false));
        assert_eq!(r.bracket_rate, 0.30);
        assert_eq!(
            r.tax_cents,
            (17_979.0 * 0.11 + 421.0 * 0.30_f64).round() as Cents * 100
        );
        assert_eq!(compute(10_000_00, h(1.0, false, false)).tax_cents, 0);
        assert_eq!(compute(200_000_00, h(1.0, false, false)).bracket_rate, 0.45);
    }

    #[test]
    fn quotient_familial_cap() {
        // Couple, 2 children, €80,000: 2 parts → €10,208, capped at 10,208 − 2 × 1,807
        let r = compute(80_000_00, h(3.0, true, false));
        assert!(r.qf_capped);
        assert_eq!(r.bracket_rate, 0.30);
        assert!((r.tax_cents - 6_594_00).abs() < 2_00, "{}", r.tax_cents);
        assert!((effective_marginal(80_000_00, h(3.0, true, false)) - 0.30).abs() < 0.001);
        // Single parent, 1 child, €60,000: 11,104 − 4,262
        let r = compute(60_000_00, h(2.0, false, true));
        assert!(r.qf_capped);
        assert!((r.tax_cents - 6_842_00).abs() < 2_00, "{}", r.tax_cents);
        // Couple, 2 children, €60,000: €20,000/part, no cap
        assert!(!compute(60_000_00, h(3.0, true, false)).qf_capped);
    }

    #[test]
    fn decote() {
        // €15,000 single: €374 of scale tax, décote 897 − 45.25% × 374 = 728 → 0
        assert_eq!(compute(15_000_00, h(1.0, false, false)).tax_cents, 0);
        // €20,000 single: €924, décote 897 − 418 = 479 → €445
        let r = compute(20_000_00, h(1.0, false, false));
        assert!((r.tax_cents - 445_00).abs() < 1_00, "{}", r.tax_cents);
        // In the décote zone, 11% becomes about 16%
        assert!((effective_marginal(20_000_00, h(1.0, false, false)) - 0.16).abs() < 0.005);
    }

    #[test]
    fn per_saving_bracket_by_bracket() {
        // €31,000 single, €3,100 contributed: 1,421 × 30% + 1,679 × 11% ≈ €611,
        // plus €86 of décote regained at €27,900: €697, not 3,100 × 30% = €930
        let g = saving_from_deduction(31_000_00, 3_100_00, h(1.0, false, false));
        assert!((g - 697_00).abs() < 2_00, "{g}");
        // Without décote (€60,000, one part): 3,100 × 30%
        assert!(
            (saving_from_deduction(60_000_00, 3_100_00, h(1.0, false, false)) - 930_00).abs()
                < 1_00
        );
    }

    #[test]
    fn quotient_familial() {
        assert_eq!(parts(2, 0, false), 2.0);
        assert_eq!(parts(2, 2, false), 3.0);
        assert_eq!(parts(2, 3, false), 4.0);
        assert_eq!(parts(1, 1, true), 2.0);
        // Cohabiting partner with one child: no box T
        assert_eq!(parts(1, 1, false), 1.5);
        assert_eq!(parts(1, 0, true), 1.0);
    }

    #[test]
    fn effective_rate_of_versement_liberatoire() {
        // Couple, €50,000 on the scale and €26,400 of micro BNC under libératoire:
        // tax on €76,400 ≈ €9,128, average rate 11.95%, applied to €50,000 ≈ €5,974
        let r = compute_effective(50_000_00, 26_400_00, h(2.0, true, false));
        assert!((r.tax_cents - 5_974_00).abs() < 3_00, "{}", r.tax_cents);
        assert_eq!(r.bracket_rate, 0.30);
        // Without libératoire: €2,948 − €149 of décote, 11% bracket
        let scale_only = compute(50_000_00, h(2.0, true, false));
        assert_eq!(scale_only.bracket_rate, 0.11);
        assert!(
            (scale_only.tax_cents - 2_799_00).abs() < 3_00,
            "{}",
            scale_only.tax_cents
        );
        assert_eq!(
            compute_effective(0, 26_400_00, h(2.0, true, false)).tax_cents,
            0
        );
    }

    #[test]
    fn pension_allowance() {
        // Retired couple, €66,000 of pensions: allowance capped for the household
        assert_eq!(
            taxable_from_pensions(&[33_000_00, 33_000_00], 2025),
            66_000_00 - rules::income_tax(2025).pension_allowance_cap_cents
        );
        // Small pension: 10%, with a floor per retiree
        assert_eq!(taxable_from_pensions(&[20_000_00], 2025), 18_000_00);
        assert_eq!(
            taxable_from_pensions(&[3_000_00], 2025),
            3_000_00 - rules::income_tax(2025).pension_allowance_floor_cents
        );
        assert_eq!(taxable_from_pensions(&[300_00], 2025), 0);
        assert_eq!(taxable_from_pensions(&[], 2025), 0);
    }

    #[test]
    fn ten_percent_allowance() {
        assert_eq!(taxable_from_salaries(40_000_00, 2025), 36_000_00);
        assert_eq!(
            taxable_from_salaries(200_000_00, 2025),
            200_000_00 - rules::income_tax(2025).pro_allowance_cap_cents
        );
        assert_eq!(
            taxable_from_salaries(3_000_00, 2025),
            3_000_00 - rules::income_tax(2025).pro_allowance_floor_cents
        );
    }

    #[test]
    fn scale_follows_the_income_year() {
        let single = |year| Household {
            parts: 1.0,
            couple: false,
            single_parent: false,
            year,
            extra: None,
        };
        // Same income: less tax each year as the brackets are indexed.
        let t24 = compute(40_000_00, single(2024)).tax_cents;
        let t25 = compute(40_000_00, single(2025)).tax_cents;
        let t26 = compute(40_000_00, single(2026)).tax_cents;
        assert!(t24 > t25 && t25 > t26, "{t24} {t25} {t26}");
        // 2024 income: (29,315 − 11,497) × 11% + (40,000 − 29,315) × 30%
        let expected = (17_818.0 * 0.11 + 10_685.0 * 0.30) * 100.0;
        assert!((t24 as f64 - expected).abs() <= 50.0, "{t24}");
        // Allowance of the year
        assert_eq!(
            taxable_from_salaries(200_000_00, 2024),
            200_000_00 - 14_426_00
        );
        // A year not published yet reuses the latest one.
        assert_eq!(
            compute(40_000_00, single(2030)).tax_cents,
            compute(40_000_00, single(rules::latest_income_year())).tax_cents
        );
    }
}
