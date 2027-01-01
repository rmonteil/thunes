//! Rules by year: the single source of the figures that change every year.
//!
//! The income-tax scale, its allowances, the quotient familial cap, the décote
//! and the plafond annuel de la Sécurité sociale (PASS) are revised each year by
//! the finance act or by decree. Every computation asks this module for the
//! figures of the year it works on (the income year for the tax, the
//! contribution year for the PASS), so that a 2024 notice is checked with the
//! 2024 scale and 2027 does not silently reuse 2026.
//!
//! Each year carries a [`Status`]: an official figure, a figure from a bill not
//! voted yet, or the latest known year carried forward. The screens show the
//! status so the user knows when an estimate rests on a figure that may move.
//!
//! Sources (checked on 12/12/2026, income year 2026 and PASS 2027 on 01/01/2027):
//! - income years 2023 to 2025: impots.gouv.fr, brochure pratique IR 2024,
//!   2025 and 2026 ("Aide-mémoire des années non prescrites" and "Calcul de
//!   l'impôt"); scale of 2024 income also on BOFiP BOI-IR-LIQ-20-10-20250414;
//! - income year 2026: finance act for 2027, read on service-public.gouv.fr on
//!   01/01/2027 (F1419 scale, F34328 décote, F2705 and F2702 quotient familial,
//!   F1989 salaries, F415 pensions, F2 adult children). The single-parent cap
//!   (box T) is €4,356;
//! - PASS: impots.gouv.fr aide-mémoire (2021 to 2025), arrêté for 2026
//!   (€48,060); 2002 to 2026 also checked against the Insee series 000822494
//!   (monthly ceiling × 12) on 12/12/2026; 2027: €48,900, arrêté of 18/11/2026,
//!   JO of 28/11/2026 (service-public.gouv.fr A15386).

use serde::{Deserialize, Serialize};

use crate::model::Cents;

pub mod changes;
pub mod feed;

/// How reliable the figures of a year are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Published in the finance act, a decree or the official brochure.
    Official,
    /// From a bill or an announcement, not final yet.
    Bill,
    /// Not published yet: the latest known year is reused.
    Carried,
}

/// Income-tax figures for one income year (tax paid the following year).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IncomeTax {
    /// Income year these figures apply to.
    pub income_year: i32,
    /// Year whose figures are actually used (differs when carried forward).
    pub source_year: i32,
    pub status: Status,
    /// Upper bound of each bracket for one part, in cents, and its rate.
    pub brackets: [(Cents, f64); 5],
    /// 10 % allowance on salaries, per person: floor and cap.
    pub pro_allowance_floor_cents: Cents,
    pub pro_allowance_cap_cents: Cents,
    /// 10 % allowance on pensions: floor per retiree, cap per household.
    pub pension_allowance_floor_cents: Cents,
    pub pension_allowance_cap_cents: Cents,
    /// Quotient familial cap per half-part beyond the base.
    pub qf_half_part_cap_cents: Cents,
    /// Cap for the first child's two half-parts of a parent living alone (box T).
    pub qf_single_parent_cap_cents: Cents,
    /// Décote: flat amount for a single person, for a couple, and the rate.
    pub decote_single_cents: Cents,
    pub decote_couple_cents: Cents,
    pub decote_rate: f64,
    /// Allowance per married child attached to the household (or maximum
    /// deductible pension paid to an adult child).
    pub adult_child_cents: Cents,
    /// Flat deduction for the board and lodging of an adult child housed all
    /// year, without receipts.
    pub adult_child_lodging_cents: Cents,
}

const fn scale(b1: Cents, b2: Cents, b3: Cents, b4: Cents) -> [(Cents, f64); 5] {
    [
        (b1, 0.0),
        (b2, 0.11),
        (b3, 0.30),
        (b4, 0.41),
        (Cents::MAX, 0.45),
    ]
}

/// Known income years, oldest first.
const INCOME_TAX: [IncomeTax; 4] = [
    IncomeTax {
        income_year: 2023,
        source_year: 2023,
        status: Status::Official,
        brackets: scale(11_294_00, 28_797_00, 82_341_00, 177_106_00),
        pro_allowance_floor_cents: 495_00,
        pro_allowance_cap_cents: 14_171_00,
        pension_allowance_floor_cents: 442_00,
        pension_allowance_cap_cents: 4_321_00,
        qf_half_part_cap_cents: 1_759_00,
        qf_single_parent_cap_cents: 4_149_00,
        decote_single_cents: 873_00,
        decote_couple_cents: 1_444_00,
        decote_rate: 0.4525,
        adult_child_cents: 6_674_00,
        adult_child_lodging_cents: 3_968_00,
    },
    IncomeTax {
        income_year: 2024,
        source_year: 2024,
        status: Status::Official,
        brackets: scale(11_497_00, 29_315_00, 83_823_00, 180_294_00),
        pro_allowance_floor_cents: 504_00,
        pro_allowance_cap_cents: 14_426_00,
        pension_allowance_floor_cents: 450_00,
        pension_allowance_cap_cents: 4_399_00,
        qf_half_part_cap_cents: 1_791_00,
        qf_single_parent_cap_cents: 4_224_00,
        decote_single_cents: 889_00,
        decote_couple_cents: 1_470_00,
        decote_rate: 0.4525,
        adult_child_cents: 6_794_00,
        adult_child_lodging_cents: 4_039_00,
    },
    IncomeTax {
        income_year: 2025,
        source_year: 2025,
        status: Status::Official,
        brackets: scale(11_600_00, 29_579_00, 84_577_00, 181_917_00),
        pro_allowance_floor_cents: 509_00,
        pro_allowance_cap_cents: 14_555_00,
        pension_allowance_floor_cents: 454_00,
        pension_allowance_cap_cents: 4_439_00,
        qf_half_part_cap_cents: 1_807_00,
        qf_single_parent_cap_cents: 4_262_00,
        decote_single_cents: 897_00,
        decote_couple_cents: 1_483_00,
        decote_rate: 0.4525,
        adult_child_cents: 6_855_00,
        adult_child_lodging_cents: 4_075_00,
    },
    // Finance act for 2027. The pension allowance cap drops to €1,000 per
    // household (see [`pension_cap`] for the households that keep €4,537).
    IncomeTax {
        income_year: 2026,
        source_year: 2026,
        status: Status::Official,
        brackets: scale(11_855_00, 30_230_00, 86_438_00, 185_919_00),
        pro_allowance_floor_cents: 520_00,
        pro_allowance_cap_cents: 14_875_00,
        pension_allowance_floor_cents: 464_00,
        pension_allowance_cap_cents: 1_000_00,
        qf_half_part_cap_cents: 1_847_00,
        qf_single_parent_cap_cents: 4_356_00,
        decote_single_cents: 915_00,
        decote_couple_cents: 1_513_00,
        decote_rate: 0.4525,
        adult_child_cents: 7_006_00,
        adult_child_lodging_cents: 4_165_00,
    },
];

/// Income-tax figures for an income year. Before the first known year, the
/// oldest one is used; after the last one, the latest is carried forward and
/// flagged [`Status::Carried`].
pub fn income_tax(income_year: i32) -> IncomeTax {
    let known = income_tax_years();
    if let Some(r) = known.iter().find(|r| r.income_year == income_year) {
        return *r;
    }
    let first = known[0];
    let last = known[known.len() - 1];
    let mut r = if income_year < first.income_year {
        first
    } else {
        last
    };
    r.income_year = income_year;
    if income_year > last.income_year {
        r.status = Status::Carried;
    }
    r
}

/// Pension allowance cap of a household for 2026 income when it is exempt from
/// the new €1,000 cap: pensions already received in 2025 and no tax due on 2025
/// income, i.e. less than €61 (service-public.gouv.fr F415, finance act for 2027).
const PENSION_CAP_MODEST_2026: Cents = 4_537_00;

/// Below this amount the tax is not collected (CGI art. 1657).
pub const TAX_COLLECTION_FLOOR: Cents = 61_00;

/// Cap of the 10 % allowance on the pensions of a household. `exempt_before`:
/// the household already had pensions and was not taxed the previous year.
pub fn pension_cap(income_year: i32, exempt_before: bool) -> Cents {
    if income_year == 2026 && exempt_before {
        PENSION_CAP_MODEST_2026
    } else {
        income_tax(income_year).pension_allowance_cap_cents
    }
}

/// Lower cap for the half-part of someone living alone who raised a child alone
/// for at least five years (box L): €1,103 for 2026 income (F2702). The law
/// indexes it like the ordinary cap, so other years follow the same ratio.
pub fn qf_raised_alone_cap(income_year: i32) -> Cents {
    indexed_with_half_part(income_year, 1_103)
}

/// Extra tax reduction, above the ordinary cap, for the half-part of a disabled
/// person or a veteran: €1,841 for 2026 income (F2702), so €3,688 in total.
pub fn qf_disabled_extra(income_year: i32) -> Cents {
    indexed_with_half_part(income_year, 1_841)
}

fn indexed_with_half_part(income_year: i32, euros_2026: i64) -> Cents {
    let half = income_tax(income_year).qf_half_part_cap_cents as f64 / 100.0;
    (euros_2026 as f64 * half / 1_847.0).round() as Cents * 100
}

/// Special allowance for taxpayers aged 65 or over, or disabled, for 2026
/// income (CGI art. 157 bis, F34328): (income limit, allowance) per step, per
/// qualifying member of the couple. Not published for other years here.
pub fn senior_allowance(net_income_cents: Cents, income_year: i32, members: u32) -> Cents {
    if income_year < 2026 {
        return 0;
    }
    let one = if net_income_cents <= 18_059_00 {
        2_884_00
    } else if net_income_cents <= 29_055_00 {
        1_442_00
    } else {
        0
    };
    one * members.min(2) as Cents
}

/// Global cap on tax breaks (CGI art. 200-0 A): home help, childcare, rental
/// investment… but not donations nor personal-situation reductions (F31179).
pub const TAX_BREAKS_CAP: Cents = 10_000_00;

/// Exceptional contribution on high incomes (CGI art. 223 sexies, F31130):
/// 3 % then 4 % of the household's reference income.
pub fn high_income_contribution(rfr_cents: Cents, couple: bool) -> Cents {
    let k: Cents = if couple { 2 } else { 1 };
    let (low, high) = (250_000_00 * k, 500_000_00 * k);
    let at_3 = (rfr_cents.min(high) - low).max(0);
    let at_4 = (rfr_cents - high).max(0);
    (at_3 * 3 + at_4 * 4) / 100
}

/// Reference income above which the minimum 20 % tax on high incomes (CDHR) and
/// the exceptional contribution may apply.
pub fn high_income_threshold(couple: bool) -> Cents {
    if couple { 500_000_00 } else { 250_000_00 }
}

/// Latest income year with figures (voted or from a bill).
pub fn latest_income_year() -> i32 {
    let known = income_tax_years();
    known[known.len() - 1].income_year
}

/// Known income years, oldest first: the built-in table, completed or
/// superseded by the figures of the official-rates feed (a feed year
/// never replaces an official built-in year with other figures).
pub fn income_tax_years() -> Vec<IncomeTax> {
    let mut years = INCOME_TAX.to_vec();
    for f in feed::income_tax() {
        let next = years[years.len() - 1].income_year + 1;
        match years.iter_mut().find(|y| y.income_year == f.income_year) {
            Some(y) if y.status != Status::Official => *y = f,
            Some(_) => {}
            None if f.income_year == next => years.push(f),
            None => {}
        }
    }
    years
}

/// CSG bracket of a retirement pension.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PensionRate {
    /// CSG, CRDS and Casa on a basic pension.
    pub social: f64,
    /// Share of the CSG deductible from taxable income.
    pub deductible: f64,
    /// Health insurance contribution added on supplementary pensions.
    pub supplementary: f64,
}

/// Zero, reduced, median and standard rates (service-public F2971, 2027).
pub const PENSION_RATES: [PensionRate; 4] = [
    PensionRate { social: 0.0, deductible: 0.0, supplementary: 0.0 },
    PensionRate { social: 0.043, deductible: 0.038, supplementary: 0.01 },
    PensionRate { social: 0.074, deductible: 0.042, supplementary: 0.01 },
    PensionRate { social: 0.091, deductible: 0.059, supplementary: 0.01 },
];

/// Highest household reference income (RFR of 2025, for pensions paid in 2027)
/// of the zero, reduced and median rates, in cents (service-public F2971).
pub fn pension_rate_limits(parts: f64) -> [Cents; 3] {
    let half_parts = ((parts - 1.0).max(0.0) * 2.0).round() as Cents;
    [
        13_165_00 + half_parts * 3_515_00,
        17_211_00 + half_parts * 4_596_00,
        26_710_00 + half_parts * 7_130_00,
    ]
}

/// Rate applied to pensions for a household reference income.
pub fn pension_rate(rfr_cents: Cents, parts: f64) -> PensionRate {
    let limits = pension_rate_limits(parts);
    let i = limits.iter().filter(|l| rfr_cents > **l).count();
    PENSION_RATES[i]
}

/// Gross income crediting a pension quarter since 2014: 150 hours at the
/// hourly Smic of 1 January (service-public F1761: €1,876.50 in 2027).
/// Later years follow the PASS. `None` before 2014.
pub fn quarter_income(year: i32) -> Option<Cents> {
    // Hourly gross Smic on 1 January, from 2014, in cents.
    const SMIC: [Cents; 14] = [
        953, 961, 967, 976, 988, 1003, 1015, 1025, 1057, 1127, 1165, 1188, 1202, 1251,
    ];
    let i = usize::try_from(year - 2014).ok()?;
    Some(match SMIC.get(i) {
        Some(h) => h * 150,
        None => {
            let last = 2013 + SMIC.len() as i32;
            let growth = pass(year) as f64 / pass(last) as f64;
            (SMIC[SMIC.len() - 1] as f64 * 150.0 * growth).round() as Cents
        }
    })
}

/// Plafond annuel de la Sécurité sociale (PASS) for a year, in cents, and its status.
pub fn pass_with_status(year: i32) -> (Cents, Status) {
    const TABLE: [(i32, Cents, Status); 26] = [
        (2002, 28_224_00, Status::Official),
        (2003, 29_184_00, Status::Official),
        (2004, 29_712_00, Status::Official),
        (2005, 30_192_00, Status::Official),
        (2006, 31_068_00, Status::Official),
        (2007, 32_184_00, Status::Official),
        (2008, 33_276_00, Status::Official),
        (2009, 34_308_00, Status::Official),
        (2010, 34_620_00, Status::Official),
        (2011, 35_352_00, Status::Official),
        (2012, 36_372_00, Status::Official),
        (2013, 37_032_00, Status::Official),
        (2014, 37_548_00, Status::Official),
        (2015, 38_040_00, Status::Official),
        (2016, 38_616_00, Status::Official),
        (2017, 39_228_00, Status::Official),
        (2018, 39_732_00, Status::Official),
        (2019, 40_524_00, Status::Official),
        (2020, 41_136_00, Status::Official),
        (2021, 41_136_00, Status::Official),
        (2022, 41_136_00, Status::Official),
        (2023, 43_992_00, Status::Official),
        (2024, 46_368_00, Status::Official),
        (2025, 47_100_00, Status::Official),
        (2026, 48_060_00, Status::Official),
        (2027, 48_900_00, Status::Official),
    ];
    let built_in = TABLE.iter().find(|(y, _, _)| *y == year);
    // The official-rates feed adds the next years or confirms a bill.
    if built_in.is_none_or(|(_, _, st)| *st != Status::Official)
        && let Some(f) = feed::pass(year)
    {
        return f;
    }
    if let Some((_, v, st)) = built_in {
        return (*v, *st);
    }
    let (first, first_v, _) = TABLE[0];
    let (mut last, mut last_v, _) = TABLE[TABLE.len() - 1];
    if let Some((y, v)) = feed::latest_pass().filter(|(y, _)| *y > last) {
        (last, last_v) = (y, v);
    }
    if year < first {
        // Before 2002: about +2.5 % per year (only used for old careers).
        (
            (first_v as f64 / 1.025f64.powi(first - year)).round() as Cents,
            Status::Carried,
        )
    } else {
        (
            (last_v as f64 * 1.02f64.powi(year - last)).round() as Cents,
            Status::Carried,
        )
    }
}

/// PASS for a year, in cents.
pub fn pass(year: i32) -> Cents {
    pass_with_status(year).0
}

/// Retirement-savings deduction ceiling for contributions paid in
/// `contribution_year` (CGI art. 163 quatervicies): 10 % of the previous year's
/// professional income, between 10 % of the previous year's PASS and 10 % of 8
/// times that PASS. Returns (floor, cap).
pub fn per_bounds(contribution_year: i32) -> (Cents, Cents) {
    let p = pass(contribution_year - 1);
    (p / 10, p * 8 / 10)
}

/// Maximum employer matching (abondement) on a PEE for a year: 8 % of the PASS
/// (Code du travail, art. R. 3332-8).
pub fn pee_match_cap(year: i32) -> Cents {
    pass(year) * 8 / 100
}

/// Maximum employer matching on a PER collectif for a year: 16 % of the PASS
/// (Code du travail, art. R. 3334-1-2).
pub fn per_collectif_match_cap(year: i32) -> Cents {
    pass(year) * 16 / 100
}

/// Usual mortgage rates over 20 and 25 years, without insurance, and the month they
/// were read. November 2026: Observatoire Crédit Logement/CSA (3.69 % and 3.72 %)
/// and brokers, rounded; then the official-rates feed.
pub fn mortgage_rates() -> feed::MortgageRates {
    let built_in = feed::MortgageRates {
        as_of: "2026-11".into(),
        rate_20y: 0.037,
        rate_25y: 0.038,
    };
    feed::mortgage_rates()
        .filter(|m| m.as_of > built_in.as_of)
        .unwrap_or(built_in)
}

/// A short French sentence telling the user which figures are used, when they
/// are not the official ones of the year (None when they are).
pub fn income_tax_note(r: &IncomeTax) -> Option<String> {
    match r.status {
        Status::Official => None,
        Status::Bill => Some(format!(
            "Barème des revenus {} : celui du projet de loi de finances, pas encore voté. Le calcul sera mis à jour avec le barème définitif.",
            r.income_year
        )),
        Status::Carried => Some(format!(
            "Le barème des revenus {} n'est pas encore connu : Thunes reprend celui des revenus {}. Mets l'application à jour quand il sera publié.",
            r.income_year, r.source_year
        )),
    }
}

/// What the screens need to say about the figures in use.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RulesInfo {
    pub income_year: i32,
    pub income_tax: IncomeTax,
    pub income_tax_note: Option<String>,
    pub pass_year: i32,
    pub pass_cents: Cents,
    pub pass_status: Status,
    /// PER ceiling bounds for this year's contributions.
    pub per_floor_cents: Cents,
    pub per_cap_cents: Cents,
    pub pee_match_cap_cents: Cents,
    pub per_collectif_match_cap_cents: Cents,
}

/// Figures in use for a given year (income year = contribution year).
pub fn info(year: i32) -> RulesInfo {
    let it = income_tax(year);
    let (pass_cents, pass_status) = pass_with_status(year);
    let (per_floor_cents, per_cap_cents) = per_bounds(year);
    RulesInfo {
        income_year: year,
        income_tax: it,
        income_tax_note: income_tax_note(&it),
        pass_year: year,
        pass_cents,
        pass_status,
        per_floor_cents,
        per_cap_cents,
        pee_match_cap_cents: pee_match_cap(year),
        per_collectif_match_cap_cents: per_collectif_match_cap(year),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_are_contiguous_and_increasing() {
        for w in INCOME_TAX.windows(2) {
            assert_eq!(w[1].income_year, w[0].income_year + 1);
            for i in 0..4 {
                assert!(w[1].brackets[i].0 >= w[0].brackets[i].0);
            }
            assert!(w[1].qf_half_part_cap_cents >= w[0].qf_half_part_cap_cents);
            assert!(w[1].decote_single_cents >= w[0].decote_single_cents);
        }
    }

    #[test]
    fn official_figures() {
        let r = income_tax(2024);
        assert_eq!(r.brackets[0].0, 11_497_00);
        assert_eq!(r.brackets[3].0, 180_294_00);
        assert_eq!(r.decote_couple_cents, 1_470_00);
        assert_eq!(r.status, Status::Official);
        let r = income_tax(2025);
        assert_eq!(r.brackets[1].0, 29_579_00);
        assert_eq!(r.qf_half_part_cap_cents, 1_807_00);
        let r = income_tax(2026);
        assert_eq!(r.status, Status::Official);
        assert_eq!(r.brackets[0].0, 11_855_00);
        assert_eq!(r.qf_single_parent_cap_cents, 4_356_00);
        assert!(income_tax_note(&r).is_none());
        // Box L and disability caps follow the ordinary cap of the year.
        assert_eq!(qf_raised_alone_cap(2026), 1_103_00);
        assert_eq!(qf_raised_alone_cap(2025), 1_079_00);
        assert_eq!(qf_disabled_extra(2026), 1_841_00);
        assert_eq!(qf_disabled_extra(2025), 1_801_00);
    }

    /// Official examples of service-public.gouv.fr F31130.
    #[test]
    fn exceptional_contribution_on_high_incomes() {
        assert_eq!(high_income_contribution(240_000_00, false), 0);
        assert_eq!(high_income_contribution(400_000_00, false), 4_500_00);
        assert_eq!(high_income_contribution(550_000_00, false), 9_500_00);
        assert_eq!(high_income_contribution(550_000_00, true), 1_500_00);
    }

    #[test]
    fn future_years_are_carried_and_flagged() {
        let r = income_tax(latest_income_year() + 1);
        assert_eq!(r.status, Status::Carried);
        assert_eq!(r.source_year, latest_income_year());
        assert!(income_tax_note(&r).unwrap().contains("pas encore connu"));
        assert!(income_tax_note(&income_tax(2025)).is_none());
    }

    #[test]
    fn pass_and_derived_ceilings() {
        assert_eq!(pass(2026), 48_060_00);
        assert_eq!(pass(2025), 47_100_00);
        assert!(pass(1995) < pass(2002));
        assert!(pass(2030) > pass(2027));
        assert_eq!(per_bounds(2026), (4_710_00, 37_680_00));
        assert_eq!(pee_match_cap(2026), 3_844_80);
        assert_eq!(per_collectif_match_cap(2026), 7_689_60);
        assert_eq!(pass_with_status(2027), (48_900_00, Status::Official));
        assert_eq!(per_bounds(2027), (4_806_00, 38_448_00));
        assert_eq!(pee_match_cap(2027), 3_912_00);
        assert_eq!(per_collectif_match_cap(2027), 7_824_00);
    }
}
