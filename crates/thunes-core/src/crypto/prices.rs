//! Cours quotidiens en euros, mis en cache dans le coffre.

use std::collections::{BTreeMap, HashMap};

use chrono::{Days, NaiveDate};

/// Cours d'ouverture (ou de clôture de la veille) de chaque actif, en euros.
#[derive(Debug, Default, Clone)]
pub struct Prices {
    by_asset: HashMap<String, BTreeMap<NaiveDate, f64>>,
}

/// Écart maximal toléré entre la date demandée et le cours connu.
const BEFORE_DAYS: u64 = 7;
const AFTER_DAYS: u64 = 3;

impl Prices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, asset: &str, date: NaiveDate, eur: f64) {
        if eur.is_finite() && eur > 0.0 {
            self.by_asset
                .entry(asset.to_string())
                .or_default()
                .insert(date, eur);
        }
    }

    /// N'écrase pas un cours déjà connu (les cours des opérations passent après ceux du marché).
    pub fn insert_if_missing(&mut self, asset: &str, date: NaiveDate, eur: f64) {
        if eur.is_finite() && eur > 0.0 {
            self.by_asset
                .entry(asset.to_string())
                .or_default()
                .entry(date)
                .or_insert(eur);
        }
    }

    /// Cours en euros à une date : le plus proche dans les jours qui précèdent,
    /// à défaut dans les jours qui suivent.
    pub fn get(&self, asset: &str, date: NaiveDate) -> Option<f64> {
        if asset == "EUR" {
            return Some(1.0);
        }
        let series = self.by_asset.get(asset)?;
        let lo = date
            .checked_sub_days(Days::new(BEFORE_DAYS))
            .unwrap_or(date);
        if let Some((_, p)) = series.range(lo..=date).next_back() {
            return Some(*p);
        }
        let hi = date.checked_add_days(Days::new(AFTER_DAYS)).unwrap_or(date);
        series.range(date..=hi).next().map(|(_, p)| *p)
    }

    /// Dernier cours connu, quelle que soit sa date.
    pub fn latest(&self, asset: &str) -> Option<(NaiveDate, f64)> {
        if asset == "EUR" {
            return Some((NaiveDate::MAX, 1.0));
        }
        self.by_asset
            .get(asset)?
            .iter()
            .next_back()
            .map(|(d, p)| (*d, *p))
    }

    /// Dates déjà couvertes pour un actif (première, dernière).
    pub fn coverage(&self, asset: &str) -> Option<(NaiveDate, NaiveDate)> {
        let s = self.by_asset.get(asset)?;
        Some((*s.keys().next()?, *s.keys().next_back()?))
    }

    pub fn has(&self, asset: &str, date: NaiveDate) -> bool {
        self.get(asset, date).is_some()
    }
}

/// Valeur en euros d'une quantité.
pub fn value_cents(prices: &Prices, asset: &str, qty: f64, date: NaiveDate) -> Option<i64> {
    prices
        .get(asset, date)
        .map(|p| (qty * p * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn looks_back_then_forward() {
        let mut p = Prices::new();
        p.insert("BTC", d("2024-01-01"), 40_000.0);
        p.insert("BTC", d("2024-01-10"), 42_000.0);
        assert_eq!(p.get("BTC", d("2024-01-05")), Some(40_000.0));
        assert_eq!(
            p.get("BTC", d("2024-01-09")),
            Some(42_000.0),
            "le lendemain sert à défaut"
        );
        assert_eq!(p.get("BTC", d("2023-12-01")), None);
        assert_eq!(p.get("EUR", d("2023-12-01")), Some(1.0));
    }
}
