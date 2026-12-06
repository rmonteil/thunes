//! Lignes de bourse (PEA, PEA-PME, compte-titres) : titres identifiés par leur
//! ISIN, quantités et prix de revient, opérations (achats, ventes, dividendes),
//! cours en euros et répartition par pays, secteur et frais.
//!
//! Tout est facultatif : un compte sans ligne garde sa valeur saisie à la main.
//! Dès qu'il a des lignes, sa valeur du jour = quantités × derniers cours + espèces.

pub mod boursobank;
pub mod catalog;
pub mod perf;

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::model::{AccountKind, Cents};

/// Source des valeurs de compte calculées depuis les lignes.
pub const VALUE_SOURCE: &str = "lignes";
/// Clé de la série du MSCI World dans le cache des cours (ETF iShares Core MSCI World, en euros).
pub const MSCI_WORLD: &str = "MSCI_WORLD";

/// Comptes qui peuvent avoir des lignes.
pub fn supports_positions(kind: AccountKind) -> bool {
    matches!(
        kind,
        AccountKind::Pea | AccountKind::PeaPme | AccountKind::Cto
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SecKind {
    Etf,
    Action,
    Fonds,
    Obligation,
    #[default]
    Autre,
}

impl SecKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Etf => "etf",
            Self::Action => "action",
            Self::Fonds => "fonds",
            Self::Obligation => "obligation",
            Self::Autre => "autre",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "etf" => Self::Etf,
            "action" => Self::Action,
            "fonds" => Self::Fonds,
            "obligation" => Self::Obligation,
            _ => Self::Autre,
        }
    }
    /// Un fonds (ETF, OPCVM) : sa répartition est celle de son indice.
    pub fn is_fund(self) -> bool {
        matches!(self, Self::Etf | Self::Fonds)
    }
}

/// Fiche d'un titre. Les champs facultatifs viennent du catalogue intégré, de la
/// recherche de cours, ou de l'utilisateur (qui a toujours le dernier mot).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Security {
    pub isin: String,
    pub name: String,
    /// Symbole chez le fournisseur de cours (ex. « CW8.PA »).
    pub symbol: Option<String>,
    /// Devise de cotation (les cours stockés sont toujours en euros).
    pub currency: String,
    pub kind: SecKind,
    /// Indice suivi par un fonds (code de `catalog::INDICES`).
    pub index_code: Option<String>,
    /// Pays (code ISO à 2 lettres) d'une action.
    pub country: Option<String>,
    /// Secteur d'une action (code de `catalog::SECTORS`).
    pub sector: Option<String>,
    /// Frais courants annuels d'un fonds (0.0012 = 0,12 %).
    pub ter: Option<f64>,
    /// Éligible au PEA (indicatif).
    pub pea: Option<bool>,
}

impl Security {
    /// Fiche minimale d'un titre inconnu.
    pub fn unknown(isin: &str, name: &str) -> Self {
        Self {
            isin: isin.to_owned(),
            name: if name.trim().is_empty() {
                isin.to_owned()
            } else {
                name.trim().to_owned()
            },
            symbol: None,
            currency: "EUR".into(),
            kind: SecKind::Autre,
            index_code: None,
            country: None,
            sector: None,
            ter: None,
            pea: None,
        }
    }
}

/// Ligne d'un compte : quantité détenue et prix de revient unitaire (frais compris).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub id: i64,
    pub account_id: i64,
    pub isin: String,
    pub quantity: f64,
    /// Prix de revient unitaire en euros (PRU), s'il est connu.
    pub pru: Option<f64>,
    /// saisie | operations | import
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxKind {
    Achat,
    Vente,
    /// Dividende ou coupon (net versé sur le compte).
    Dividende,
}

impl TxKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Achat => "achat",
            Self::Vente => "vente",
            Self::Dividende => "dividende",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "achat" => Some(Self::Achat),
            "vente" => Some(Self::Vente),
            "dividende" => Some(Self::Dividende),
            _ => None,
        }
    }
}

/// Opération sur un titre : achat, vente ou dividende. Les dividendes servent
/// au suivi des revenus passifs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecTx {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub account_id: i64,
    pub isin: String,
    /// Nom du titre tel qu'écrit sur le document.
    pub name: String,
    pub date: NaiveDate,
    pub kind: TxKind,
    /// Titres achetés, vendus, ou détenus au détachement du dividende.
    pub quantity: f64,
    /// Cours d'exécution en euros.
    pub unit_price: Option<f64>,
    /// Montant brut (avant frais, ou dividende brut).
    pub gross_cents: Option<Cents>,
    /// Courtage et taxes sur la transaction.
    pub fees_cents: Cents,
    /// Prélèvements sur un dividende (retenue à la source, acompte d'impôt, prélèvements sociaux).
    pub tax_cents: Cents,
    /// Montant débité (achat) ou crédité (vente, dividende) sur le compte.
    pub net_cents: Cents,
    /// Référence unique (numéro d'ordre, ou empreinte du document).
    pub reference: String,
    pub source: String,
}

// ------------------------------------------------------------------ ISIN

/// Vérifie un code ISIN : 2 lettres de pays, 9 caractères, 1 chiffre de contrôle (Luhn).
pub fn isin_valid(isin: &str) -> bool {
    let s = isin.trim().to_ascii_uppercase();
    let b = s.as_bytes();
    if b.len() != 12
        || !b[..2].iter().all(u8::is_ascii_alphabetic)
        || !b[2..11].iter().all(u8::is_ascii_alphanumeric)
        || !b[11].is_ascii_digit()
    {
        return false;
    }
    let mut digits = Vec::with_capacity(24);
    for &c in b {
        if c.is_ascii_digit() {
            digits.push(c - b'0');
        } else {
            let v = c - b'A' + 10;
            digits.push(v / 10);
            digits.push(v % 10);
        }
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            let d = d as u32;
            if i % 2 == 1 {
                let x = d * 2;
                x / 10 + x % 10
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

/// ISIN en majuscules sans espaces, ou une explication si le code est faux.
pub fn normalize_isin(raw: &str) -> Result<String, String> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    if s.len() != 12 {
        return Err(format!(
            "un code ISIN a 12 caractères (2 lettres puis 10 chiffres ou lettres) : « {s} » en a {}",
            s.len()
        ));
    }
    if !isin_valid(&s) {
        return Err(format!(
            "« {s} » n'est pas un code ISIN valide : vérifie chaque caractère (le dernier chiffre sert de contrôle)"
        ));
    }
    Ok(s)
}

// ------------------------------------------------------------------ positions

/// Quantité et prix de revient unitaire d'un titre, d'après ses opérations
/// (méthode du prix moyen pondéré, frais d'achat compris).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Holding {
    pub quantity: f64,
    pub pru: Option<f64>,
}

pub fn holdings_from_txs(txs: &[SecTx]) -> BTreeMap<String, Holding> {
    let mut sorted: Vec<&SecTx> = txs.iter().collect();
    sorted
        .sort_by(|a, b| (a.date, a.kind != TxKind::Achat).cmp(&(b.date, b.kind != TxKind::Achat)));
    let mut acc: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for t in sorted {
        let e = acc.entry(t.isin.clone()).or_insert((0.0, 0.0));
        match t.kind {
            TxKind::Achat => {
                e.0 += t.quantity;
                e.1 += t.net_cents as f64 / 100.0;
            }
            TxKind::Vente => {
                let pru = if e.0 > 0.0 { e.1 / e.0 } else { 0.0 };
                let q = t.quantity.min(e.0);
                e.0 -= q;
                e.1 -= pru * q;
                if e.0 < 1e-9 {
                    *e = (0.0, 0.0);
                }
            }
            TxKind::Dividende => {}
        }
    }
    acc.into_iter()
        .map(|(isin, (q, cost))| {
            (
                isin,
                Holding {
                    quantity: round_qty(q),
                    pru: (q > 1e-9).then(|| cost / q),
                },
            )
        })
        .collect()
}

/// Quantités à 6 décimales (fractions de parts) pour éviter les 0,99999…
pub fn round_qty(q: f64) -> f64 {
    (q * 1e6).round() / 1e6
}

// ------------------------------------------------------------------ cours

/// Cours en euros par titre et par jour.
#[derive(Debug, Default, Clone)]
pub struct Prices {
    pub by_isin: HashMap<String, BTreeMap<NaiveDate, (f64, String)>>,
}

impl Prices {
    /// Dernier cours connu au plus tard à `date`, avec sa date et sa source.
    pub fn at(&self, isin: &str, date: NaiveDate) -> Option<(NaiveDate, f64, &str)> {
        self.by_isin
            .get(isin)?
            .range(..=date)
            .next_back()
            .map(|(d, (p, s))| (*d, *p, s.as_str()))
    }
    pub fn series(&self, isin: &str) -> BTreeMap<NaiveDate, f64> {
        self.by_isin
            .get(isin)
            .map(|m| m.iter().map(|(d, (p, _))| (*d, *p)).collect())
            .unwrap_or_default()
    }
    pub fn last_date(&self, isin: &str) -> Option<NaiveDate> {
        self.by_isin.get(isin)?.keys().next_back().copied()
    }
}

/// Une ligne valorisée.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LineView {
    pub position: Position,
    pub security: Security,
    pub price: Option<f64>,
    pub price_date: Option<NaiveDate>,
    /// marche | operation | releve | manuel | pru (cours manquant : prix de revient retenu)
    pub price_source: Option<String>,
    pub value_cents: Cents,
    pub cost_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
    pub gain_pct: Option<f64>,
    /// Part de la ligne dans le compte (espèces comprises).
    pub weight: f64,
    /// Cours de plus de 7 jours (ou manquant).
    pub stale: bool,
    /// Dividendes nets reçus sur ce titre (opérations importées).
    pub dividends_cents: Cents,
    /// Titre coté dans une autre devise : cours dans cette devise (`security.currency`).
    pub native_price: Option<f64>,
    /// Part de la plus-value due au change depuis les achats (voir `apply_fx`).
    pub fx_effect_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PositionsView {
    pub account_id: i64,
    pub lines: Vec<LineView>,
    pub cash_cents: Cents,
    pub total_cents: Cents,
    pub cost_cents: Option<Cents>,
    pub gain_cents: Option<Cents>,
    /// Date du cours le plus ancien utilisé.
    pub oldest_price: Option<NaiveDate>,
    pub missing_prices: Vec<String>,
    pub txs: usize,
    pub dividends_cents: Cents,
}

pub fn value_positions(
    account_id: i64,
    positions: &[Position],
    securities: &HashMap<String, Security>,
    prices: &Prices,
    cash_cents: Cents,
    txs: &[SecTx],
    today: NaiveDate,
) -> PositionsView {
    let mut lines = vec![];
    let mut missing = vec![];
    let mut oldest: Option<NaiveDate> = None;
    for p in positions.iter().filter(|p| p.quantity > 0.0) {
        let security = securities
            .get(&p.isin)
            .cloned()
            .unwrap_or_else(|| Security::unknown(&p.isin, ""));
        let (price, date, source) = match prices.at(&p.isin, today) {
            Some((d, px, s)) => (Some(px), Some(d), Some(s.to_owned())),
            None => {
                missing.push(p.isin.clone());
                (p.pru, None, p.pru.map(|_| "pru".to_owned()))
            }
        };
        if let Some(d) = date {
            oldest = Some(oldest.map_or(d, |o: NaiveDate| o.min(d)));
        }
        let value = price.map_or(0, |px| (px * p.quantity * 100.0).round() as Cents);
        let cost = p.pru.map(|pru| (pru * p.quantity * 100.0).round() as Cents);
        let dividends = txs
            .iter()
            .filter(|t| t.isin == p.isin && t.kind == TxKind::Dividende)
            .map(|t| t.net_cents)
            .sum();
        lines.push(LineView {
            stale: date.is_none_or(|d| (today - d).num_days() > 7),
            position: p.clone(),
            security,
            price,
            price_date: date,
            price_source: source,
            value_cents: value,
            cost_cents: cost,
            gain_cents: cost.map(|c| value - c),
            gain_pct: cost
                .filter(|c| *c > 0)
                .map(|c| (value - c) as f64 / c as f64),
            weight: 0.0,
            dividends_cents: dividends,
            native_price: None,
            fx_effect_cents: None,
        });
    }
    let total: Cents = lines.iter().map(|l| l.value_cents).sum::<Cents>() + cash_cents;
    for l in &mut lines {
        l.weight = if total > 0 {
            l.value_cents as f64 / total as f64
        } else {
            0.0
        };
    }
    lines.sort_by_key(|l| std::cmp::Reverse(l.value_cents));
    let cost = (!lines.is_empty() && lines.iter().all(|l| l.cost_cents.is_some()))
        .then(|| lines.iter().filter_map(|l| l.cost_cents).sum::<Cents>());
    let invested_value: Cents = lines.iter().map(|l| l.value_cents).sum();
    PositionsView {
        account_id,
        cash_cents,
        total_cents: total,
        gain_cents: cost.map(|c| invested_value - c),
        cost_cents: cost,
        oldest_price: oldest,
        missing_prices: missing,
        txs: txs.len(),
        dividends_cents: txs
            .iter()
            .filter(|t| t.kind == TxKind::Dividende)
            .map(|t| t.net_cents)
            .sum(),
        lines,
    }
}

/// Titres cotés en devise : cours dans leur devise (cours en euros × taux BCE
/// du jour du cours) et effet de change depuis les achats. Les achats connus
/// (avis d'opéré) donnent le taux moyen d'achat, pondéré par les quantités :
/// effet = quantité × cours en devise × (€ pour 1 unité aujourd'hui − à l'achat).
pub fn apply_fx(view: &mut PositionsView, txs: &[SecTx], fx: &crate::fx::FxTable) {
    for l in &mut view.lines {
        let cur = l.security.currency.as_str();
        if !crate::fx::is_foreign(cur) || l.price_source.as_deref() == Some("pru") {
            continue;
        }
        let (Some(price), Some(date)) = (l.price, l.price_date) else {
            continue;
        };
        let Some(e_now) = fx.eur_per_unit(cur, date) else {
            continue;
        };
        let native = price / e_now;
        l.native_price = Some(native);
        let buys: Vec<(f64, f64)> = txs
            .iter()
            .filter(|t| t.isin == l.position.isin && t.kind == TxKind::Achat && t.quantity > 0.0)
            .filter_map(|t| fx.eur_per_unit(cur, t.date).map(|e| (t.quantity, e)))
            .collect();
        let qty: f64 = buys.iter().map(|b| b.0).sum();
        if qty > 0.0 {
            let e_buy = buys.iter().map(|(q, e)| q * e).sum::<f64>() / qty;
            l.fx_effect_cents =
                Some((l.position.quantity * native * (e_now - e_buy) * 100.0).round() as Cents);
        }
    }
}

/// Frais annuels moyens d'un compte d'après ses lignes : frais courants de chaque
/// fonds pondérés par son poids dans le compte (espèces comprises, sans frais),
/// une action détenue en direct ne coûtant rien chaque année. `None` sans ligne,
/// ou si un fonds a des frais inconnus (l'estimation serait trop basse).
pub fn line_fee(view: &PositionsView) -> Option<f64> {
    let held: Vec<&LineView> = view.lines.iter().filter(|l| l.value_cents > 0).collect();
    if held.is_empty() {
        return None;
    }
    let mut fee = 0.0;
    for l in held {
        if l.security.kind.is_fund() {
            fee += l.weight * l.security.ter?;
        }
    }
    Some(fee)
}

// ------------------------------------------------------------------ répartition

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Slice {
    pub code: String,
    pub label: String,
    pub value_cents: Cents,
    pub share: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FundFees {
    /// Frais courants moyens des fonds, pondérés par leur valeur.
    pub weighted_ter: Option<f64>,
    pub annual_cents: Cents,
    /// Valeur des fonds dont les frais sont inconnus.
    pub unknown_cents: Cents,
    /// Fonds les plus chers (frais ≥ 0,5 %).
    pub expensive: Vec<(String, f64)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Allocation {
    pub total_cents: Cents,
    pub lines: usize,
    pub accounts: usize,
    pub countries: Vec<Slice>,
    pub regions: Vec<Slice>,
    pub sectors: Vec<Slice>,
    pub kinds: Vec<Slice>,
    pub fees: FundFees,
    /// Part de la valeur dont la répartition est connue (le reste : « Non renseigné »).
    pub known_share: f64,
    /// Plus grosse ligne et son poids (alerte de concentration au-delà de 20 % pour une action).
    pub top_line: Option<(String, f64)>,
}

/// Répartition de lignes valorisées, chacune pondérée (part du périmètre choisi).
pub fn allocation(lines: &[(f64, &LineView)], accounts: usize) -> Allocation {
    let mut countries: HashMap<String, f64> = HashMap::new();
    let mut sectors: HashMap<String, f64> = HashMap::new();
    let mut kinds: HashMap<String, f64> = HashMap::new();
    let (mut total, mut known) = (0.0, 0.0);
    let (mut ter_value, mut ter_sum, mut unknown_ter) = (0.0, 0.0, 0.0);
    let mut expensive = vec![];
    let mut top: Option<(String, f64)> = None;
    for &(w, l) in lines {
        let v = l.value_cents as f64 * w;
        if v <= 0.0 {
            continue;
        }
        total += v;
        *kinds
            .entry(l.security.kind.as_str().to_owned())
            .or_default() += v;
        let (c, s, k) = catalog::breakdown(&l.security);
        if k {
            known += v;
        }
        for (code, share) in c {
            *countries.entry(code).or_default() += v * share;
        }
        for (code, share) in s {
            *sectors.entry(code).or_default() += v * share;
        }
        if l.security.kind.is_fund() {
            match l.security.ter {
                Some(t) => {
                    ter_value += v;
                    ter_sum += v * t;
                    if t >= 0.005 {
                        expensive.push((l.security.name.clone(), t));
                    }
                }
                None => unknown_ter += v,
            }
        }
        if l.security.kind == SecKind::Action && top.as_ref().is_none_or(|t| v > t.1) {
            top = Some((l.security.name.clone(), v));
        }
    }
    let slices = |m: HashMap<String, f64>, label: fn(&str) -> String| -> Vec<Slice> {
        let mut out: Vec<Slice> = m
            .into_iter()
            .filter(|(_, v)| *v >= 0.5)
            .map(|(code, v)| Slice {
                label: label(&code),
                code,
                value_cents: v.round() as Cents,
                share: if total > 0.0 { v / total } else { 0.0 },
            })
            .collect();
        out.sort_by(|a, b| {
            b.value_cents
                .cmp(&a.value_cents)
                .then(a.label.cmp(&b.label))
        });
        out
    };
    let mut regions: HashMap<String, f64> = HashMap::new();
    for (code, v) in &countries {
        *regions
            .entry(catalog::region_of(code).to_owned())
            .or_default() += v;
    }
    expensive.sort_by(|a, b| b.1.total_cmp(&a.1));
    expensive.dedup();
    Allocation {
        total_cents: total.round() as Cents,
        lines: lines.len(),
        accounts,
        countries: slices(countries, catalog::country_label),
        regions: slices(regions, catalog::region_label),
        sectors: slices(sectors, catalog::sector_label),
        kinds: slices(kinds, |k| catalog::kind_label(k).to_owned()),
        fees: FundFees {
            weighted_ter: (ter_value > 0.0).then(|| ter_sum / ter_value),
            annual_cents: ter_sum.round() as Cents,
            unknown_cents: unknown_ter.round() as Cents,
            expensive,
        },
        known_share: if total > 0.0 { known / total } else { 0.0 },
        top_line: top.map(|(n, v)| (n, if total > 0.0 { v / total } else { 0.0 })),
    }
}

#[cfg(test)]
mod tests;
