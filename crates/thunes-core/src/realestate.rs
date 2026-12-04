//! Biens immobiliers : fiche du bien, crédit, estimation de valeur à partir des
//! prix du marché local (DVF) et plus-value potentielle.
//!
//! Conventions :
//! - les valorisations d'un bien (table `valuations`) sont la valeur de
//!   marché du bien ENTIER (100 %) ;
//! - le patrimoine compte `valeur × quote-part − capital restant dû × quote-part` ;
//! - le crédit saisi est le crédit total du bien, partagé selon la même quote-part.

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::dvf::{HousingType, Level, PriceStat};
use crate::error::{Error, Result};
use crate::model::Cents;

/// Nature du bien.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyType {
    Appartement,
    Maison,
    Terrain,
    Parking,
    Autre,
}

impl PropertyType {
    pub const ALL: [Self; 5] = [
        Self::Appartement,
        Self::Maison,
        Self::Terrain,
        Self::Parking,
        Self::Autre,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Appartement => "appartement",
            Self::Maison => "maison",
            Self::Terrain => "terrain",
            Self::Parking => "parking",
            Self::Autre => "autre",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }

    /// Type de logement à utiliser pour l'indice de prix, s'il y en a un.
    pub fn housing(self) -> Option<HousingType> {
        match self {
            Self::Appartement => Some(HousingType::Appartement),
            Self::Maison => Some(HousingType::Maison),
            _ => None,
        }
    }
}

/// Usage du bien : détermine la fiscalité de la plus-value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    ResidencePrincipale,
    ResidenceSecondaire,
    Locatif,
    /// Occupé gratuitement par un proche, typiquement l'usufruitier d'un bien
    /// reçu en nue-propriété. Ni résidence principale, ni revenu locatif.
    OccupeParUnProche,
}

impl Usage {
    pub const ALL: [Self; 4] = [
        Self::ResidencePrincipale,
        Self::ResidenceSecondaire,
        Self::Locatif,
        Self::OccupeParUnProche,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ResidencePrincipale => "residence_principale",
            Self::ResidenceSecondaire => "residence_secondaire",
            Self::Locatif => "locatif",
            Self::OccupeParUnProche => "occupe_par_un_proche",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.as_str() == s)
    }
}

/// Comment le bien est entré dans le patrimoine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Acquisition {
    #[default]
    Achat,
    /// Reçu par donation (y compris la nue-propriété, avec réserve d'usufruit).
    Donation,
    Succession,
}

impl Acquisition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Achat => "achat",
            Self::Donation => "donation",
            Self::Succession => "succession",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "donation" => Self::Donation,
            "succession" => Self::Succession,
            _ => Self::Achat,
        }
    }

    /// Acquisition à titre gratuit : pas de forfait de 7,5 % pour les frais.
    pub fn is_free(self) -> bool {
        self != Self::Achat
    }
}

/// Crédit immobilier amortissable à mensualités constantes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loan {
    pub amount_cents: Cents,
    /// Taux nominal annuel en %, ex. 3.45.
    pub rate_pct: f64,
    pub months: u32,
    /// Date de déblocage ; la première échéance tombe un mois plus tard.
    pub start_date: NaiveDate,
}

impl Loan {
    fn monthly_rate(&self) -> f64 {
        self.rate_pct / 100.0 / 12.0
    }

    /// Mensualité hors assurance, en centimes.
    pub fn payment_cents(&self) -> Cents {
        let p = self.amount_cents as f64;
        let n = self.months as f64;
        let r = self.monthly_rate();
        if self.months == 0 {
            return 0;
        }
        let m = if r == 0.0 {
            p / n
        } else {
            p * r / (1.0 - (1.0 + r).powf(-n))
        };
        m.round() as Cents
    }

    /// Nombre d'échéances payées à une date.
    pub fn payments_made(&self, date: NaiveDate) -> u32 {
        if date < self.start_date {
            return 0;
        }
        let mut months = (date.year() - self.start_date.year()) * 12 + date.month() as i32
            - self.start_date.month() as i32;
        if date.day() < self.start_date.day() {
            months -= 1;
        }
        (months.max(0) as u32).min(self.months)
    }

    /// Capital restant dû à une date (0 avant le déblocage et après la dernière échéance).
    pub fn remaining_cents(&self, date: NaiveDate) -> Cents {
        if date < self.start_date || self.months == 0 {
            return 0;
        }
        let k = self.payments_made(date);
        if k >= self.months {
            return 0;
        }
        let p = self.amount_cents as f64;
        let r = self.monthly_rate();
        let remaining = if r == 0.0 {
            p * (1.0 - k as f64 / self.months as f64)
        } else {
            let m = p * r / (1.0 - (1.0 + r).powf(-(self.months as f64)));
            p * (1.0 + r).powi(k as i32) - m * ((1.0 + r).powi(k as i32) - 1.0) / r
        };
        remaining.max(0.0).round() as Cents
    }

    /// Coût total des intérêts sur toute la durée.
    pub fn total_interest_cents(&self) -> Cents {
        self.payment_cents() * self.months as Cents - self.amount_cents
    }
}

/// Fiche d'un bien. Elle est rattachée à un compte de type « Immobilier ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    pub account_id: i64,
    pub property_type: PropertyType,
    pub usage: Usage,
    #[serde(default)]
    pub address: String,
    /// Code INSEE de la commune (vide si non renseigné).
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
    /// Quote-part détenue, en % (100 = seul propriétaire).
    pub share_pct: f64,
    pub loan: Option<Loan>,
    /// Achat, donation ou succession. Pour un bien reçu, `purchase_price_cents`
    /// est la valeur en pleine propriété retenue dans l'acte et
    /// `purchase_date` la date de l'acte ; les frais sont les droits et frais
    /// d'acte réellement payés.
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

    /// Valeur nette pour l'utilisateur : sa part du bien moins sa part du crédit.
    pub fn net_value_cents(&self, gross_value_cents: Cents, date: NaiveDate) -> Cents {
        let loan = self.loan.as_ref().map_or(0, |l| l.remaining_cents(date));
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
        if let Some(l) = &self.loan {
            if l.amount_cents <= 0 || l.months == 0 || l.months > 600 {
                return invalid(
                    "crédit : montant et durée doivent être renseignés (durée ≤ 50 ans)",
                );
            }
            if !(0.0..30.0).contains(&l.rate_pct) {
                return invalid("crédit : taux invalide");
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- estimation

/// Nombre minimal de ventes par an pour utiliser la commune plutôt que le département.
pub const MIN_COMMUNE_SALES: u32 = 10;
/// Marge d'incertitude propre au bien (état, étage, vue…), ajoutée à celle du marché.
const PROPERTY_UNCERTAINTY: f64 = 0.05;

/// Série annuelle de prix médians au m² utilisée comme indice.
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
    /// Date représentative de l'année (1er juillet).
    pub date: NaiveDate,
    pub median_m2: f64,
    pub sales: u32,
    /// Erreur-type relative de la médiane.
    pub rel_se: f64,
}

fn mid_year(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 7, 1).expect("date valide")
}

impl MarketIndex {
    /// Choisit l'échelle la plus fine fiable : la commune si elle a assez de
    /// ventes chaque année, sinon le département.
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
            let dep = crate::dvf::departement_of(commune_code)?;
            series(Level::Departement, &dep)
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
                    // Erreur-type de la médiane ≈ 1,2533 σ / √n, σ estimé par l'écart interquartile.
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
            .expect("indice non vide")
    }

    pub fn last_date(&self) -> NaiveDate {
        self.points.last().map(|p| p.date).expect("indice non vide")
    }

    /// Valeur de l'indice à une date : interpolation linéaire entre deux
    /// milieux d'année, valeur constante avant le premier et après le dernier.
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

/// Point d'appui de l'estimation : une valeur connue (achat ou saisie manuelle).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub date: NaiveDate,
    pub value_cents: Cents,
}

/// Valeurs estimées à générer : une par milieu d'année après chaque point
/// d'appui, en suivant l'évolution du marché local depuis le dernier point
/// d'appui connu. `anchors` doit être trié par date.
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

/// Fourchette relative (±) autour d'une estimation faite depuis `anchor_date`.
pub fn uncertainty(index: &MarketIndex, anchor_date: NaiveDate, date: NaiveDate) -> f64 {
    let (_, se_a) = index.at(anchor_date);
    let (_, se_b) = index.at(date);
    let market = 1.96 * (se_a * se_a + se_b * se_b).sqrt();
    (market * market + PROPERTY_UNCERTAINTY * PROPERTY_UNCERTAINTY).sqrt()
}

// ------------------------------------------------------------------ fiscalité

/// Taux de l'impôt sur le revenu applicable aux plus-values immobilières.
pub const IR_RATE: f64 = 0.19;
/// Prélèvements sociaux sur les plus-values immobilières (17,2 % en 2026 : la
/// hausse de CSG de la LFSS 2026 ne s'applique pas à l'immobilier).
pub const PS_RATE: f64 = 0.172;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CapitalGain {
    /// Toutes les valeurs ci-dessous sont pour la quote-part de l'utilisateur.
    pub sale_price_cents: Cents,
    /// Prix d'achat + frais réellement payés.
    pub total_cost_cents: Cents,
    /// Plus-value « économique » : prix de vente − coût total.
    pub gross_gain_cents: Cents,
    /// Prix d'acquisition retenu par le fisc (forfaits 7,5 % et 15 % si plus favorables).
    pub tax_basis_cents: Cents,
    /// Plus-value imposable avant abattements.
    pub taxable_gain_cents: Cents,
    pub years_held: u32,
    pub exempt: bool,
    pub ir_allowance_pct: f64,
    pub ps_allowance_pct: f64,
    pub ir_cents: Cents,
    pub ps_cents: Cents,
    pub surtax_cents: Cents,
    pub total_tax_cents: Cents,
    /// Ce qu'il resterait en poche : prix de vente − coût total − impôts.
    pub net_gain_cents: Cents,
}

/// Années pleines de détention.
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

/// Abattement pour durée de détention, impôt sur le revenu (exonération à 22 ans).
pub fn ir_allowance(years: u32) -> f64 {
    match years {
        0..=5 => 0.0,
        6..=21 => 0.06 * (years - 5) as f64,
        _ => 1.0,
    }
}

/// Abattement pour durée de détention, prélèvements sociaux (exonération à 30 ans).
pub fn ps_allowance(years: u32) -> f64 {
    match years {
        0..=5 => 0.0,
        6..=21 => 0.0165 * (years - 5) as f64,
        22 => 0.28,
        23..=29 => 0.28 + 0.09 * (years - 22) as f64,
        _ => 1.0,
    }
}

/// Surtaxe sur les plus-values imposables de plus de 50 000 € (art. 1609 nonies G du CGI),
/// avec le lissage à l'entrée de chaque tranche.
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

/// Plus-value si le bien était vendu à `sale_date` au prix `market_value_cents` (100 % du bien).
pub fn capital_gain(p: &Property, market_value_cents: Cents, sale_date: NaiveDate) -> CapitalGain {
    let share = p.share();
    capital_gain_part(p, market_value_cents, sale_date, share, share, share)
}

/// Plus-value d'une part du bien :
/// - `sale_fraction` : part du prix de vente qui revient au vendeur ;
/// - `price_fraction` : part du prix d'acquisition qui lui est attribuée ;
/// - `fees_fraction` : part des frais et travaux qu'il supporte.
///
/// Pour un nu-propriétaire qui vend avant l'extinction de l'usufruit, prix de
/// vente et prix d'acquisition sont ventilés selon le barème de l'art. 669, à
/// l'âge de l'usufruitier au jour de la vente et au jour de l'acquisition.
pub fn capital_gain_part(
    p: &Property,
    market_value_cents: Cents,
    sale_date: NaiveDate,
    sale_fraction: f64,
    price_fraction: f64,
    fees_fraction: f64,
) -> CapitalGain {
    let scale = |c: Cents, f: f64| (c as f64 * f).round() as Cents;
    let years = full_years(p.purchase_date, sale_date);

    let sale = scale(market_value_cents, sale_fraction);
    let cost = scale(p.purchase_price_cents, price_fraction)
        + scale(p.notary_fees_cents + p.agency_fees_cents + p.works_cents, fees_fraction);
    let price = p.purchase_price_cents as f64 * price_fraction;
    // Frais d'acquisition : réels ou forfait 7,5 % du prix. Le forfait est
    // réservé aux achats : pour un bien reçu, seuls comptent les droits et
    // frais d'acte réellement payés.
    let real_fees = (p.notary_fees_cents + p.agency_fees_cents) as f64 * fees_fraction;
    let fees = if p.acquisition.is_free() { real_fees } else { real_fees.max(price * 0.075) };
    // Travaux : réels, ou forfait 15 % après 5 ans de détention.
    let real_works = p.works_cents as f64 * fees_fraction;
    let works = if years > 5 { real_works.max(price * 0.15) } else { real_works };
    let basis = (price + fees + works).round() as Cents;
    let taxable = (sale - basis).max(0);
    let exempt = p.usage == Usage::ResidencePrincipale;
    let (ir_a, ps_a) = (ir_allowance(years), ps_allowance(years));
    let (ir, ps, sur) = if exempt || taxable == 0 {
        (0, 0, 0)
    } else {
        let base_ir = taxable as f64 * (1.0 - ir_a);
        let base_ps = taxable as f64 * (1.0 - ps_a);
        (
            (base_ir * IR_RATE).round() as Cents,
            (base_ps * PS_RATE).round() as Cents,
            (surtax(base_ir / 100.0) * 100.0).round() as Cents,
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
        ir_allowance_pct: ir_a * 100.0,
        ps_allowance_pct: ps_a * 100.0,
        ir_cents: ir,
        ps_cents: ps,
        surtax_cents: sur,
        total_tax_cents: total_tax,
        net_gain_cents: sale - cost - total_tax,
    }
}

// -------------------------------------------------------------------- rapport

/// Plus-value d'un titulaire en cas de vente d'un bien démembré.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OwnerGain {
    pub person_id: i64,
    pub right: crate::people::Right,
    /// Part du prix de vente qui lui revient (0..1).
    pub sale_fraction: f64,
    pub gain: CapitalGain,
}

/// Tout ce que l'écran d'un bien affiche.
#[derive(Debug, Clone, Serialize)]
pub struct PropertyReport {
    pub property: Property,
    pub as_of: NaiveDate,
    /// Valeur de marché actuelle du bien entier.
    pub market_value_cents: Cents,
    /// Origine de cette valeur : « achat », « manual » ou « estimation ».
    pub value_source: String,
    pub value_date: NaiveDate,
    pub low_cents: Option<Cents>,
    pub high_cents: Option<Cents>,
    /// Estimation indépendante : prix médian au m² actuel × surface.
    pub median_value_cents: Option<Cents>,
    pub loan_remaining_cents: Cents,
    pub loan_payment_cents: Option<Cents>,
    /// Part de l'utilisateur : (valeur − crédit) × quote-part.
    pub net_value_cents: Cents,
    pub gain: CapitalGain,
    pub index: Option<MarketIndex>,
    /// Bien démembré dont l'usufruit court encore : plus-value de chaque
    /// nu-propriétaire (ou plein propriétaire) suivi en cas de vente aujourd'hui.
    #[serde(default)]
    pub owner_gains: Vec<OwnerGain>,
    /// Points de la courbe de valeur (bien entier) : date, valeur, source.
    pub history: Vec<(NaiveDate, Cents, String)>,
    pub notes: Vec<String>,
}

/// Prend la dernière valeur connue (achat, manuelle ou estimée) et calcule le reste.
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

    // Fourchette : seulement pour une estimation de marché.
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
        if ix.level == Level::Departement {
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

    let loan_remaining = property
        .loan
        .as_ref()
        .map_or(0, |l| l.remaining_cents(today));
    let gain = capital_gain(property, market_value, today);
    if property.usage == Usage::Locatif {
        notes.push(
            "Si le bien est loué meublé (LMNP), les amortissements déduits sont réintégrés dans la plus-value depuis 2025 : ce n'est pas pris en compte ici.".into(),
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
        loan_payment_cents: property.loan.as_ref().map(|l| l.payment_cents()),
        net_value_cents: property.net_value_cents(market_value, today),
        gain,
        index,
        owner_gains: vec![],
        history,
        notes,
    }
}

/// Premiers jours de chaque mois entre deux dates (pour tracer la baisse du crédit).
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
            property_type: PropertyType::Appartement,
            usage: Usage::ResidenceSecondaire,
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
            loan: None,
            acquisition: Default::default(),
        }
    }

    #[test]
    fn loan_amortization() {
        let l = Loan {
            amount_cents: 200_000_00,
            rate_pct: 3.0,
            months: 240,
            start_date: d("2020-01-15"),
        };
        // mensualité classique : 1 109,20 €
        assert_eq!(l.payment_cents(), 1_109_20);
        assert_eq!(l.remaining_cents(d("2020-01-01")), 0);
        assert_eq!(l.remaining_cents(d("2020-01-15")), 200_000_00);
        assert_eq!(l.payments_made(d("2020-02-14")), 0);
        assert_eq!(l.payments_made(d("2020-02-15")), 1);
        // après 10 ans (120 échéances) : ~114 880 €
        let r = l.remaining_cents(d("2030-01-15"));
        assert!((r - 114_880_00).abs() < 100_00, "{r}");
        assert_eq!(l.remaining_cents(d("2040-01-15")), 0);

        let zero = Loan {
            amount_cents: 12_000_00,
            rate_pct: 0.0,
            months: 12,
            start_date: d("2020-01-01"),
        };
        assert_eq!(zero.payment_cents(), 1_000_00);
        assert_eq!(zero.remaining_cents(d("2020-07-01")), 6_000_00);
    }

    #[test]
    fn received_property_has_no_fee_allowance() {
        // reçu par donation : seuls les frais d'acte réellement payés comptent (pas de forfait 7,5 %)
        let mut p = property();
        p.usage = Usage::OccupeParUnProche;
        p.purchase_date = d("2024-01-01");
        p.notary_fees_cents = 3_000_00;
        p.agency_fees_cents = 0;
        p.works_cents = 0;
        p.acquisition = Acquisition::Donation;
        let g = capital_gain(&p, p.purchase_price_cents + 50_000_00, d("2026-01-01"));
        assert_eq!(g.tax_basis_cents, p.purchase_price_cents + 3_000_00);
        assert!(!g.exempt);
        p.acquisition = Acquisition::Achat;
        let g = capital_gain(&p, p.purchase_price_cents + 50_000_00, d("2026-01-01"));
        assert_eq!(g.tax_basis_cents, (p.purchase_price_cents as f64 * 1.075).round() as Cents);
    }

    #[test]
    fn net_value_uses_share_and_loan() {
        let mut p = property();
        p.share_pct = 50.0;
        p.loan = Some(Loan {
            amount_cents: 100_000_00,
            rate_pct: 0.0,
            months: 100,
            start_date: d("2015-06-15"),
        });
        // 50 échéances payées : reste 50 000 € ; (300 000 − 50 000) × 50 %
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
    fn capital_gain_secondary_residence() {
        let p = property();
        // vendu 300 000 € après 10 ans pleins
        let g = capital_gain(&p, 300_000_00, d("2025-07-01"));
        assert_eq!(g.years_held, 10);
        assert_eq!(g.gross_gain_cents, 85_000_00);
        // base : 200 000 + max(15 000, 7,5 %) + forfait travaux 15 % = 245 000
        assert_eq!(g.tax_basis_cents, 245_000_00);
        assert_eq!(g.taxable_gain_cents, 55_000_00);
        // IR : 55 000 × (1 − 30 %) × 19 % = 7 315 ; PS : 55 000 × (1 − 8,25 %) × 17,2 % = 8 679,55
        assert_eq!(g.ir_cents, 7_315_00);
        assert_eq!(g.ps_cents, 8_679_55);
        assert_eq!(g.surtax_cents, 0);
        assert_eq!(g.net_gain_cents, 85_000_00 - 7_315_00 - 8_679_55);
    }

    #[test]
    fn main_residence_is_exempt_and_share_applies() {
        let mut p = property();
        p.usage = Usage::ResidencePrincipale;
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
            housing: HousingType::Appartement,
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
            stat(Level::Departement, "35", 2022, 4_000, 2_500.0),
            stat(Level::Departement, "35", 2023, 3_900, 2_600.0),
            stat(Level::Commune, "35001", 2022, 3, 2_000.0),
            stat(Level::Commune, "35001", 2023, 4, 2_200.0),
        ];
        let ix = MarketIndex::select(&stats, "35238", HousingType::Appartement).unwrap();
        assert_eq!(ix.level, Level::Commune);
        let ix = MarketIndex::select(&stats, "35001", HousingType::Appartement).unwrap();
        assert_eq!(ix.level, Level::Departement);
        assert!(MarketIndex::select(&stats, "75056", HousingType::Appartement).is_none());

        // interpolation à mi-chemin entre les deux milieux d'année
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
        let ix = MarketIndex::select(&stats, "35238", HousingType::Appartement).unwrap();
        let anchors = [
            Anchor {
                date: d("2021-07-01"),
                value_cents: 200_000_00,
            },
            // estimation manuelle : on repart de là
            Anchor {
                date: d("2022-07-01"),
                value_cents: 250_000_00,
            },
        ];
        let pts = estimate_points(&anchors, &ix, d("2026-01-01"));
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0], (d("2022-07-01"), 220_000_00));
        assert_eq!(pts[1], (d("2023-07-01"), 275_000_00));

        // rien dans le futur
        assert_eq!(estimate_points(&anchors, &ix, d("2023-01-01")).len(), 1);

        let r = uncertainty(&ix, d("2021-07-01"), d("2023-07-01"));
        assert!(r > 0.05 && r < 0.1, "{r}");
    }

    #[test]
    fn report_combines_everything() {
        let mut p = property();
        p.purchase_date = d("2021-07-01");
        p.loan = Some(Loan {
            amount_cents: 150_000_00,
            rate_pct: 2.0,
            months: 240,
            start_date: d("2021-07-01"),
        });
        let stats = vec![
            stat(Level::Commune, "35238", 2021, 400, 4_000.0),
            stat(Level::Commune, "35238", 2022, 400, 4_400.0),
        ];
        let ix = MarketIndex::select(&stats, "35238", HousingType::Appartement);
        let history = vec![
            (d("2021-07-01"), 200_000_00, "achat".to_string()),
            (d("2022-07-01"), 220_000_00, "estimation".to_string()),
        ];
        let r = report(&p, history, ix, d("2023-01-01"));
        assert_eq!(r.market_value_cents, 220_000_00);
        assert_eq!(r.value_source, "estimation");
        assert!(r.low_cents.unwrap() < 220_000_00 && r.high_cents.unwrap() > 220_000_00);
        assert_eq!(r.median_value_cents, Some(220_000_00)); // 4 400 €/m² × 50 m²
        assert!(r.loan_remaining_cents > 0 && r.loan_remaining_cents < 150_000_00);
        assert_eq!(r.net_value_cents, 220_000_00 - r.loan_remaining_cents);
    }

    #[test]
    fn month_starts_range() {
        let m = month_starts(d("2026-01-15"), d("2026-04-01"));
        assert_eq!(m, vec![d("2026-02-01"), d("2026-03-01"), d("2026-04-01")]);
    }
}
