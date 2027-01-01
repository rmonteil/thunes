//! Real estate: property record, loan, value estimate from local market prices
//! (DVF) and potential capital gain.
//!
//! Conventions:
//! - a property's valuations (`valuations` table) are the market value of the
//!   WHOLE property (100%);
//! - net worth counts `value × share − outstanding principal × share`;
//! - the loan entered is the property's total loan, split by the same share.

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::dvf::{HousingType, Level, PriceStat};
use crate::error::{Error, Result};
use crate::model::Cents;

/// Kind of property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyType {
    #[serde(rename = "appartement")]
    Apartment,
    #[serde(rename = "maison")]
    House,
    #[serde(rename = "terrain")]
    Land,
    Parking,
    #[serde(rename = "autre")]
    Other,
}

impl PropertyType {
    pub const ALL: [Self; 5] = [
        Self::Apartment,
        Self::House,
        Self::Land,
        Self::Parking,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apartment => "appartement",
            Self::House => "maison",
            Self::Land => "terrain",
            Self::Parking => "parking",
            Self::Other => "autre",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }

    /// Housing type to use for the price index, if any.
    pub fn housing(self) -> Option<HousingType> {
        match self {
            Self::Apartment => Some(HousingType::Apartment),
            Self::House => Some(HousingType::House),
            _ => None,
        }
    }
}

/// Use of the property: determines capital gains taxation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    #[serde(rename = "residence_principale")]
    MainResidence,
    #[serde(rename = "residence_secondaire")]
    SecondaryResidence,
    #[serde(rename = "locatif")]
    Rental,
    /// Occupied free of charge by a relative, typically the usufructuary of a
    /// property received in bare ownership. Neither main residence nor rental income.
    #[serde(rename = "occupe_par_un_proche")]
    OccupiedByRelative,
}

impl Usage {
    pub const ALL: [Self; 4] = [
        Self::MainResidence,
        Self::SecondaryResidence,
        Self::Rental,
        Self::OccupiedByRelative,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MainResidence => "residence_principale",
            Self::SecondaryResidence => "residence_secondaire",
            Self::Rental => "locatif",
            Self::OccupiedByRelative => "occupe_par_un_proche",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.as_str() == s)
    }
}

/// How the property entered the estate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Acquisition {
    #[default]
    #[serde(rename = "achat")]
    Purchase,
    /// Received as a gift (including bare ownership, with reserved usufruct).
    Donation,
    #[serde(rename = "succession")]
    Inheritance,
}

impl Acquisition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Purchase => "achat",
            Self::Donation => "donation",
            Self::Inheritance => "succession",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "donation" => Self::Donation,
            "succession" => Self::Inheritance,
            _ => Self::Purchase,
        }
    }

    /// Acquired free of charge: no 7.5% flat fee allowance.
    pub fn is_free(self) -> bool {
        self != Self::Purchase
    }
}

pub use crate::loan::Loan;
use crate::loan::LoanMonth;

/// Property record. It is attached to an account of kind "Immobilier".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    pub account_id: i64,
    pub property_type: PropertyType,
    pub usage: Usage,
    #[serde(default)]
    pub address: String,
    /// INSEE code of the commune (empty if not set).
    #[serde(default)]
    pub commune_code: String,
    #[serde(default)]
    pub commune_name: String,
    pub surface_m2: Option<f64>,
    pub purchase_date: NaiveDate,
    pub purchase_price_cents: Cents,
    #[serde(default)]
    pub notary_fees_cents: Cents,
    #[serde(default)]
    pub agency_fees_cents: Cents,
    #[serde(default)]
    pub works_cents: Cents,
    /// Share held, in % (100 = sole owner).
    pub share_pct: f64,
    /// Loans on the whole property (bank, PTZ, employer loan…), split by share.
    #[serde(default)]
    pub loans: Vec<Loan>,
    /// Purchase, gift or inheritance. For a received property, `purchase_price_cents`
    /// is the full-ownership value stated in the deed and `purchase_date` the date of
    /// the deed; the fees are the duties and deed costs actually paid.
    #[serde(default)]
    pub acquisition: Acquisition,
}

impl Property {
    pub fn share(&self) -> f64 {
        self.share_pct / 100.0
    }

    pub fn total_cost_cents(&self) -> Cents {
        self.purchase_price_cents
            + self.notary_fees_cents
            + self.agency_fees_cents
            + self.works_cents
    }

    /// Outstanding principal of all loans on the whole property.
    pub fn loan_remaining_cents(&self, date: NaiveDate) -> Cents {
        self.loans.iter().map(|l| l.remaining_cents(date)).sum()
    }

    /// Monthly instalment, all loans on the whole property combined.
    pub fn loan_month(&self, date: NaiveDate) -> LoanMonth {
        let mut m = LoanMonth::default();
        for l in &self.loans {
            m.add(l.month_at(date));
        }
        m
    }

    /// Total amount borrowed.
    pub fn loan_amount_cents(&self) -> Cents {
        self.loans.iter().map(|l| l.amount_cents).sum()
    }

    /// Last instalment of the last loan.
    pub fn loan_end(&self) -> Option<NaiveDate> {
        self.loans.iter().map(|l| l.end_date()).max()
    }

    /// Net value for the user: their share of the property minus their share of the loan.
    pub fn net_value_cents(&self, gross_value_cents: Cents, date: NaiveDate) -> Cents {
        let loan = self.loan_remaining_cents(date);
        ((gross_value_cents - loan) as f64 * self.share()).round() as Cents
    }

    pub fn validate(&self) -> Result<()> {
        let invalid = |m: &str| Err(Error::Invalid(m.into()));
        if self.purchase_price_cents <= 0 {
            return invalid("le prix d'achat doit être positif");
        }
        if !(self.share_pct > 0.0 && self.share_pct <= 100.0) {
            return invalid("la quote-part doit être comprise entre 0 et 100 %");
        }
        if [
            self.notary_fees_cents,
            self.agency_fees_cents,
            self.works_cents,
        ]
        .iter()
        .any(|c| *c < 0)
        {
            return invalid("les frais ne peuvent pas être négatifs");
        }
        if self.surface_m2.is_some_and(|s| !(s > 0.0 && s < 100_000.0)) {
            return invalid("surface invalide");
        }
        for l in &self.loans {
            crate::loan::validate(l)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- estimate

/// Minimum number of sales per year to use the commune rather than the département.
pub const MIN_COMMUNE_SALES: u32 = 10;
/// Property-specific uncertainty margin (condition, floor, view…), added to the market's.
const PROPERTY_UNCERTAINTY: f64 = 0.05;

/// Annual series of median prices per m² used as an index.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MarketIndex {
    pub level: Level,
    pub code: String,
    pub name: String,
    pub housing: HousingType,
    pub points: Vec<IndexPoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IndexPoint {
    pub year: i32,
    /// Representative date of the year (1 July).
    pub date: NaiveDate,
    pub median_m2: f64,
    pub sales: u32,
    /// Relative standard error of the median.
    pub rel_se: f64,
}

fn mid_year(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 7, 1).expect("valid date")
}

impl MarketIndex {
    /// Picks the finest reliable level: the commune if it has enough sales every
    /// year, otherwise the département.
    pub fn select(stats: &[PriceStat], commune_code: &str, housing: HousingType) -> Option<Self> {
        let series = |level: Level, code: &str| -> Vec<&PriceStat> {
            let mut v: Vec<_> = stats
                .iter()
                .filter(|s| s.level == level && s.code == code && s.housing == housing)
                .collect();
            v.sort_by_key(|s| s.year);
            v
        };
        let commune = series(Level::Commune, commune_code);
        let use_commune =
            commune.len() >= 2 && commune.iter().all(|s| s.sales >= MIN_COMMUNE_SALES);
        let chosen = if use_commune {
            commune
        } else {
            let dep = crate::dvf::department_of(commune_code)?;
            series(Level::Department, &dep)
                .into_iter()
                .filter(|s| s.sales >= MIN_COMMUNE_SALES)
                .collect()
        };
        let first = chosen.first()?;
        Some(Self {
            level: first.level,
            code: first.code.clone(),
            name: first.name.clone(),
            housing,
            points: chosen
                .iter()
                .map(|s| IndexPoint {
                    year: s.year,
                    date: mid_year(s.year),
                    median_m2: s.median_m2,
                    sales: s.sales,
                    // Standard error of the median ≈ 1.2533 σ / √n, σ estimated from the interquartile range.
                    rel_se: if s.median_m2 > 0.0 {
                        1.2533 * ((s.q3_m2 - s.q1_m2) / 1.349)
                            / (s.median_m2 * (s.sales as f64).sqrt())
                    } else {
                        0.0
                    },
                })
                .collect(),
        })
    }

    pub fn first_date(&self) -> NaiveDate {
        self.points
            .first()
            .map(|p| p.date)
            .expect("non-empty index")
    }

    pub fn last_date(&self) -> NaiveDate {
        self.points.last().map(|p| p.date).expect("non-empty index")
    }

    /// Index value at a date: linear interpolation between two mid-years, constant
    /// value before the first and after the last.
    pub fn at(&self, date: NaiveDate) -> (f64, f64) {
        let pts = &self.points;
        let idx = pts.partition_point(|p| p.date <= date);
        if idx == 0 {
            return (pts[0].median_m2, pts[0].rel_se);
        }
        if idx == pts.len() {
            let p = &pts[idx - 1];
            return (p.median_m2, p.rel_se);
        }
        let (a, b) = (&pts[idx - 1], &pts[idx]);
        let t = (date - a.date).num_days() as f64 / (b.date - a.date).num_days() as f64;
        (
            a.median_m2 + (b.median_m2 - a.median_m2) * t,
            a.rel_se + (b.rel_se - a.rel_se) * t,
        )
    }
}

/// Anchor point of the estimate: a known value (purchase or manual entry).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub date: NaiveDate,
    pub value_cents: Cents,
}

/// Estimated values to generate: one per mid-year after each anchor point,
/// following the local market's evolution since the last known anchor point.
/// `anchors` must be sorted by date.
pub fn estimate_points(
    anchors: &[Anchor],
    index: &MarketIndex,
    today: NaiveDate,
) -> Vec<(NaiveDate, Cents)> {
    let Some(first) = anchors.first() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in &index.points {
        if p.date <= first.date || p.date > today {
            continue;
        }
        let a_idx = anchors.partition_point(|a| a.date < p.date) - 1;
        let anchor = anchors[a_idx];
        let (base, _) = index.at(anchor.date);
        if base <= 0.0 {
            continue;
        }
        let v = anchor.value_cents as f64 * p.median_m2 / base;
        out.push((p.date, v.round() as Cents));
    }
    out
}

/// Relative range (±) around an estimate made from `anchor_date`.
pub fn uncertainty(index: &MarketIndex, anchor_date: NaiveDate, date: NaiveDate) -> f64 {
    let (_, se_a) = index.at(anchor_date);
    let (_, se_b) = index.at(date);
    let market = 1.96 * (se_a * se_a + se_b * se_b).sqrt();
    (market * market + PROPERTY_UNCERTAINTY * PROPERTY_UNCERTAINTY).sqrt()
}

// ------------------------------------------------------------------ taxation

/// Income tax rate applicable to real estate capital gains.
pub const IR_RATE: f64 = 0.19;
/// Social levies on real estate capital gains (17.2% in 2026: the CSG increase of
/// the LFSS 2026 does not apply to real estate).
pub const PS_RATE: f64 = 0.172;

/// A share sold for this price or less is exempt (art. 150 U, II-6° of the CGI),
/// each joint owner having their own threshold.
pub const SMALL_SALE_CENTS: Cents = 15_000_00;

/// Exemptions Thunes can recognise by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Exemption {
    #[serde(rename = "residence_principale")]
    MainResidence,
    #[serde(rename = "petit_prix")]
    SmallSale,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CapitalGain {
    /// All values below are for the user's share.
    pub sale_price_cents: Cents,
    /// Purchase price + fees actually paid.
    pub total_cost_cents: Cents,
    /// "Economic" capital gain: sale price − total cost.
    pub gross_gain_cents: Cents,
    /// Acquisition price used by the tax authorities (7.5% and 15% flat allowances if more favourable).
    pub tax_basis_cents: Cents,
    /// Taxable capital gain before allowances.
    pub taxable_gain_cents: Cents,
    pub years_held: u32,
    pub exempt: bool,
    /// Why there is no tax: main residence, or sale price up to €15,000.
    pub exemption: Option<Exemption>,
    pub ir_allowance_pct: f64,
    pub ps_allowance_pct: f64,
    pub ir_cents: Cents,
    pub ps_cents: Cents,
    pub surtax_cents: Cents,
    pub total_tax_cents: Cents,
    /// What would be left in pocket: sale price − total cost − taxes.
    pub net_gain_cents: Cents,
}

/// Full years of ownership.
pub fn full_years(from: NaiveDate, to: NaiveDate) -> u32 {
    if to <= from {
        return 0;
    }
    let mut y = to.year() - from.year();
    if (to.month(), to.day()) < (from.month(), from.day()) {
        y -= 1;
    }
    y.max(0) as u32
}

/// Holding-period allowance, income tax (exempt at 22 years).
pub fn ir_allowance(years: u32) -> f64 {
    match years {
        0..=5 => 0.0,
        6..=21 => 0.06 * (years - 5) as f64,
        _ => 1.0,
    }
}

/// Holding-period allowance, social levies (exempt at 30 years).
pub fn ps_allowance(years: u32) -> f64 {
    match years {
        0..=5 => 0.0,
        6..=21 => 0.0165 * (years - 5) as f64,
        22 => 0.28,
        23..=29 => 0.28 + 0.09 * (years - 22) as f64,
        _ => 1.0,
    }
}

/// Surtax on taxable capital gains above €50,000 (art. 1609 nonies G of the CGI),
/// with smoothing at the start of each bracket.
pub fn surtax(gain_euros: f64) -> f64 {
    let g = gain_euros;
    match g {
        g if g <= 50_000.0 => 0.0,
        g if g <= 60_000.0 => 0.02 * g - (60_000.0 - g) / 20.0,
        g if g <= 100_000.0 => 0.02 * g,
        g if g <= 110_000.0 => 0.03 * g - (110_000.0 - g) / 10.0,
        g if g <= 150_000.0 => 0.03 * g,
        g if g <= 160_000.0 => 0.04 * g - (160_000.0 - g) * 15.0 / 100.0,
        g if g <= 200_000.0 => 0.04 * g,
        g if g <= 210_000.0 => 0.05 * g - (210_000.0 - g) * 20.0 / 100.0,
        g if g <= 250_000.0 => 0.05 * g,
        g if g <= 260_000.0 => 0.06 * g - (260_000.0 - g) * 25.0 / 100.0,
        g => 0.06 * g,
    }
    .max(0.0)
}

/// Tax on a real estate capital gain (in cents) after `years` full years of
/// ownership: 19% and 17.2% after allowances, plus the surtax.
/// Also used for directly held SCPI shares.
pub fn gain_tax_cents(gain_cents: f64, years: u32) -> f64 {
    if gain_cents <= 0.0 {
        return 0.0;
    }
    let base_ir = gain_cents * (1.0 - ir_allowance(years));
    let base_ps = gain_cents * (1.0 - ps_allowance(years));
    base_ir * IR_RATE + base_ps * PS_RATE + surtax(base_ir / 100.0) * 100.0
}

/// Has the property been owned for more than five years (one day is enough)?
/// That is the condition of the flat 15% for works, unlike the holding-period
/// allowance, which counts full years.
fn owned_over_five_years(from: NaiveDate, to: NaiveDate) -> bool {
    from.checked_add_months(Months::new(60))
        .is_some_and(|five| to > five)
}

/// Capital gain if the property were sold on `sale_date` at `market_value_cents`
/// (100% of the property), the whole tracked share belonging to one seller.
pub fn capital_gain(p: &Property, market_value_cents: Cents, sale_date: NaiveDate) -> CapitalGain {
    let share = p.share();
    capital_gain_part(p, market_value_cents, sale_date, share, share, share)
}

/// Same for several full owners (`shares`, 0..1 of the whole property): each one
/// has their own €15,000 exemption and €50,000 surtax threshold, spouses included.
pub fn capital_gain_shared(
    p: &Property,
    market_value_cents: Cents,
    sale_date: NaiveDate,
    shares: &[f64],
) -> CapitalGain {
    let total: f64 = shares.iter().sum();
    let mut all = capital_gain_part(p, market_value_cents, sale_date, total, total, total);
    if shares.len() < 2 {
        return all;
    }
    let parts: Vec<_> = shares
        .iter()
        .map(|&s| capital_gain_part(p, market_value_cents, sale_date, s, s, s))
        .collect();
    let sum = |f: fn(&CapitalGain) -> Cents| parts.iter().map(f).sum::<Cents>();
    all.ir_cents = sum(|g| g.ir_cents);
    all.ps_cents = sum(|g| g.ps_cents);
    all.surtax_cents = sum(|g| g.surtax_cents);
    all.total_tax_cents = all.ir_cents + all.ps_cents + all.surtax_cents;
    all.net_gain_cents = all.gross_gain_cents - all.total_tax_cents;
    all.exempt = parts.iter().all(|g| g.exempt);
    all.exemption = parts[0].exemption.filter(|_| all.exempt);
    all
}

/// What the user must know when assessing the €15,000 exemption and the €50,000
/// surtax threshold owner by owner lowers the tax: the rule is certain for
/// co-owners (indivision), to be confirmed for a couple's common property.
pub fn per_owner_note(per_owner_tax: Cents, single_seller_tax: Cents) -> Option<String> {
    (per_owner_tax < single_seller_tax).then(|| {
        format!(
            "Exonération jusqu'à 15 000 € et surtaxe au-delà de 50 000 € sont comptées pour chaque propriétaire. Pour un bien commun d'un couple marié, c'est à confirmer auprès du notaire : sinon l'impôt serait de {} au lieu de {}.",
            crate::salary::euros(single_seller_tax),
            crate::salary::euros(per_owner_tax)
        )
    })
}

/// Capital gain on a share of the property:
/// - `sale_fraction`: share of the sale price going to the seller;
/// - `price_fraction`: share of the acquisition price attributed to them;
/// - `fees_fraction`: share of the fees and works they bear.
///
/// For a bare owner selling before the usufruct ends, the sale price and the
/// acquisition price are split according to the art. 669 scale, at the
/// usufructuary's age on the day of the sale and on the day of acquisition.
pub fn capital_gain_part(
    p: &Property,
    market_value_cents: Cents,
    sale_date: NaiveDate,
    sale_fraction: f64,
    price_fraction: f64,
    fees_fraction: f64,
) -> CapitalGain {
    let scale = |f: f64| (market_value_cents as f64 * f).round() as Cents;
    seller_gain(
        p,
        scale(sale_fraction),
        scale(fees_fraction),
        sale_date,
        price_fraction,
        fees_fraction,
    )
}

/// Same from the seller's own sale price; `full_value` is the full-ownership
/// value of their share, which the €15,000 exemption looks at.
fn seller_gain(
    p: &Property,
    sale: Cents,
    full_value: Cents,
    sale_date: NaiveDate,
    price_fraction: f64,
    fees_fraction: f64,
) -> CapitalGain {
    let scale = |c: Cents, f: f64| (c as f64 * f).round() as Cents;
    let years = full_years(p.purchase_date, sale_date);

    let cost = scale(p.purchase_price_cents, price_fraction)
        + scale(
            p.notary_fees_cents + p.agency_fees_cents + p.works_cents,
            fees_fraction,
        );
    let price = p.purchase_price_cents as f64 * price_fraction;
    // Acquisition costs: actual or a flat 7.5% of the price. The flat rate is
    // reserved for purchases: for a received property, only the duties and deed
    // costs actually paid count.
    let real_fees = (p.notary_fees_cents + p.agency_fees_cents) as f64 * fees_fraction;
    let fees = if p.acquisition.is_free() {
        real_fees
    } else {
        real_fees.max(price * 0.075)
    };
    // Works: actual, or a flat 15% beyond 5 years of ownership, for buildings only.
    let real_works = p.works_cents as f64 * fees_fraction;
    let building = p.property_type != PropertyType::Land;
    let works = if building && owned_over_five_years(p.purchase_date, sale_date) {
        real_works.max(price * 0.15)
    } else {
        real_works
    };
    let basis = (price + fees + works).round() as Cents;
    let taxable = (sale - basis).max(0);
    let exemption = if p.usage == Usage::MainResidence {
        Some(Exemption::MainResidence)
    } else if full_value <= SMALL_SALE_CENTS {
        Some(Exemption::SmallSale)
    } else {
        None
    };
    let exempt = exemption.is_some();
    let (ir_a, ps_a) = (ir_allowance(years), ps_allowance(years));
    let (ir, ps, sur) = if exempt || taxable == 0 {
        (0, 0, 0)
    } else {
        let base_ir = taxable as f64 * (1.0 - ir_a);
        let base_ps = taxable as f64 * (1.0 - ps_a);
        (
            (base_ir * IR_RATE).round() as Cents,
            (base_ps * PS_RATE).round() as Cents,
            // Building land is outside the surtax; for other land, see the note.
            if building {
                (surtax(base_ir / 100.0) * 100.0).round() as Cents
            } else {
                0
            },
        )
    };
    let total_tax = ir + ps + sur;
    CapitalGain {
        sale_price_cents: sale,
        total_cost_cents: cost,
        gross_gain_cents: sale - cost,
        tax_basis_cents: basis,
        taxable_gain_cents: taxable,
        years_held: years,
        exempt,
        exemption,
        ir_allowance_pct: ir_a * 100.0,
        ps_allowance_pct: ps_a * 100.0,
        ir_cents: ir,
        ps_cents: ps,
        surtax_cents: sur,
        total_tax_cents: total_tax,
        net_gain_cents: sale - cost - total_tax,
    }
}

/// One seller of a property held in the vault, for a sale in the future.
#[derive(Debug, Clone, PartialEq)]
pub struct Seller {
    /// Share held (bare or full ownership), 0..1 of the property.
    pub share: f64,
    /// What that share is worth today, 0..1 of the property: lower than `share`
    /// for a bare owner.
    pub value_share: f64,
    /// Share of the purchase price attributed while the usufruct is running.
    pub price_share: f64,
}

/// What is needed to tax the sale of a property in a later year: the
/// projections then show the same tax as the property's page.
#[derive(Debug, Clone, PartialEq)]
pub struct SaleTerms {
    pub property: Property,
    pub today: NaiveDate,
    pub sellers: Vec<Seller>,
}

impl SaleTerms {
    pub fn is_main_residence(&self) -> bool {
        self.property.usage == Usage::MainResidence
    }

    /// Tax on selling everything `years` from now for `value` cents (all the
    /// sellers together). `reunited`: the usufruct has ended by then.
    pub fn tax_cents(&self, value: f64, years: u32, reunited: bool) -> f64 {
        if value <= 0.0 || self.is_main_residence() {
            return 0.0;
        }
        let date = self
            .today
            .checked_add_months(Months::new(12 * years))
            .unwrap_or(self.today);
        let held = |s: &Seller| if reunited { s.share } else { s.value_share };
        let total: f64 = self.sellers.iter().map(held).sum();
        if total <= 0.0 {
            return 0.0;
        }
        self.sellers
            .iter()
            .filter(|s| held(s) > 0.0)
            .map(|s| {
                let sale = value * held(s) / total;
                let price = if reunited { s.share } else { s.price_share };
                seller_gain(
                    &self.property,
                    sale.round() as Cents,
                    (sale * s.share / held(s)).round() as Cents,
                    date,
                    price,
                    s.share,
                )
                .total_tax_cents as f64
            })
            .sum()
    }
}

// -------------------------------------------------------------------- report

/// A holder's capital gain if a dismembered property is sold.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OwnerGain {
    pub person_id: i64,
    pub right: crate::people::Right,
    /// Share of the sale price going to them (0..1).
    pub sale_fraction: f64,
    pub gain: CapitalGain,
}

/// Everything a property's screen shows.
#[derive(Debug, Clone, Serialize)]
pub struct PropertyReport {
    pub property: Property,
    pub as_of: NaiveDate,
    /// Current market value of the whole property.
    pub market_value_cents: Cents,
    /// Origin of this value: "achat" (purchase), "manual" or "estimation".
    pub value_source: String,
    pub value_date: NaiveDate,
    pub low_cents: Option<Cents>,
    pub high_cents: Option<Cents>,
    /// Independent estimate: current median price per m² × floor area.
    pub median_value_cents: Option<Cents>,
    pub loan_remaining_cents: Cents,
    /// Monthly instalment, insurance included (whole property).
    pub loan_payment_cents: Option<Cents>,
    pub loan_month: LoanMonth,
    /// Details of each loan, amortization schedule included.
    pub loans: Vec<crate::loan::LoanSummary>,
    /// User's share: (value − loan) × share.
    pub net_value_cents: Cents,
    pub gain: CapitalGain,
    pub index: Option<MarketIndex>,
    /// Dismembered property whose usufruct is still running: capital gain of each
    /// tracked bare owner (or full owner) in case of a sale today.
    #[serde(default)]
    pub owner_gains: Vec<OwnerGain>,
    /// Points of the value curve (whole property): date, value, source.
    pub history: Vec<(NaiveDate, Cents, String)>,
    pub notes: Vec<String>,
}

/// Takes the last known value (purchase, manual or estimated) and computes the rest.
pub fn report(
    property: &Property,
    history: Vec<(NaiveDate, Cents, String)>,
    index: Option<MarketIndex>,
    today: NaiveDate,
) -> PropertyReport {
    let mut notes = Vec::new();
    let last = history
        .iter()
        .rev()
        .find(|(d, _, _)| *d <= today)
        .cloned()
        .unwrap_or((
            property.purchase_date,
            property.purchase_price_cents,
            "achat".into(),
        ));
    let (value_date, market_value, value_source) = last;

    // Range: only for a market estimate.
    let (mut low, mut high) = (None, None);
    if let Some(ix) = &index {
        let anchor_date = history
            .iter()
            .rev()
            .find(|(d, _, s)| *d <= value_date && s != "estimation")
            .map_or(property.purchase_date, |(d, _, _)| *d);
        if value_source == "estimation" {
            let r = uncertainty(ix, anchor_date, value_date);
            low = Some((market_value as f64 * (1.0 - r)).round() as Cents);
            high = Some((market_value as f64 * (1.0 + r)).round() as Cents);
        }
        if property.purchase_date < ix.first_date() {
            notes.push(format!(
                "Les prix du marché ne remontent qu'à {} : l'évolution entre ton achat et cette date n'est pas prise en compte. Ajoute une estimation manuelle pour plus de précision.",
                ix.points[0].year
            ));
        }
        if ix.level == Level::Department {
            notes.push(
                "Pas assez de ventes dans ta commune : l'évolution est celle de tout le département.".into(),
            );
        }
    } else if property.property_type.housing().is_none() {
        notes.push(
            "Pas d'indice de marché pour ce type de bien : mets sa valeur à jour à la main.".into(),
        );
    } else if property.commune_code.is_empty() {
        notes.push("Choisis la commune du bien pour suivre l'évolution des prix du marché.".into());
    } else {
        notes.push(
            "Télécharge les prix du marché de ton département pour estimer la valeur actuelle."
                .into(),
        );
    }

    let median_value_cents = match (&index, property.surface_m2) {
        (Some(ix), Some(s)) => ix
            .points
            .last()
            .map(|p| (p.median_m2 * s * 100.0).round() as Cents),
        _ => None,
    };

    let loan_remaining = property.loan_remaining_cents(today);
    let loans: Vec<_> = property
        .loans
        .iter()
        .enumerate()
        .map(|(i, l)| crate::loan::summary(i, l, today))
        .collect();
    let gain = capital_gain(property, market_value, today);
    if property.property_type == PropertyType::Land && !gain.exempt {
        let base = gain.taxable_gain_cents as f64 * (1.0 - gain.ir_allowance_pct / 100.0) / 100.0;
        let extra = surtax(base).round() as i64;
        if extra > 0 {
            notes.push(format!(
                "Calculé pour un terrain à bâtir. S'il n'est pas constructible, compte environ {} de surtaxe en plus.",
                crate::salary::euros(extra * 100)
            ));
        }
    }
    if property.usage == Usage::Rental {
        notes.push(
            "Si le bien est loué meublé (LMNP), les amortissements déduits s'ajoutent à la plus-value pour les ventes depuis le 15 février 2025 : ce n'est pas compté ici, l'impôt réel serait plus élevé.".into(),
        );
    }

    PropertyReport {
        property: property.clone(),
        as_of: today,
        market_value_cents: market_value,
        value_source,
        value_date,
        low_cents: low,
        high_cents: high,
        median_value_cents,
        loan_remaining_cents: loan_remaining,
        loan_payment_cents: (!property.loans.is_empty())
            .then(|| property.loan_month(today).total_cents()),
        loan_month: property.loan_month(today),
        loans,
        net_value_cents: property.net_value_cents(market_value, today),
        gain,
        index,
        owner_gains: vec![],
        history,
        notes,
    }
}

/// First days of each month between two dates (to plot the loan decreasing).
pub fn month_starts(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let Some(mut d) = NaiveDate::from_ymd_opt(from.year(), from.month(), 1) else {
        return out;
    };
    while d <= to {
        if d >= from {
            out.push(d);
        }
        d = match d.checked_add_months(Months::new(1)) {
            Some(n) => n,
            None => break,
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn property() -> Property {
        Property {
            account_id: 1,
            property_type: PropertyType::Apartment,
            usage: Usage::SecondaryResidence,
            address: String::new(),
            commune_code: "35238".into(),
            commune_name: "Rennes".into(),
            surface_m2: Some(50.0),
            purchase_date: d("2015-06-15"),
            purchase_price_cents: 200_000_00,
            notary_fees_cents: 15_000_00,
            agency_fees_cents: 0,
            works_cents: 0,
            share_pct: 100.0,
            loans: vec![],
            acquisition: Default::default(),
        }
    }

    #[test]
    fn received_property_has_no_fee_allowance() {
        // received as a gift: only the deed costs actually paid count (no 7.5% flat rate)
        let mut p = property();
        p.usage = Usage::OccupiedByRelative;
        p.purchase_date = d("2024-01-01");
        p.notary_fees_cents = 3_000_00;
        p.agency_fees_cents = 0;
        p.works_cents = 0;
        p.acquisition = Acquisition::Donation;
        let g = capital_gain(&p, p.purchase_price_cents + 50_000_00, d("2026-01-01"));
        assert_eq!(g.tax_basis_cents, p.purchase_price_cents + 3_000_00);
        assert!(!g.exempt);
        p.acquisition = Acquisition::Purchase;
        let g = capital_gain(&p, p.purchase_price_cents + 50_000_00, d("2026-01-01"));
        assert_eq!(
            g.tax_basis_cents,
            (p.purchase_price_cents as f64 * 1.075).round() as Cents
        );
    }

    #[test]
    fn net_value_uses_share_and_loan() {
        let mut p = property();
        p.share_pct = 50.0;
        p.loans = vec![Loan::simple(100_000_00, 0.0, 100, d("2015-06-15"))];
        // 50 instalments paid: €50,000 left; (300,000 − 50,000) × 50%
        assert_eq!(p.net_value_cents(300_000_00, d("2019-08-15")), 125_000_00);
    }

    #[test]
    fn allowances_follow_the_law() {
        assert_eq!(ir_allowance(5), 0.0);
        assert!((ir_allowance(6) - 0.06).abs() < 1e-12);
        assert!((ir_allowance(21) - 0.96).abs() < 1e-12);
        assert_eq!(ir_allowance(22), 1.0);
        assert!((ps_allowance(21) - 0.264).abs() < 1e-12);
        assert!((ps_allowance(22) - 0.28).abs() < 1e-12);
        assert!((ps_allowance(29) - 0.91).abs() < 1e-12);
        assert_eq!(ps_allowance(30), 1.0);
        assert_eq!(full_years(d("2015-06-15"), d("2025-06-14")), 9);
        assert_eq!(full_years(d("2015-06-15"), d("2025-06-15")), 10);
    }

    #[test]
    fn surtax_smoothing() {
        assert_eq!(surtax(50_000.0), 0.0);
        assert!((surtax(55_000.0) - (1_100.0 - 250.0)).abs() < 1e-9);
        assert!((surtax(80_000.0) - 1_600.0).abs() < 1e-9);
        assert!((surtax(300_000.0) - 18_000.0).abs() < 1e-9);
    }

    #[test]
    fn flat_works_start_the_day_after_five_years() {
        // Audit of 2027-01-01, point A1.
        let mut p = property();
        p.purchase_price_cents = 200_000_00;
        p.purchase_date = d("2021-06-15");
        p.notary_fees_cents = 15_000_00;
        p.agency_fees_cents = 0;
        p.works_cents = 0;
        p.share_pct = 100.0;
        let g = capital_gain(&p, 300_000_00, d("2026-12-31"));
        assert_eq!(g.tax_basis_cents, 245_000_00);
        assert_eq!(
            (g.ir_cents, g.ps_cents, g.surtax_cents, g.total_tax_cents),
            (10_450_00, 9_460_00, 850_00, 20_760_00)
        );
        // Exactly five years: not yet; one day later: yes.
        let on = |s| capital_gain(&p, 300_000_00, d(s)).tax_basis_cents;
        assert_eq!(on("2026-06-15"), 215_000_00);
        assert_eq!(on("2026-06-16"), 245_000_00);
    }

    #[test]
    fn small_sales_are_exempt_per_owner() {
        // Point A2: a €14,000 car park, then €28,000 held by two.
        let mut p = property();
        p.property_type = PropertyType::Parking;
        p.purchase_price_cents = 8_000_00;
        p.purchase_date = d("2018-03-01");
        p.notary_fees_cents = 1_000_00;
        p.agency_fees_cents = 0;
        p.works_cents = 0;
        p.share_pct = 100.0;
        let today = d("2027-01-01");
        let g = capital_gain(&p, 14_000_00, today);
        assert_eq!(
            (g.total_tax_cents, g.exemption),
            (0, Some(Exemption::SmallSale))
        );
        assert!(capital_gain(&p, 15_000_01, today).total_tax_cents > 0);
        let g = capital_gain_shared(&p, 28_000_00, today, &[0.5, 0.5]);
        assert_eq!(
            (g.total_tax_cents, g.exemption),
            (0, Some(Exemption::SmallSale))
        );
        assert!(capital_gain(&p, 28_000_00, today).total_tax_cents > 0);
    }

    #[test]
    fn land_has_no_flat_works_nor_surtax() {
        // Point A3.
        let mut p = property();
        p.property_type = PropertyType::Land;
        p.purchase_price_cents = 100_000_00;
        p.purchase_date = d("2015-01-10");
        p.notary_fees_cents = 8_000_00;
        p.agency_fees_cents = 0;
        p.works_cents = 0;
        p.share_pct = 100.0;
        let today = d("2027-01-01");
        let g = capital_gain(&p, 300_000_00, today);
        assert_eq!(g.tax_basis_cents, 108_000_00);
        assert_eq!(
            (g.ir_cents, g.ps_cents, g.surtax_cents, g.total_tax_cents),
            (23_347_20, 29_754_62, 0, 53_101_82)
        );
        let r = report(&p, vec![(today, 300_000_00, "manual".into())], None, today);
        assert!(
            r.notes
                .iter()
                .any(|n| n.replace('\u{202f}', " ").contains("3 686 € de surtaxe")),
            "{:?}",
            r.notes
        );
    }

    #[test]
    fn surtax_threshold_belongs_to_each_owner() {
        // Point B1: €90,000 taxable for two, €45,000 each.
        let mut p = property();
        p.purchase_price_cents = 200_000_00;
        p.purchase_date = d("2024-01-10");
        p.notary_fees_cents = 15_000_00;
        p.agency_fees_cents = 0;
        p.works_cents = 0;
        p.share_pct = 100.0;
        let today = d("2027-01-01");
        assert_eq!(capital_gain(&p, 305_000_00, today).surtax_cents, 1_800_00);
        let g = capital_gain_shared(&p, 305_000_00, today, &[0.5, 0.5]);
        assert_eq!(g.taxable_gain_cents, 90_000_00);
        assert_eq!(
            (g.surtax_cents, g.ir_cents, g.ps_cents),
            (0, 17_100_00, 15_480_00)
        );
        // The per-owner reading is certain for co-owners only: the page says what
        // a single threshold would cost (90,000 × 2 % = 1,800 more).
        let note = per_owner_note(g.total_tax_cents, 34_380_00)
            .unwrap()
            .replace('\u{202f}', " ");
        assert!(note.contains("34 380 € au lieu de 32 580 €"), "{note}");
        assert_eq!(per_owner_note(32_580_00, 32_580_00), None);
    }

    #[test]
    fn capital_gain_secondary_residence() {
        let p = property();
        // sold for €300,000 after 10 full years
        let g = capital_gain(&p, 300_000_00, d("2025-07-01"));
        assert_eq!(g.years_held, 10);
        assert_eq!(g.gross_gain_cents, 85_000_00);
        // basis: 200,000 + max(15,000, 7.5%) + 15% flat works allowance = 245,000
        assert_eq!(g.tax_basis_cents, 245_000_00);
        assert_eq!(g.taxable_gain_cents, 55_000_00);
        // Income tax: 55,000 × (1 − 30%) × 19% = 7,315; social levies: 55,000 × (1 − 8.25%) × 17.2% = 8,679.55
        assert_eq!(g.ir_cents, 7_315_00);
        assert_eq!(g.ps_cents, 8_679_55);
        assert_eq!(g.surtax_cents, 0);
        assert_eq!(g.net_gain_cents, 85_000_00 - 7_315_00 - 8_679_55);
    }

    #[test]
    fn main_residence_is_exempt_and_share_applies() {
        let mut p = property();
        p.usage = Usage::MainResidence;
        p.share_pct = 50.0;
        let g = capital_gain(&p, 300_000_00, d("2017-01-01"));
        assert!(g.exempt);
        assert_eq!(g.total_tax_cents, 0);
        assert_eq!(g.sale_price_cents, 150_000_00);
        assert_eq!(g.net_gain_cents, 150_000_00 - 107_500_00);
    }

    fn stat(level: Level, code: &str, year: i32, sales: u32, median: f64) -> PriceStat {
        PriceStat {
            level,
            code: code.into(),
            name: code.into(),
            housing: HousingType::Apartment,
            year,
            sales,
            median_m2: median,
            q1_m2: median * 0.8,
            q3_m2: median * 1.2,
        }
    }

    #[test]
    fn index_prefers_commune_then_departement() {
        let stats = vec![
            stat(Level::Commune, "35238", 2022, 400, 3_000.0),
            stat(Level::Commune, "35238", 2023, 380, 3_300.0),
            stat(Level::Department, "35", 2022, 4_000, 2_500.0),
            stat(Level::Department, "35", 2023, 3_900, 2_600.0),
            stat(Level::Commune, "35001", 2022, 3, 2_000.0),
            stat(Level::Commune, "35001", 2023, 4, 2_200.0),
        ];
        let ix = MarketIndex::select(&stats, "35238", HousingType::Apartment).unwrap();
        assert_eq!(ix.level, Level::Commune);
        let ix = MarketIndex::select(&stats, "35001", HousingType::Apartment).unwrap();
        assert_eq!(ix.level, Level::Department);
        assert!(MarketIndex::select(&stats, "75056", HousingType::Apartment).is_none());

        // interpolation halfway between the two mid-years
        let (m, _) = ix.at(d("2022-12-31"));
        assert!((m - 2_550.0).abs() < 5.0, "{m}");
        assert_eq!(ix.at(d("2020-01-01")).0, 2_500.0);
        assert_eq!(ix.at(d("2030-01-01")).0, 2_600.0);
    }

    #[test]
    fn estimates_follow_market_from_last_anchor() {
        let stats = vec![
            stat(Level::Commune, "35238", 2021, 400, 3_000.0),
            stat(Level::Commune, "35238", 2022, 400, 3_300.0),
            stat(Level::Commune, "35238", 2023, 400, 3_630.0),
        ];
        let ix = MarketIndex::select(&stats, "35238", HousingType::Apartment).unwrap();
        let anchors = [
            Anchor {
                date: d("2021-07-01"),
                value_cents: 200_000_00,
            },
            // manual estimate: restart from there
            Anchor {
                date: d("2022-07-01"),
                value_cents: 250_000_00,
            },
        ];
        let pts = estimate_points(&anchors, &ix, d("2026-01-01"));
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0], (d("2022-07-01"), 220_000_00));
        assert_eq!(pts[1], (d("2023-07-01"), 275_000_00));

        // nothing in the future
        assert_eq!(estimate_points(&anchors, &ix, d("2023-01-01")).len(), 1);

        let r = uncertainty(&ix, d("2021-07-01"), d("2023-07-01"));
        assert!(r > 0.05 && r < 0.1, "{r}");
    }

    #[test]
    fn report_combines_everything() {
        let mut p = property();
        p.purchase_date = d("2021-07-01");
        p.loans = vec![Loan::simple(150_000_00, 2.0, 240, d("2021-07-01"))];
        let stats = vec![
            stat(Level::Commune, "35238", 2021, 400, 4_000.0),
            stat(Level::Commune, "35238", 2022, 400, 4_400.0),
        ];
        let ix = MarketIndex::select(&stats, "35238", HousingType::Apartment);
        let history = vec![
            (d("2021-07-01"), 200_000_00, "achat".to_string()),
            (d("2022-07-01"), 220_000_00, "estimation".to_string()),
        ];
        let r = report(&p, history, ix, d("2023-01-01"));
        assert_eq!(r.market_value_cents, 220_000_00);
        assert_eq!(r.value_source, "estimation");
        assert!(r.low_cents.unwrap() < 220_000_00 && r.high_cents.unwrap() > 220_000_00);
        assert_eq!(r.median_value_cents, Some(220_000_00)); // €4,400/m² × 50 m²
        assert!(r.loan_remaining_cents > 0 && r.loan_remaining_cents < 150_000_00);
        assert_eq!(r.net_value_cents, 220_000_00 - r.loan_remaining_cents);
    }

    #[test]
    fn month_starts_range() {
        let m = month_starts(d("2026-01-15"), d("2026-04-01"));
        assert_eq!(m, vec![d("2026-02-01"), d("2026-03-01"), d("2026-04-01")]);
    }
}
