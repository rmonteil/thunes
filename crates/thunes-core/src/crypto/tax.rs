//! Moteur du portefeuille crypto : transferts entre plateformes, positions,
//! valeur dans le temps et plus-values selon l'article 150 VH bis du CGI.
//!
//! Méthode française du « prix total d'acquisition » (formulaire 2086) :
//! à chaque cession contre de la monnaie (ou paiement en crypto),
//!
//! ```text
//! plus-value = prix de cession net de frais
//!            − prix total d'acquisition net × prix de cession / valeur globale du portefeuille
//! ```
//!
//! Le portefeuille est global : toutes les plateformes et portefeuilles
//! personnels comptent. Les échanges crypto contre crypto (stablecoins
//! compris) et les transferts entre ses propres comptes ne sont pas imposables.
//! Le prix total d'acquisition baisse, après chaque cession, de la « fraction
//! de capital initial » qu'elle contenait.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::prices::Prices;
use super::{Class, PERSONAL, Tx, TxKind, is_fiat};
use crate::model::Cents;

/// Seuil d'exonération : total des cessions de l'année (article 150 VH bis, II-B).
pub const EXEMPTION_THRESHOLD_CENTS: Cents = 305_00;
/// Impôt sur le revenu au prélèvement forfaitaire unique.
pub const IR_RATE: f64 = 0.128;

/// Prélèvements sociaux sur les revenus du patrimoine de l'année.
/// 17,2 % jusqu'aux revenus 2024 ; 18,6 % à partir des revenus 2025 (LFSS 2026,
/// contribution financière pour l'autonomie de 1,4 point).
pub fn social_rate(year: i32) -> f64 {
    if year >= 2025 { 0.186 } else { 0.172 }
}

/// Première année du régime actuel (loi de finances pour 2019).
pub const REGIME_START: i32 = 2019;

const EPS: f64 = 1e-9;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Location {
    pub platform: String,
    pub qty: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Holding {
    pub asset: String,
    pub qty: f64,
    pub price_eur: Option<f64>,
    pub value_cents: Option<Cents>,
    pub locations: Vec<Location>,
}

/// Une cession, avec les lignes du formulaire 2086.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Cession {
    pub tx_id: i64,
    pub date: NaiveDate,
    pub platform: String,
    /// « vente », « paiement » ou « don » (le don n'est pas imposable mais réduit le prix d'acquisition).
    pub nature: &'static str,
    pub asset: String,
    pub qty: f64,
    /// Ligne 212 : valeur globale du portefeuille juste avant la cession.
    pub portfolio_cents: Cents,
    /// La valeur 212 a été saisie à la main.
    pub portfolio_manual: bool,
    /// Actifs détenus sans cours connu à cette date (valeur 212 sous-estimée).
    pub missing_prices: Vec<String>,
    /// Ligne 213 : prix de cession.
    pub price_cents: Cents,
    /// Ligne 214 : frais de cession.
    pub fees_cents: Cents,
    /// Ligne 215 (= 217 et 218 sans soulte) : prix net.
    pub net_price_cents: Cents,
    /// Ligne 220 : prix total d'acquisition.
    pub acquisitions_cents: Cents,
    /// Ligne 221 : fractions de capital initial des cessions antérieures.
    pub prior_fractions_cents: Cents,
    /// Ligne 223 : prix total d'acquisition net.
    pub net_acquisition_cents: Cents,
    /// Ligne 224 : plus ou moins-value.
    pub gain_cents: Cents,
    /// Fraction de capital initial contenue dans cette cession.
    pub fraction_cents: Cents,
    pub taxable: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Year {
    pub year: i32,
    /// Cessions imposables (ventes et paiements), dans l'ordre.
    pub cessions: Vec<Cession>,
    /// Dons de cryptos : à ne pas reporter sur la 2086, mais pris en compte.
    pub gifts: Vec<Cession>,
    /// Total des prix de cession (pour le seuil de 305 €).
    pub total_price_cents: Cents,
    /// Somme des plus et moins-values (ligne 224 cumulée).
    pub gain_cents: Cents,
    pub exempt: bool,
    /// Année antérieure à 2019 : ancien régime, rien à reporter sur la 2086.
    pub old_regime: bool,
    /// Case 3AN (plus-value imposable) ou 3BN (moins-value) de la 2042 C.
    pub box_3an_cents: Cents,
    pub box_3bn_cents: Cents,
    pub ir_cents: Cents,
    pub social_rate: f64,
    pub social_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Transfer {
    pub withdrawal_id: i64,
    pub deposit_id: i64,
    pub asset: String,
    pub from: String,
    pub to: String,
    pub sent: f64,
    pub received: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Issue {
    pub tx_id: Option<i64>,
    /// « missing_history », « unmatched_out », « unmatched_in », « missing_price », « portfolio_low », « fiat_rate »
    pub code: &'static str,
    pub message: String,
}

/// Ce que Thunes a compris d'une opération (pour la liste).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TxRole {
    pub tx_id: i64,
    /// « achat », « cession », « echange », « transfert », « envoi », « reception », « revenu », « frais », « don », « perte »
    pub role: &'static str,
    pub matched_id: Option<i64>,
    pub taxable: bool,
    /// Valeur estimée en euros (cours du jour de l'opération).
    pub value_cents: Option<Cents>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Snapshot {
    pub date: NaiveDate,
    /// Valeur par emplacement (plateforme ou « perso »).
    pub by_location: BTreeMap<String, Cents>,
    pub complete: bool,
    pub net_acquisition_cents: Cents,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Report {
    pub holdings: Vec<Holding>,
    pub value_cents: Cents,
    /// Tous les actifs ont un cours.
    pub value_complete: bool,
    /// Total payé en monnaie pour acquérir des cryptos (depuis le début).
    pub acquisitions_cents: Cents,
    /// Prix total d'acquisition net restant (après les fractions déjà cédées).
    pub net_acquisition_cents: Cents,
    /// Plus-value latente : valeur actuelle − prix d'acquisition net.
    pub latent_gain_cents: Cents,
    /// Argent versé net : achats − ventes en monnaie.
    pub invested_cents: Cents,
    pub years: Vec<Year>,
    pub transfers: Vec<Transfer>,
    pub issues: Vec<Issue>,
    pub roles: Vec<TxRole>,
    pub history: Vec<Snapshot>,
    pub first_date: Option<NaiveDate>,
    pub last_date: Option<NaiveDate>,
    pub tx_count: usize,
    pub platforms: Vec<String>,
}

/// Relie chaque envoi à la réception correspondante sur une autre plateforme :
/// même actif, quantité reçue un peu inférieure (frais de réseau), dans les 10 jours.
pub fn match_transfers(txs: &[Tx]) -> Vec<(usize, usize)> {
    let eligible =
        |t: &Tx, kind: TxKind| t.kind == kind && matches!(t.class, Class::Auto | Class::Own);
    let deposits: Vec<usize> = (0..txs.len())
        .filter(|&i| eligible(&txs[i], TxKind::Deposit))
        .collect();
    let mut used = vec![false; txs.len()];
    let mut out = Vec::new();
    for (wi, w) in txs.iter().enumerate() {
        if !eligible(w, TxKind::Withdrawal) {
            continue;
        }
        let Some((asset, wq)) = w.main_crypto() else {
            continue;
        };
        let wq = wq.abs();
        let mut best: Option<(usize, f64)> = None;
        for &di in &deposits {
            let d = &txs[di];
            if used[di] || d.platform == w.platform {
                continue;
            }
            let Some((da, dq)) = d.main_crypto() else {
                continue;
            };
            if da != asset || dq <= 0.0 {
                continue;
            }
            let dt = d.ts - w.ts;
            if dt < Duration::hours(-2) || dt > Duration::days(10) {
                continue;
            }
            if dq > wq * 1.001 + EPS || dq < wq * 0.8 {
                continue;
            }
            // Écart relatif de quantité, puis délai.
            let score = (wq - dq).abs() / wq.max(EPS) + dt.num_minutes().abs() as f64 / 1_000_000.0;
            if best.is_none_or(|(_, s)| score < s) {
                best = Some((di, score));
            }
        }
        if let Some((di, _)) = best {
            used[di] = true;
            used[wi] = true;
            out.push((wi, di));
        }
    }
    out
}

struct State<'a> {
    prices: &'a Prices,
    /// (emplacement, actif) → quantité
    pos: BTreeMap<(String, String), f64>,
    acquisitions: f64,
    fractions: f64,
    issues: Vec<Issue>,
    missing_reported: std::collections::HashSet<(String, String)>,
}

impl State<'_> {
    fn add(&mut self, loc: &str, asset: &str, qty: f64) {
        if is_fiat(asset) || qty.abs() < EPS {
            return;
        }
        *self
            .pos
            .entry((loc.to_string(), asset.to_string()))
            .or_default() += qty;
    }

    /// Retire une quantité ; signale (une fois) un historique incomplet si le solde devient négatif.
    fn remove(&mut self, loc: &str, asset: &str, qty: f64, tx: &Tx) {
        if is_fiat(asset) || qty.abs() < EPS {
            return;
        }
        let key = (loc.to_string(), asset.to_string());
        let cur = self.pos.entry(key.clone()).or_default();
        *cur -= qty;
        if *cur < -(qty.abs() * 1e-6).max(1e-8) {
            let missing = -*cur;
            *cur = 0.0;
            if self.missing_reported.insert(key) {
                self.issues.push(Issue {
                    tx_id: Some(tx.id),
                    code: "missing_history",
                    message: format!(
                        "{} : {} {} sortent de {} sans entrée connue avant le {}. Il manque probablement des opérations plus anciennes (importe l'export complet).",
                        super::platform_label(loc),
                        fmt_qty(missing),
                        asset,
                        super::platform_label(loc),
                        tx.date().format("%d/%m/%Y")
                    ),
                });
            }
        }
    }

    fn qty(&self, loc: &str, asset: &str) -> f64 {
        self.pos
            .get(&(loc.to_string(), asset.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    fn fiat_eur(&mut self, asset: &str, qty: f64, date: NaiveDate, tx: &Tx) -> f64 {
        if asset == "EUR" {
            return qty;
        }
        match self.prices.get(asset, date) {
            Some(p) => qty * p,
            None => {
                self.issues.push(Issue {
                    tx_id: Some(tx.id),
                    code: "fiat_rate",
                    message: format!(
                        "Taux {asset} → EUR inconnu le {} : le montant est compté comme des euros, le calcul est faux tant que le cours de {asset} n'est pas saisi (onglet Positions).",
                        date.format("%d/%m/%Y")
                    ),
                });
                qty
            }
        }
    }

    fn crypto_eur(&self, asset: &str, qty: f64, date: NaiveDate) -> Option<f64> {
        self.prices.get(asset, date).map(|p| qty * p)
    }

    /// Valeur de tout le portefeuille, en euros, et actifs sans cours.
    fn portfolio(&self, date: NaiveDate) -> (f64, Vec<String>) {
        let mut total = 0.0;
        let mut missing: Vec<String> = Vec::new();
        let mut by_asset: BTreeMap<&str, f64> = BTreeMap::new();
        for ((_, a), q) in &self.pos {
            *by_asset.entry(a.as_str()).or_default() += q.max(0.0);
        }
        for (a, q) in by_asset {
            if q < EPS {
                continue;
            }
            match self.prices.get(a, date) {
                Some(p) => total += q * p,
                None => missing.push(a.to_string()),
            }
        }
        (total, missing)
    }

    fn by_location(&self, date: NaiveDate) -> (BTreeMap<String, Cents>, bool) {
        let mut out: BTreeMap<String, Cents> = BTreeMap::new();
        let mut complete = true;
        for ((loc, a), q) in &self.pos {
            if *q < EPS {
                continue;
            }
            match self.prices.get(a, date) {
                Some(p) => *out.entry(loc.clone()).or_default() += cents(q * p),
                None => complete = false,
            }
        }
        (out, complete)
    }

    fn net_acquisition(&self) -> f64 {
        (self.acquisitions - self.fractions).max(0.0)
    }

    /// Enregistre une cession (vente, paiement ou don) et renvoie la ligne 2086.
    #[allow(clippy::too_many_arguments)]
    fn cession(
        &mut self,
        tx: &Tx,
        nature: &'static str,
        asset: String,
        qty: f64,
        price: f64,
        fees: f64,
        taxable: bool,
    ) -> Cession {
        let date = tx.date();
        let (computed, missing) = self.portfolio(date);
        let manual = tx.portfolio_cents.filter(|v| *v > 0);
        let mut v = manual.map(|c| c as f64 / 100.0).unwrap_or(computed);
        if v + 0.005 < price {
            if manual.is_none() {
                self.issues.push(Issue {
                    tx_id: Some(tx.id),
                    code: "portfolio_low",
                    message: format!(
                        "Cession du {} : la valeur calculée du portefeuille ({}) est inférieure au prix de cession. Il manque des cours ou des opérations ; saisis la valeur globale à cette date.",
                        date.format("%d/%m/%Y"),
                        euros(computed)
                    ),
                });
            }
            v = price;
        }
        let acquisitions = self.acquisitions;
        let prior = self.fractions;
        let net_acq = self.net_acquisition();
        // Avant 2019 (ancien régime) : on retire le prix d'acquisition retenu à l'époque, s'il est connu.
        let old_regime = date.year() < REGIME_START;
        let fraction = match tx.acq_cents.filter(|_| old_regime) {
            Some(c) => (c as f64 / 100.0).min(net_acq),
            None if v > 0.0 => net_acq * price / v,
            None => 0.0,
        };
        if old_regime && tx.acq_cents.is_none() && taxable {
            self.issues.push(Issue {
                tx_id: Some(tx.id),
                code: "old_regime",
                message: format!(
                    "Vente du {} (avant 2019, ancien régime) : Thunes retire du prix d'acquisition une part calculée avec la formule actuelle ({}). Si tu connais le prix d'acquisition retenu à l'époque, saisis-le ; sinon fais vérifier ce point.",
                    date.format("%d/%m/%Y"),
                    euros(if v > 0.0 { net_acq * price / v } else { 0.0 })
                ),
            });
        }
        let gain = (price - fees) - fraction;
        self.fractions += fraction;
        if !missing.is_empty() && manual.is_none() {
            self.issues.push(Issue {
                tx_id: Some(tx.id),
                code: "missing_price",
                message: format!(
                    "Cession du {} : pas de cours pour {} ; la valeur du portefeuille est sous-estimée.",
                    date.format("%d/%m/%Y"),
                    missing.join(", ")
                ),
            });
        }
        Cession {
            tx_id: tx.id,
            date,
            platform: tx.platform.clone(),
            nature,
            asset,
            qty,
            portfolio_cents: cents(v),
            portfolio_manual: manual.is_some(),
            missing_prices: if manual.is_some() { vec![] } else { missing },
            price_cents: cents(price),
            fees_cents: cents(fees),
            net_price_cents: cents(price - fees),
            acquisitions_cents: cents(acquisitions),
            prior_fractions_cents: cents(prior),
            net_acquisition_cents: cents(net_acq),
            gain_cents: cents(gain),
            fraction_cents: cents(fraction),
            taxable,
        }
    }
}

fn cents(x: f64) -> Cents {
    (x * 100.0).round() as Cents
}

fn euros(x: f64) -> String {
    format!("{} €", x.round() as i64)
}

pub fn fmt_qty(q: f64) -> String {
    let s = format!("{:.8}", q);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

/// Fins de mois entre deux dates (incluses), puis `today`.
fn snapshot_dates(first: NaiveDate, today: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    let (mut y, mut m) = (first.year(), first.month());
    loop {
        let next = if m == 12 {
            NaiveDate::from_ymd_opt(y + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(y, m + 1, 1)
        };
        let Some(next) = next else { break };
        let end = next.pred_opt().unwrap_or(next);
        if end >= today {
            break;
        }
        out.push(end);
        (y, m) = (next.year(), next.month());
    }
    out.push(today);
    out
}

/// Prix de revient de chaque emplacement (plateforme ou portefeuille personnel),
/// pour chaque instantané de `report.history`. Il ne change qu'aux dates des
/// opérations, et seulement pour les emplacements qu'elles touchent : sinon une
/// variation de cours, ou un achat sur une autre plateforme, passerait pour un
/// versement ou un retrait et fausserait le rendement annuel du compte.
/// La somme des emplacements vaut toujours le prix d'acquisition net restant.
pub fn location_costs(report: &Report, txs: &[Tx]) -> Vec<BTreeMap<String, Cents>> {
    let split = |pool: Cents, values: &[(&String, Cents)]| -> BTreeMap<String, Cents> {
        let total: Cents = values.iter().map(|(_, v)| *v).sum();
        values
            .iter()
            .map(|(l, v)| {
                (
                    (*l).clone(),
                    if total > 0 {
                        (pool as f64 * *v as f64 / total as f64).round() as Cents
                    } else {
                        0
                    },
                )
            })
            .collect()
    };
    let mut out: Vec<BTreeMap<String, Cents>> = Vec::with_capacity(report.history.len());
    let mut prev: Option<NaiveDate> = None;
    for snap in &report.history {
        let all: Vec<(&String, Cents)> = snap.by_location.iter().map(|(l, v)| (l, *v)).collect();
        let in_range: Vec<&Tx> = match prev {
            None => vec![],
            Some(p) => txs
                .iter()
                .filter(|t| t.date() > p && t.date() <= snap.date)
                .collect(),
        };
        let alloc = match out.last() {
            None => split(snap.net_acquisition_cents, &all),
            Some(last) if in_range.is_empty() => last.clone(),
            Some(last) => {
                let touched = |l: &str| {
                    in_range.iter().any(|t| {
                        t.platform == l
                            || (l == PERSONAL
                                && matches!(t.kind, TxKind::Withdrawal | TxKind::Deposit))
                    })
                };
                let mut kept: BTreeMap<String, Cents> = BTreeMap::new();
                let mut moved: Vec<(&String, Cents)> = vec![];
                for (l, v) in &all {
                    match last.get(*l) {
                        Some(c) if !touched(l) && *v > 0 => {
                            kept.insert((*l).clone(), *c);
                        }
                        _ => moved.push((l, *v)),
                    }
                }
                let pool = snap.net_acquisition_cents - kept.values().sum::<Cents>();
                if pool < 0 || moved.iter().all(|(_, v)| *v <= 0) {
                    split(snap.net_acquisition_cents, &all)
                } else {
                    kept.extend(split(pool, &moved));
                    kept
                }
            }
        };
        out.push(alloc);
        prev = Some(snap.date);
    }
    out
}

/// Calcule tout le rapport. `txs` peut être dans n'importe quel ordre.
pub fn analyze(txs: &[Tx], prices: &Prices, today: NaiveDate) -> Report {
    let mut txs: Vec<Tx> = txs.to_vec();
    txs.sort_by(|a, b| a.ts.cmp(&b.ts).then(a.id.cmp(&b.id)));
    let pairs = match_transfers(&txs);
    let mut deposit_of: HashMap<usize, usize> = HashMap::new();
    let mut is_matched_deposit = vec![false; txs.len()];
    for (w, d) in &pairs {
        deposit_of.insert(*w, *d);
        is_matched_deposit[*d] = true;
    }

    let mut st = State {
        prices,
        pos: BTreeMap::new(),
        acquisitions: 0.0,
        fractions: 0.0,
        issues: Vec::new(),
        missing_reported: Default::default(),
    };
    let mut report = Report {
        tx_count: txs.len(),
        ..Default::default()
    };
    let mut cessions: Vec<Cession> = Vec::new();
    let mut invested = 0.0;
    let dates = txs
        .first()
        .map(|t| snapshot_dates(t.date(), today))
        .unwrap_or_default();
    let mut next_snap = 0;
    let mut platforms: Vec<String> = Vec::new();

    for (i, tx) in txs.iter().enumerate() {
        let date = tx.date();
        while next_snap < dates.len() && dates[next_snap] < date {
            let (by_location, complete) = st.by_location(dates[next_snap]);
            report.history.push(Snapshot {
                date: dates[next_snap],
                by_location,
                complete,
                net_acquisition_cents: cents(st.net_acquisition()),
            });
            next_snap += 1;
        }
        if !platforms.contains(&tx.platform) {
            platforms.push(tx.platform.clone());
        }
        let loc = tx.platform.as_str();
        let mut role = TxRole {
            tx_id: tx.id,
            role: "frais",
            matched_id: None,
            taxable: false,
            value_cents: None,
        };
        let main_value = tx
            .main_crypto()
            .and_then(|(a, q)| st.crypto_eur(&a, q.abs(), date))
            .map(cents);
        role.value_cents = tx.eur_cents.or(main_value);

        match tx.kind {
            TxKind::Buy => {
                let mut paid = 0.0;
                for l in &tx.legs {
                    if is_fiat(&l.asset) {
                        if l.qty < 0.0 {
                            paid += st.fiat_eur(&l.asset, -l.qty, date, tx);
                        }
                    } else if l.qty > 0.0 {
                        st.add(loc, &l.asset, l.qty);
                    } else {
                        st.remove(loc, &l.asset, -l.qty, tx);
                    }
                }
                if paid <= 0.0 {
                    paid = tx.eur_cents.unwrap_or(0) as f64 / 100.0;
                }
                // Montant payé absent de l'export (relevé Binance : « Buy Crypto With Fiat »
                // ne donne que la crypto reçue) : prix saisi, sinon valeur de marché du jour.
                if paid <= 0.0 {
                    if let Some(c) = tx.acq_cents {
                        paid = c as f64 / 100.0;
                    } else {
                        let market = tx
                            .main_crypto()
                            .and_then(|(a, q)| st.crypto_eur(&a, q.abs(), date));
                        paid = market.unwrap_or(0.0);
                        st.issues.push(Issue {
                            tx_id: Some(tx.id),
                            code: "buy_price_estimated",
                            message: format!(
                                "Achat du {} : l'export ne donne pas le montant payé. {} Importe l'historique « Acheter des cryptos » de {} (ou saisis le prix payé) pour le montant exact.",
                                date.format("%d/%m/%Y"),
                                match market {
                                    Some(v) => format!("Thunes retient la valeur de marché du jour ({}).", euros(v)),
                                    None => "Sans cours ce jour-là, il est compté 0 €.".to_string(),
                                },
                                super::platform_label(loc)
                            ),
                        });
                    }
                }
                st.acquisitions += paid;
                invested += paid;
                role.role = "achat";
                role.value_cents = Some(cents(paid));
            }
            TxKind::Sell | TxKind::Spend => {
                let (mut price, mut fees) = (0.0, 0.0);
                let mut sold: Option<(String, f64)> = None;
                for l in &tx.legs {
                    if is_fiat(&l.asset) {
                        let v = st.fiat_eur(&l.asset, l.qty.abs(), date, tx);
                        if l.qty > 0.0 && !l.fee {
                            price += v;
                        } else {
                            // Jambe monnaie négative dans une vente : des frais.
                            fees += v;
                        }
                    } else if l.qty < 0.0 {
                        if l.fee {
                            fees += st.crypto_eur(&l.asset, -l.qty, date).unwrap_or(0.0);
                        } else if sold.as_ref().is_none_or(|(_, q)| -l.qty > *q) {
                            sold = Some((l.asset.clone(), -l.qty));
                        }
                    }
                }
                if price <= 0.0 {
                    price = tx
                        .eur_cents
                        .map(|c| c as f64 / 100.0)
                        .or_else(|| sold.as_ref().and_then(|(a, q)| st.crypto_eur(a, *q, date)))
                        .unwrap_or(0.0);
                }
                // La valeur globale se mesure juste avant la cession.
                let nature = if tx.kind == TxKind::Spend {
                    "paiement"
                } else {
                    "vente"
                };
                let (asset, qty) = sold.clone().unwrap_or_default();
                let c = st.cession(tx, nature, asset, qty, price, fees, true);
                for l in tx.legs.iter().filter(|l| !is_fiat(&l.asset)) {
                    if l.qty > 0.0 {
                        st.add(loc, &l.asset, l.qty);
                    } else {
                        st.remove(loc, &l.asset, -l.qty, tx);
                    }
                }
                if tx.kind == TxKind::Sell {
                    invested -= price - fees;
                }
                role.role = "cession";
                role.taxable = true;
                role.value_cents = Some(c.price_cents);
                cessions.push(c);
            }
            TxKind::Trade | TxKind::Reward | TxKind::Fee => {
                for l in &tx.legs {
                    if l.qty > 0.0 {
                        st.add(loc, &l.asset, l.qty);
                    } else {
                        st.remove(loc, &l.asset, -l.qty, tx);
                    }
                }
                role.role = match tx.kind {
                    TxKind::Trade => "echange",
                    TxKind::Reward => "revenu",
                    _ => "frais",
                };
                if tx.kind == TxKind::Reward
                    && let Some(acq) = tx.acq_cents
                {
                    st.acquisitions += acq as f64 / 100.0;
                }
            }
            TxKind::Withdrawal => {
                let Some((asset, q)) = tx.main_crypto() else {
                    continue;
                };
                let q = q.abs();
                // Frais facturés à part (jambe « fee ») : sortent aussi.
                for l in tx.legs.iter().filter(|l| l.fee) {
                    st.remove(loc, &l.asset, -l.qty, tx);
                }
                let fee_in_main: f64 = tx
                    .legs
                    .iter()
                    .filter(|l| l.fee && l.asset == asset)
                    .map(|l| -l.qty)
                    .sum();
                let sent = (q - fee_in_main).max(0.0);
                if let Some(&di) = deposit_of.get(&i) {
                    let d = &txs[di];
                    let received = d.main_crypto().map(|(_, q)| q.abs()).unwrap_or(sent);
                    st.remove(loc, &asset, sent, tx);
                    st.add(&d.platform, &asset, received);
                    report.transfers.push(Transfer {
                        withdrawal_id: tx.id,
                        deposit_id: d.id,
                        asset: asset.clone(),
                        from: tx.platform.clone(),
                        to: d.platform.clone(),
                        sent,
                        received,
                    });
                    role.role = "transfert";
                    role.matched_id = Some(d.id);
                } else {
                    match tx.class {
                        Class::Gift | Class::Payment => {
                            let value = tx
                                .eur_cents
                                .map(|c| c as f64 / 100.0)
                                .or_else(|| st.crypto_eur(&asset, sent, date))
                                .unwrap_or(0.0);
                            let payment = tx.class == Class::Payment;
                            let c = st.cession(
                                tx,
                                if payment { "paiement" } else { "don" },
                                asset.clone(),
                                sent,
                                value,
                                0.0,
                                payment,
                            );
                            st.remove(loc, &asset, sent, tx);
                            role.role = if payment { "cession" } else { "don" };
                            role.taxable = payment;
                            cessions.push(c);
                        }
                        Class::Lost => {
                            st.remove(loc, &asset, sent, tx);
                            role.role = "perte";
                        }
                        _ => {
                            st.remove(loc, &asset, sent, tx);
                            st.add(PERSONAL, &asset, sent);
                            role.role = "envoi";
                            if tx.class == Class::Auto {
                                report.issues.push(Issue {
                                    tx_id: Some(tx.id),
                                    code: "unmatched_out",
                                    message: format!(
                                        "Envoi de {} {} depuis {} le {} sans réception connue : compté comme gardé dans ton portefeuille personnel. Indique s'il s'agit d'un don, d'un paiement ou d'une perte.",
                                        fmt_qty(sent),
                                        asset,
                                        super::platform_label(loc),
                                        date.format("%d/%m/%Y")
                                    ),
                                });
                            }
                        }
                    }
                }
            }
            TxKind::Deposit => {
                if is_matched_deposit[i] {
                    role.role = "transfert";
                    role.matched_id = pairs.iter().find(|(_, d)| *d == i).map(|(w, _)| txs[*w].id);
                    // Déjà compté à l'envoi ; seuls d'éventuels frais facturés à la réception sortent.
                    for l in tx.legs.iter().filter(|l| l.fee) {
                        st.remove(loc, &l.asset, -l.qty, tx);
                    }
                } else {
                    let Some((asset, q)) = tx.main_crypto() else {
                        continue;
                    };
                    let q = q.abs();
                    let in_personal = st.qty(PERSONAL, &asset);
                    let own = match tx.class {
                        Class::Own => true,
                        Class::External => false,
                        _ => in_personal >= q * 0.8,
                    };
                    if own {
                        let taken = in_personal.min(q);
                        if taken > 0.0 {
                            st.remove(PERSONAL, &asset, taken, tx);
                        }
                        st.add(loc, &asset, q);
                        role.role = "transfert";
                    } else {
                        st.add(loc, &asset, q);
                        st.acquisitions += tx.acq_cents.unwrap_or(0) as f64 / 100.0;
                        role.role = "reception";
                        if tx.class == Class::Auto && tx.acq_cents.is_none() {
                            report.issues.push(Issue {
                                tx_id: Some(tx.id),
                                code: "unmatched_in",
                                message: format!(
                                    "Réception de {} {} sur {} le {} d'origine inconnue : si tu l'as achetée ailleurs, indique le prix payé (sinon elle compte pour 0 € dans ton prix d'acquisition, ce qui augmente l'impôt).",
                                    fmt_qty(q),
                                    asset,
                                    super::platform_label(loc),
                                    date.format("%d/%m/%Y")
                                ),
                            });
                        }
                    }
                    for l in tx.legs.iter().filter(|l| l.fee) {
                        st.remove(loc, &l.asset, -l.qty, tx);
                    }
                }
            }
        }
        report.roles.push(role);
    }
    while next_snap < dates.len() {
        let (by_location, complete) = st.by_location(dates[next_snap]);
        report.history.push(Snapshot {
            date: dates[next_snap],
            by_location,
            complete,
            net_acquisition_cents: cents(st.net_acquisition()),
        });
        next_snap += 1;
    }

    // Positions actuelles, au dernier cours connu.
    let mut by_asset: BTreeMap<String, Vec<Location>> = BTreeMap::new();
    for ((loc, a), q) in &st.pos {
        if *q > 1e-10 {
            by_asset.entry(a.clone()).or_default().push(Location {
                platform: loc.clone(),
                qty: *q,
            });
        }
    }
    let mut complete = true;
    for (asset, locations) in by_asset {
        let qty: f64 = locations.iter().map(|l| l.qty).sum();
        let price = prices
            .get(&asset, today)
            .or_else(|| prices.latest(&asset).map(|(_, p)| p));
        let value = price.map(|p| cents(qty * p));
        // Poussières sans cours : ignorées dans la complétude.
        if value.is_none() {
            complete = false;
        }
        report.holdings.push(Holding {
            asset,
            qty,
            price_eur: price,
            value_cents: value,
            locations,
        });
    }
    report
        .holdings
        .sort_by_key(|h| std::cmp::Reverse(h.value_cents.unwrap_or(0)));
    report.value_cents = report.holdings.iter().filter_map(|h| h.value_cents).sum();
    report.value_complete = complete;
    report.acquisitions_cents = cents(st.acquisitions);
    report.net_acquisition_cents = cents(st.net_acquisition());
    report.latent_gain_cents = report.value_cents - report.net_acquisition_cents;
    report.invested_cents = cents(invested);
    report.first_date = txs.first().map(|t| t.date());
    report.last_date = txs.last().map(|t| t.date());
    report.platforms = platforms;

    // Par année.
    let mut years: BTreeMap<i32, Year> = BTreeMap::new();
    for c in cessions {
        let y = c.date.year();
        let year = years.entry(y).or_insert_with(|| Year {
            year: y,
            cessions: vec![],
            gifts: vec![],
            total_price_cents: 0,
            gain_cents: 0,
            exempt: false,
            old_regime: y < REGIME_START,
            box_3an_cents: 0,
            box_3bn_cents: 0,
            ir_cents: 0,
            social_rate: social_rate(y),
            social_cents: 0,
        });
        if c.taxable {
            year.total_price_cents += c.price_cents;
            year.gain_cents += c.gain_cents;
            year.cessions.push(c);
        } else {
            year.gifts.push(c);
        }
    }
    for y in years.values_mut() {
        y.exempt = y.total_price_cents <= EXEMPTION_THRESHOLD_CENTS;
        if y.old_regime || y.cessions.is_empty() {
            continue;
        }
        if y.exempt {
            continue;
        }
        if y.gain_cents >= 0 {
            y.box_3an_cents = y.gain_cents;
            y.ir_cents = (y.gain_cents as f64 * IR_RATE).round() as Cents;
            y.social_cents = (y.gain_cents as f64 * y.social_rate).round() as Cents;
        } else {
            y.box_3bn_cents = -y.gain_cents;
        }
    }
    report.years = years.into_values().rev().collect();
    report.issues.extend(st.issues);
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Leg;
    use chrono::{DateTime, Utc};

    fn tx(id: i64, platform: &str, ts: &str, kind: TxKind, legs: Vec<Leg>) -> Tx {
        Tx {
            id,
            platform: platform.into(),
            source: "csv".into(),
            external_id: id.to_string(),
            ts: DateTime::parse_from_rfc3339(ts)
                .unwrap()
                .with_timezone(&Utc),
            kind,
            legs,
            eur_cents: None,
            label: String::new(),
            class: Class::Auto,
            acq_cents: None,
            portfolio_cents: None,
            note: String::new(),
        }
    }

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// Exemple de la notice 2086 (simplifié) : achat 1 000 €, cession de 300 €
    /// quand le portefeuille vaut 1 500 € → plus-value 300 − 1 000 × 300 / 1 500 = 100 €.
    #[test]
    fn global_portfolio_method() {
        let mut prices = Prices::new();
        prices.insert("BTC", d("2024-01-01"), 10_000.0);
        prices.insert("BTC", d("2024-06-01"), 15_000.0);
        prices.insert("BTC", d("2024-09-01"), 15_000.0);
        let txs = vec![
            tx(
                1,
                "binance",
                "2024-01-01T10:00:00Z",
                TxKind::Buy,
                vec![Leg::new("BTC", 0.1), Leg::new("EUR", -1000.0)],
            ),
            tx(
                2,
                "binance",
                "2024-06-01T10:00:00Z",
                TxKind::Sell,
                vec![Leg::new("BTC", -0.02), Leg::new("EUR", 300.0)],
            ),
            tx(
                3,
                "binance",
                "2024-09-01T10:00:00Z",
                TxKind::Sell,
                vec![
                    Leg::new("BTC", -0.02),
                    Leg::new("EUR", 300.0),
                    Leg::fee("EUR", 3.0),
                ],
            ),
        ];
        let r = analyze(&txs, &prices, d("2024-12-31"));
        let y = &r.years[0];
        assert_eq!(y.year, 2024);
        let c1 = &y.cessions[0];
        assert_eq!(c1.portfolio_cents, 1_500_00);
        assert_eq!(c1.gain_cents, 100_00);
        assert_eq!(c1.fraction_cents, 200_00);
        // Deuxième cession : PTA net 800, portefeuille 0,08 × 15 000 = 1 200.
        let c2 = &y.cessions[1];
        assert_eq!(c2.prior_fractions_cents, 200_00);
        assert_eq!(c2.net_acquisition_cents, 800_00);
        assert_eq!(c2.portfolio_cents, 1_200_00);
        assert_eq!(c2.gain_cents, 297_00 - 200_00);
        assert_eq!(y.gain_cents, 197_00);
        assert!(!y.exempt);
        assert_eq!(y.box_3an_cents, 197_00);
        assert_eq!(y.ir_cents, 2522);
        assert_eq!(r.net_acquisition_cents, 600_00);
        assert!(r.issues.is_empty(), "{:?}", r.issues);
    }

    #[test]
    fn selling_what_never_came_in_is_reported() {
        let prices = Prices::new();
        let txs = vec![tx(
            1,
            "coinbase",
            "2024-06-01T10:00:00Z",
            TxKind::Sell,
            vec![Leg::new("BTC", -0.02), Leg::new("EUR", 300.0)],
        )];
        let r = analyze(&txs, &prices, d("2024-12-31"));
        assert!(r.issues.iter().any(|i| i.code == "missing_history"));
        assert_eq!(
            r.years[0].cessions[0].portfolio_cents, 300_00,
            "jamais moins que le prix de cession"
        );
    }

    #[test]
    fn old_regime_uses_the_entered_acquisition_price() {
        let mut prices = Prices::new();
        prices.insert("BTC", d("2017-01-01"), 1_000.0);
        prices.insert("BTC", d("2018-01-01"), 10_000.0);
        let mut sale = tx(
            2,
            "coinbase",
            "2018-01-01T10:00:00Z",
            TxKind::Sell,
            vec![Leg::new("BTC", -0.5), Leg::new("EUR", 5_000.0)],
        );
        let buy = tx(
            1,
            "coinbase",
            "2017-01-01T10:00:00Z",
            TxKind::Buy,
            vec![Leg::new("BTC", 1.0), Leg::new("EUR", -1_000.0)],
        );
        let r = analyze(&[buy.clone(), sale.clone()], &prices, d("2019-12-31"));
        assert!(r.issues.iter().any(|i| i.code == "old_regime"));
        assert_eq!(r.net_acquisition_cents, 500_00);
        sale.acq_cents = Some(500_00);
        let r = analyze(&[buy, sale], &prices, d("2019-12-31"));
        assert!(r.issues.is_empty());
        assert!(r.years[0].old_regime);
        assert_eq!(r.net_acquisition_cents, 500_00);
    }

    #[test]
    fn transfers_between_platforms_are_neutral() {
        let mut prices = Prices::new();
        prices.insert("ETH", d("2023-01-01"), 1_000.0);
        prices.insert("ETH", d("2023-03-01"), 2_000.0);
        let txs = vec![
            tx(
                1,
                "binance",
                "2023-01-01T10:00:00Z",
                TxKind::Buy,
                vec![Leg::new("ETH", 1.0), Leg::new("EUR", -1000.0)],
            ),
            tx(
                2,
                "binance",
                "2023-02-01T10:00:00Z",
                TxKind::Withdrawal,
                vec![Leg::new("ETH", -1.0)],
            ),
            tx(
                3,
                "coinbase",
                "2023-02-01T10:20:00Z",
                TxKind::Deposit,
                vec![Leg::new("ETH", 0.995)],
            ),
            tx(
                4,
                "coinbase",
                "2023-03-01T10:00:00Z",
                TxKind::Sell,
                vec![Leg::new("ETH", -0.1), Leg::new("EUR", 200.0)],
            ),
        ];
        let r = analyze(&txs, &prices, d("2023-12-31"));
        assert_eq!(r.transfers.len(), 1);
        assert!(r.issues.is_empty(), "{:?}", r.issues);
        let c = &r.years[0].cessions[0];
        assert_eq!(c.portfolio_cents, 1_990_00);
        // 200 − 1000 × 200 / 1990
        assert_eq!(c.gain_cents, 200_00 - 100_50);
        assert!(
            r.years[0].exempt,
            "200 € de cessions : sous le seuil de 305 €"
        );
        assert_eq!(r.years[0].box_3an_cents, 0);
        let eth = &r.holdings[0];
        assert!((eth.qty - 0.895).abs() < 1e-9);
        assert_eq!(eth.locations.len(), 1);
        assert_eq!(eth.locations[0].platform, "coinbase");
    }

    #[test]
    fn crypto_to_crypto_is_not_taxable() {
        let mut prices = Prices::new();
        prices.insert("BTC", d("2022-01-01"), 40_000.0);
        prices.insert("USDT", d("2022-01-01"), 0.9);
        let txs = vec![
            tx(
                1,
                "binance",
                "2022-01-01T10:00:00Z",
                TxKind::Buy,
                vec![Leg::new("BTC", 0.1), Leg::new("EUR", -4000.0)],
            ),
            tx(
                2,
                "binance",
                "2022-01-02T10:00:00Z",
                TxKind::Trade,
                vec![Leg::new("BTC", -0.1), Leg::new("USDT", 4400.0)],
            ),
        ];
        let r = analyze(&txs, &prices, d("2022-12-31"));
        assert!(r.years.is_empty());
        assert_eq!(r.holdings[0].asset, "USDT");
        assert_eq!(r.latent_gain_cents, 3960_00 - 4000_00);
    }

    #[test]
    fn unmatched_withdrawal_stays_in_personal_wallet_then_comes_back() {
        let prices = Prices::new();
        let txs = vec![
            tx(
                1,
                "coinbase",
                "2021-01-01T10:00:00Z",
                TxKind::Buy,
                vec![Leg::new("BTC", 1.0), Leg::new("EUR", -20000.0)],
            ),
            tx(
                2,
                "coinbase",
                "2021-02-01T10:00:00Z",
                TxKind::Withdrawal,
                vec![Leg::new("BTC", -1.0)],
            ),
            tx(
                3,
                "coinbase",
                "2022-02-01T10:00:00Z",
                TxKind::Deposit,
                vec![Leg::new("BTC", 0.5)],
            ),
        ];
        let r = analyze(&txs, &prices, d("2022-12-31"));
        assert_eq!(r.issues.len(), 1, "{:?}", r.issues);
        assert_eq!(r.issues[0].code, "unmatched_out");
        let btc = &r.holdings[0];
        assert!((btc.qty - 1.0).abs() < 1e-9);
        assert_eq!(r.acquisitions_cents, 20000_00);
    }

    #[test]
    fn small_year_is_exempt_and_losses_go_to_3bn() {
        let mut prices = Prices::new();
        prices.insert("BTC", d("2025-01-01"), 100_000.0);
        prices.insert("BTC", d("2025-06-01"), 50_000.0);
        let txs = vec![
            tx(
                1,
                "coinbase",
                "2025-01-01T10:00:00Z",
                TxKind::Buy,
                vec![Leg::new("BTC", 0.1), Leg::new("EUR", -10_000.0)],
            ),
            tx(
                2,
                "coinbase",
                "2025-06-01T10:00:00Z",
                TxKind::Sell,
                vec![Leg::new("BTC", -0.05), Leg::new("EUR", 2_500.0)],
            ),
        ];
        let r = analyze(&txs, &prices, d("2025-12-31"));
        let y = &r.years[0];
        assert_eq!(y.gain_cents, -2_500_00);
        assert_eq!(y.box_3bn_cents, 2_500_00);
        assert_eq!(y.ir_cents, 0);
        assert!((y.social_rate - 0.186).abs() < 1e-9);
    }

    #[test]
    fn history_snapshots_month_ends() {
        let mut prices = Prices::new();
        prices.insert("BTC", d("2024-01-31"), 40_000.0);
        prices.insert("BTC", d("2024-02-29"), 50_000.0);
        prices.insert("BTC", d("2024-03-15"), 60_000.0);
        let txs = vec![tx(
            1,
            "binance",
            "2024-01-10T10:00:00Z",
            TxKind::Buy,
            vec![Leg::new("BTC", 0.1), Leg::new("EUR", -4000.0)],
        )];
        let r = analyze(&txs, &prices, d("2024-03-15"));
        let dates: Vec<_> = r.history.iter().map(|s| s.date).collect();
        assert_eq!(
            dates,
            vec![d("2024-01-31"), d("2024-02-29"), d("2024-03-15")]
        );
        assert_eq!(r.history[1].by_location["binance"], 5_000_00);
        assert_eq!(r.history[1].net_acquisition_cents, 4_000_00);
    }
}
