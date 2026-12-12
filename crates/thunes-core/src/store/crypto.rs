//! Storage of crypto history and prices.

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::Store;
use crate::crypto::prices::Prices;
use crate::crypto::{Class, Leg, NewTx, Tx, TxKind, fingerprint};
use crate::error::{Error, Result};
use crate::model::Cents;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CryptoSave {
    pub added: usize,
    /// Already present (same identifier or same fingerprint).
    pub duplicates: usize,
    /// Transactions read via the API replaced by those from the file over the same period.
    pub replaced: usize,
}

/// Crypto account details for form 3916-bis.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlatformInfo {
    pub platform: String,
    /// Company name and country of the entity holding the account.
    #[serde(default)]
    pub entity: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub country: String,
    /// Account identifier or e-mail.
    #[serde(default)]
    pub account_ref: String,
    #[serde(default)]
    pub opened_on: Option<NaiveDate>,
    #[serde(default)]
    pub closed_on: Option<NaiveDate>,
}

const PLATFORMS_KEY: &str = "crypto_platforms";
const TS_FORMAT: &str = "%Y-%m-%dT%H:%M:%SZ";

fn tx_from_row(r: &Row<'_>) -> rusqlite::Result<Tx> {
    let ts: String = r.get(4)?;
    let kind: String = r.get(5)?;
    let legs: String = r.get(6)?;
    let class: String = r.get(9)?;
    let conv = |i: usize, e: String| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into())
    };
    Ok(Tx {
        id: r.get(0)?,
        platform: r.get(1)?,
        source: r.get(2)?,
        external_id: r.get(3)?,
        ts: DateTime::parse_from_rfc3339(&ts)
            .map_err(|e| conv(4, e.to_string()))?
            .with_timezone(&Utc),
        kind: TxKind::parse(&kind).ok_or_else(|| conv(5, kind.clone()))?,
        legs: serde_json::from_str::<Vec<Leg>>(&legs).map_err(|e| conv(6, e.to_string()))?,
        eur_cents: r.get(7)?,
        label: r.get(8)?,
        class: Class::parse(&class),
        acq_cents: r.get(10)?,
        portfolio_cents: r.get(11)?,
        note: r.get(12)?,
    })
}

const TX_SELECT: &str = "SELECT id, platform, source, external_id, ts, kind, legs, eur_cents, label, class, acq_cents, portfolio_cents, note FROM crypto_txs";

impl Store {
    /// Saves transactions. A file is authoritative over its period: transactions
    /// read via the API over that period are replaced. The API only fills in after it.
    pub fn save_crypto_txs(
        &self,
        platform: &str,
        source: &str,
        txs: &[NewTx],
    ) -> Result<CryptoSave> {
        let mut out = CryptoSave::default();
        if txs.is_empty() {
            return Ok(out);
        }
        let fmt = |t: &DateTime<Utc>| t.format(TS_FORMAT).to_string();
        let (csv_from, csv_until): (Option<String>, Option<String>) = self.conn.query_row(
            "SELECT MIN(ts), MAX(ts) FROM crypto_txs WHERE platform = ?1 AND source = 'csv'",
            [platform],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        // User details on transactions from partial exports replaced by the complete statement.
        let mut carried: Vec<Tx> = Vec::new();
        // Card purchases read elsewhere (« Acheter des cryptos » history, API): they give
        // the amount paid that the complete statement lacks.
        let mut paid_buys: Vec<(DateTime<Utc>, Vec<Leg>, Option<Cents>)> = Vec::new();
        let is_paid_buy = |kind: TxKind, legs: &[Leg]| {
            kind == TxKind::Buy
                && legs
                    .iter()
                    .any(|l| crate::crypto::is_fiat(&l.asset) && l.qty < 0.0)
        };
        if source == "csv" {
            let (lo, hi) = (
                txs.iter().map(|t| t.ts).min().unwrap(),
                txs.iter().map(|t| t.ts).max().unwrap(),
            );
            out.replaced = self.conn.execute(
                "DELETE FROM crypto_txs WHERE platform = ?1 AND source = 'api' AND ts >= ?2 AND ts <= ?3",
                params![platform, fmt(&lo), fmt(&hi)],
            )?;
            // A complete export is authoritative over its period: what a previous export had read
            // and it no longer contains (parsing fixed since) disappears. Transactions
            // that are kept retain their details (classification, acquisition price).
            let ids: std::collections::HashSet<&str> =
                txs.iter().map(|t| t.external_id.as_str()).collect();
            let old: Vec<(i64, String)> = self
                .conn
                .prepare("SELECT id, external_id FROM crypto_txs WHERE platform = ?1 AND source = 'csv' AND ts >= ?2 AND ts <= ?3")?
                .query_map(params![platform, fmt(&lo), fmt(&hi)], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            for (id, ext) in old {
                if !ids.contains(ext.as_str()) {
                    out.replaced += self
                        .conn
                        .execute("DELETE FROM crypto_txs WHERE id = ?1", [id])?;
                }
            }
            // The complete statement is also authoritative over partial exports (conversions, trades,
            // deposits…): Binance does not always write the same second or the same split
            // there (one order in several fills), so the fingerprint is not enough to recognize
            // a duplicate, and a transaction counted twice skews the quantities.
            let partial: Vec<Tx> = self
                .conn
                .prepare(&format!(
                    "{TX_SELECT} WHERE platform = ?1 AND source = 'csv_partiel' AND ts >= ?2 AND ts <= ?3"
                ))?
                .query_map(params![platform, fmt(&lo), fmt(&hi)], tx_from_row)?
                .collect::<std::result::Result<_, _>>()?;
            for p in partial {
                if is_paid_buy(p.kind, &p.legs) {
                    paid_buys.push((p.ts, p.legs.clone(), p.eur_cents));
                }
                out.replaced += self
                    .conn
                    .execute("DELETE FROM crypto_txs WHERE id = ?1", [p.id])?;
                if p.class != Class::Auto
                    || p.acq_cents.is_some()
                    || p.portfolio_cents.is_some()
                    || !p.note.is_empty()
                {
                    carried.push(p);
                }
            }
        }
        // A deposit or withdrawal read in two exports (statement, deposit history, API)
        // does not always have the same time: same quantity within a few hours = duplicate.
        // Only against transactions already present: two identical deposits in the same file stay two.
        let before: i64 =
            self.conn
                .query_row("SELECT COALESCE(MAX(id), 0) FROM crypto_txs", [], |r| {
                    r.get(0)
                })?;
        let mut exists_fp = self
            .conn
            .prepare("SELECT 1 FROM crypto_txs WHERE fp = ?1 AND id <= ?2 LIMIT 1")?;
        let mut near = self.conn.prepare("SELECT fp FROM crypto_txs WHERE platform = ?1 AND kind = ?2 AND ts >= ?3 AND ts <= ?4 AND id <= ?5")?;
        let tail = |fp: &str| fp.splitn(3, '|').nth(2).unwrap_or("").to_string();
        let mut insert = self.conn.prepare(
            "INSERT INTO crypto_txs (platform, source, external_id, fp, ts, kind, legs, eur_cents, label)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (platform, external_id) DO NOTHING",
        )?;
        for t in txs {
            let ts = fmt(&t.ts);
            // API, or partial export, over the period of a complete statement: already in the statement.
            let covered = match source {
                "api" => csv_until.as_deref().is_some_and(|u| ts.as_str() <= u),
                "csv_partiel" => {
                    csv_from.as_deref().is_some_and(|f| ts.as_str() >= f)
                        && csv_until.as_deref().is_some_and(|u| ts.as_str() <= u)
                }
                _ => false,
            };
            if covered {
                if is_paid_buy(t.kind, &t.legs) {
                    paid_buys.push((t.ts, t.legs.clone(), t.eur_cents));
                }
                out.duplicates += 1;
                continue;
            }
            let fp = fingerprint(platform, t.ts, &t.legs);
            // Only against transactions already present: two identical fills of the same
            // order, in the same file, stay two (a reimport, on the other hand, hits the identifier).
            if exists_fp.exists(params![&fp, before])? {
                out.duplicates += 1;
                continue;
            }
            if matches!(t.kind, TxKind::Deposit | TxKind::Withdrawal) {
                let w = chrono::Duration::hours(6);
                let mine = tail(&fp);
                let found = near
                    .query_map(
                        params![
                            platform,
                            t.kind.as_str(),
                            fmt(&(t.ts - w)),
                            fmt(&(t.ts + w)),
                            before
                        ],
                        |r| r.get::<_, String>(0),
                    )?
                    .filter_map(|r| r.ok())
                    .any(|f| tail(&f) == mine);
                if found {
                    out.duplicates += 1;
                    continue;
                }
            }
            let legs = serde_json::to_string(&t.legs).expect("JSON");
            let n = insert.execute(params![
                platform,
                source,
                t.external_id,
                fp,
                ts,
                t.kind.as_str(),
                legs,
                t.eur_cents,
                t.label
            ])?;
            if n == 0 {
                out.duplicates += 1;
            } else {
                out.added += 1;
            }
        }
        drop((exists_fp, near, insert));
        self.carry_reviews(platform, &carried)?;
        self.fill_buy_amounts(platform, &paid_buys)?;
        Ok(out)
    }

    /// The Binance statement writes a card purchase (« Buy Crypto With Fiat ») without the
    /// amount paid. A purchase read elsewhere (same asset, same quantity within 1 %, within
    /// a few hours) completes it: legs and amount in euros.
    fn fill_buy_amounts(
        &self,
        platform: &str,
        buys: &[(DateTime<Utc>, Vec<Leg>, Option<Cents>)],
    ) -> Result<()> {
        if buys.is_empty() {
            return Ok(());
        }
        let candidates: Vec<Tx> = self
            .conn
            .prepare(&format!(
                "{TX_SELECT} WHERE platform = ?1 AND source = 'csv' AND kind = 'buy' AND eur_cents IS NULL"
            ))?
            .query_map([platform], tx_from_row)?
            .collect::<std::result::Result<_, _>>()?;
        let mut used = std::collections::HashSet::new();
        for (ts, legs, eur) in buys {
            let main = crate::crypto::net_legs(legs)
                .into_iter()
                .filter(|(a, q)| !crate::crypto::is_fiat(a) && *q > 0.0)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((asset, q)) = main else { continue };
            let found = candidates.iter().find(|c| {
                !used.contains(&c.id)
                    && (c.ts - *ts).abs() <= chrono::Duration::hours(6)
                    && !c.legs.iter().any(|l| l.qty < 0.0 && !l.fee)
                    && c.main_crypto()
                        .is_some_and(|(a, cq)| a == asset && (cq - q).abs() <= q.abs() * 0.01)
            });
            if let Some(c) = found {
                used.insert(c.id);
                self.conn.execute(
                    "UPDATE crypto_txs SET legs = ?2, eur_cents = ?3 WHERE id = ?1",
                    params![c.id, serde_json::to_string(legs).expect("JSON"), eur],
                )?;
            }
        }
        Ok(())
    }

    /// Carries over the classification of a send or receive (own wallet, gift,
    /// acquisition price…) to the same transaction read in the complete statement:
    /// same type, same asset, close quantity, within a few hours.
    fn carry_reviews(&self, platform: &str, carried: &[Tx]) -> Result<()> {
        if carried.is_empty() {
            return Ok(());
        }
        let candidates: Vec<Tx> = self
            .conn
            .prepare(&format!(
                "{TX_SELECT} WHERE platform = ?1 AND source = 'csv' AND class = 'auto' AND acq_cents IS NULL ORDER BY ts, id"
            ))?
            .query_map([platform], tx_from_row)?
            .collect::<std::result::Result<_, _>>()?;
        let mut used = std::collections::HashSet::new();
        for p in carried {
            let Some((asset, q)) = p.main_crypto() else {
                continue;
            };
            let best = candidates
                .iter()
                .filter(|c| c.kind == p.kind && !used.contains(&c.id))
                .filter(|c| (c.ts - p.ts).abs() <= chrono::Duration::hours(6))
                .filter_map(|c| {
                    let (a, cq) = c.main_crypto()?;
                    let gap = (cq.abs() - q.abs()).abs() / q.abs().max(1e-12);
                    (a == asset && gap < 0.05).then_some((c, gap))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((c, _)) = best {
                used.insert(c.id);
                self.set_crypto_tx_review(c.id, p.class, p.acq_cents, p.portfolio_cents, &p.note)?;
            }
        }
        Ok(())
    }

    pub fn list_crypto_txs(&self) -> Result<Vec<Tx>> {
        let mut stmt = self.conn.prepare(&format!("{TX_SELECT} ORDER BY ts, id"))?;
        let rows = stmt.query_map([], tx_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_crypto_tx(&self, id: i64) -> Result<Tx> {
        self.conn
            .query_row(&format!("{TX_SELECT} WHERE id = ?1"), [id], tx_from_row)
            .optional()?
            .ok_or(Error::NotFound)
    }

    /// What the user specifies about a transaction.
    pub fn set_crypto_tx_review(
        &self,
        id: i64,
        class: Class,
        acq_cents: Option<Cents>,
        portfolio_cents: Option<Cents>,
        note: &str,
    ) -> Result<()> {
        if acq_cents.is_some_and(|c| c < 0) || portfolio_cents.is_some_and(|c| c < 0) {
            return Err(Error::Invalid("un montant ne peut pas être négatif".into()));
        }
        let n = self.conn.execute(
            "UPDATE crypto_txs SET class = ?2, acq_cents = ?3, portfolio_cents = ?4, note = ?5 WHERE id = ?1",
            params![id, class.as_str(), acq_cents, portfolio_cents, note.trim()],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Saves a transaction entered by hand; returns its id. A deposit from outside
    /// with a value keeps it as its acquisition price.
    pub fn add_manual_crypto_tx(&self, entry: &crate::crypto::ManualEntry) -> Result<i64> {
        let n: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(id), 0) + 1 FROM crypto_txs",
            [],
            |r| r.get(0),
        )?;
        let external_id = format!(
            "{}-{n}-{}",
            crate::crypto::MANUAL,
            Utc::now().timestamp_micros()
        );
        let tx = entry.to_new_tx(&external_id).map_err(Error::Invalid)?;
        let saved = self.save_crypto_txs(&tx.platform, crate::crypto::MANUAL, &[tx.clone()])?;
        if saved.added == 0 {
            return Err(Error::Invalid(
                "Cette opération est déjà dans ton historique (même jour, même quantité).".into(),
            ));
        }
        let id: i64 = self.conn.query_row(
            "SELECT id FROM crypto_txs WHERE platform = ?1 AND external_id = ?2",
            params![tx.platform, external_id],
            |r| r.get(0),
        )?;
        if entry.kind == TxKind::Deposit
            && let Some(c) = entry.eur_cents.filter(|c| *c > 0)
        {
            self.set_crypto_tx_review(id, Class::External, Some(c), None, "")?;
        }
        Ok(id)
    }

    /// Deletes a transaction entered by hand (imported ones stay: reimport instead).
    pub fn delete_manual_crypto_tx(&self, id: i64) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM crypto_txs WHERE id = ?1 AND source = ?2",
            params![id, crate::crypto::MANUAL],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Deletes a platform's history (to reimport it cleanly).
    pub fn delete_crypto_platform(&self, platform: &str) -> Result<usize> {
        Ok(self
            .conn
            .execute("DELETE FROM crypto_txs WHERE platform = ?1", [platform])?)
    }

    /// Oldest and most recent transaction of a platform, by source.
    pub fn crypto_range(
        &self,
        platform: &str,
        source: &str,
    ) -> Result<Option<(DateTime<Utc>, DateTime<Utc>)>> {
        let r: (Option<String>, Option<String>) = self.conn.query_row(
            "SELECT MIN(ts), MAX(ts) FROM crypto_txs WHERE platform = ?1 AND (source = ?2 OR source LIKE ?2 || '\\_%' ESCAPE '\\')",
            params![platform, source],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let p = |s: Option<String>| {
            s.and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|d| d.with_timezone(&Utc))
        };
        Ok(match (p(r.0), p(r.1)) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        })
    }

    // ----------------------------------------------------------------- prices

    pub fn crypto_prices(&self) -> Result<Prices> {
        let mut prices = Prices::new();
        let mut stmt = self
            .conn
            .prepare("SELECT asset, date, eur FROM crypto_prices")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })?;
        for row in rows {
            let (a, d, p) = row?;
            if let Ok(d) = d.parse::<NaiveDate>() {
                prices.insert(&a, d, p);
            }
        }
        Ok(prices)
    }

    /// Saves prices. A manually entered price is never replaced;
    /// a market price replaces one derived from a transaction.
    pub fn save_crypto_prices(
        &self,
        asset: &str,
        points: &[(NaiveDate, f64)],
        source: &str,
    ) -> Result<usize> {
        let sql = match source {
            "manuel" => "INSERT INTO crypto_prices (asset, date, eur, source) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (asset, date) DO UPDATE SET eur = excluded.eur, source = excluded.source",
            "marche" => "INSERT INTO crypto_prices (asset, date, eur, source) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (asset, date) DO UPDATE SET eur = excluded.eur, source = excluded.source
                         WHERE crypto_prices.source != 'manuel'",
            _ => "INSERT INTO crypto_prices (asset, date, eur, source) VALUES (?1, ?2, ?3, ?4)
                  ON CONFLICT (asset, date) DO NOTHING",
        };
        let mut stmt = self.conn.prepare(sql)?;
        let mut n = 0;
        for (d, p) in points {
            if p.is_finite() && *p > 0.0 {
                n += stmt.execute(params![asset, d.to_string(), p, source])?;
            }
        }
        Ok(n)
    }

    // ------------------------------------------------------- accounts (3916-bis)

    pub fn crypto_platforms(&self) -> Result<Vec<PlatformInfo>> {
        Ok(self
            .get_setting(PLATFORMS_KEY)?
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default())
    }

    pub fn set_crypto_platform(&self, info: &PlatformInfo) -> Result<()> {
        let mut all = self.crypto_platforms()?;
        all.retain(|p| p.platform != info.platform);
        all.push(info.clone());
        all.sort_by(|a, b| a.platform.cmp(&b.platform));
        self.set_setting(PLATFORMS_KEY, &serde_json::to_string(&all).expect("JSON"))
    }

    /// Removes the reconstructed values of an account (before recomputing them).
    pub fn delete_valuations_from_source(&self, account_id: i64, source: &str) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM valuations WHERE account_id = ?1 AND source = ?2",
            params![account_id, source],
        )?)
    }

    /// Sets the cumulative deposits on the most recent value of an account.
    pub fn set_latest_invested(&self, account_id: i64, invested_cents: Cents) -> Result<()> {
        self.conn.execute(
            "UPDATE valuations SET invested_cents = ?2
             WHERE id = (SELECT id FROM valuations WHERE account_id = ?1 ORDER BY date DESC LIMIT 1)",
            params![account_id, invested_cents],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(ts: &str, qty: f64, id: &str) -> NewTx {
        NewTx {
            platform: "binance".into(),
            external_id: id.into(),
            ts: DateTime::parse_from_rfc3339(ts)
                .unwrap()
                .with_timezone(&Utc),
            kind: TxKind::Buy,
            legs: vec![Leg::new("BTC", qty), Leg::new("EUR", -100.0)],
            eur_cents: Some(100_00),
            label: "Buy".into(),
        }
    }

    fn dep(ts: &str, qty: f64, id: &str) -> NewTx {
        NewTx {
            kind: TxKind::Deposit,
            legs: vec![Leg::new("BTC", qty)],
            eur_cents: None,
            ..t(ts, qty, id)
        }
    }

    #[test]
    fn manual_entries_build_a_platform_history() {
        use crate::crypto::{MANUAL, ManualEntry};
        let s = Store::in_memory().unwrap();
        let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
        let buy = ManualEntry {
            platform: " Revolut ".into(),
            date: day("2024-03-05"),
            kind: TxKind::Buy,
            asset: "btc".into(),
            qty: 0.01,
            eur_cents: Some(600_00),
        };
        let id = s.add_manual_crypto_tx(&buy).unwrap();
        // The same entry twice (double click) is refused.
        assert!(s.add_manual_crypto_tx(&buy).is_err());
        // A buy needs its price.
        assert!(
            s.add_manual_crypto_tx(&ManualEntry {
                eur_cents: None,
                ..buy.clone()
            })
            .is_err()
        );
        // A deposit from outside keeps its value as acquisition price.
        let dep = s
            .add_manual_crypto_tx(&ManualEntry {
                kind: TxKind::Deposit,
                asset: "ETH".into(),
                qty: 0.5,
                eur_cents: Some(900_00),
                ..buy.clone()
            })
            .unwrap();
        let txs = s.list_crypto_txs().unwrap();
        assert_eq!(txs.len(), 2);
        let b = txs.iter().find(|t| t.id == id).unwrap();
        assert_eq!((b.platform.as_str(), b.source.as_str()), ("revolut", MANUAL));
        assert_eq!(b.date(), day("2024-03-05"));
        assert_eq!(b.legs, vec![Leg::new("BTC", 0.01), Leg::new("EUR", -600.0)]);
        let d = s.get_crypto_tx(dep).unwrap();
        assert_eq!((d.class, d.acq_cents), (Class::External, Some(900_00)));
        // Only manual entries can be deleted one by one.
        s.save_crypto_txs("binance", "csv", &[t("2021-06-01T10:00:00Z", 0.1, "st-2")])
            .unwrap();
        let imported = s
            .list_crypto_txs()
            .unwrap()
            .into_iter()
            .find(|t| t.platform == "binance")
            .unwrap();
        assert!(s.delete_manual_crypto_tx(imported.id).is_err());
        s.delete_manual_crypto_tx(id).unwrap();
        assert_eq!(s.list_crypto_txs().unwrap().len(), 2);
    }

    #[test]
    fn partial_export_keeps_api_and_merges_same_deposit() {
        let s = Store::in_memory().unwrap();
        // Complete statement: one deposit and one buy.
        s.save_crypto_txs(
            "binance",
            "csv",
            &[
                dep("2021-05-03T10:50:12Z", 0.5, "st-1"),
                t("2021-06-01T10:00:00Z", 0.1, "st-2"),
            ],
        )
        .unwrap();
        // Deposit history: same deposit, slightly different time; two new identical deposits.
        let r = s
            .save_crypto_txs(
                "binance",
                "csv_partiel",
                &[
                    dep("2021-05-03T10:51:00Z", 0.5, "dp-1"),
                    dep("2021-07-01T10:00:00Z", 0.2, "dp-2"),
                    dep("2021-07-01T10:30:00Z", 0.2, "dp-3"),
                ],
            )
            .unwrap();
        assert_eq!((r.added, r.duplicates, r.replaced), (2, 1, 0));
        // Before the end of the complete statement: ignored; after: added, even if a partial export goes further.
        assert_eq!(
            s.save_crypto_txs("binance", "api", &[t("2021-05-15T10:00:00Z", 0.3, "api-1")])
                .unwrap()
                .added,
            0
        );
        assert_eq!(
            s.save_crypto_txs("binance", "api", &[t("2021-08-01T10:00:00Z", 0.3, "api-2")])
                .unwrap()
                .added,
            1
        );
        let range = s.crypto_range("binance", "csv").unwrap().unwrap();
        assert_eq!(range.1.to_rfc3339(), "2021-07-01T10:30:00+00:00");
    }

    #[test]
    fn complete_statement_replaces_overlapping_partial_exports() {
        use crate::crypto::{csv, prices::Prices, tax};
        let s = Store::in_memory().unwrap();
        let save = |text: &str, name: &str| {
            let f = csv::parse_named(text.as_bytes(), Some(name)).unwrap();
            let src = if f.complete { "csv" } else { "csv_partiel" };
            s.save_crypto_txs("binance", src, &f.txs).unwrap()
        };
        // Partial exports first: a withdrawal classified by the user, and an XLM/BTC
        // order filled in two parts, one second before what the statement says.
        save(
            "Durée,Jeton,Réseau,Montant,Frais,Adresse,ID de transaction,Statut\n\
2021-06-01 08:00:00,BTC,BTC,0.004,0.0001,bc1q,dd44,Completed\n",
            "Binance-Historique-de-retraits.csv",
        );
        let wd = s.list_crypto_txs().unwrap()[0].id;
        s.set_crypto_tx_review(wd, Class::Own, None, None, "Ledger")
            .unwrap();
        save(
            "Date(UTC),Pair,Side,Price,Executed,Amount,Fee\n\
2021-05-10 09:59:59,XLMBTC,BUY,0.00001,300XLM,0.003BTC,0.3XLM\n\
2021-05-10 09:59:59,XLMBTC,BUY,0.00001,300XLM,0.003BTC,0.3XLM\n",
            "trades.csv",
        );
        // Then the complete statement.
        let r = save(
            "User_ID,UTC_Time,Account,Operation,Coin,Change,Remark\n\
1,2021-05-03 10:51:00,Spot,Deposit,BTC,0.01473475,\n\
1,2021-05-10 10:00:00,Spot,Transaction Spend,BTC,-0.006,\n\
1,2021-05-10 10:00:00,Spot,Transaction Buy,XLM,600,\n\
1,2021-05-10 10:00:00,Spot,Transaction Fee,XLM,-0.6,\n\
1,2021-06-01 08:00:00,Spot,Withdraw,BTC,-0.0041,Withdraw fee is included\n\
1,2026-09-06 13:00:00,Spot,Withdraw,BTC,-0.00463475,Withdraw fee is included\n",
            "statement.csv",
        );
        assert_eq!(r.replaced, 3);
        let txs = s.list_crypto_txs().unwrap();
        assert_eq!(txs.len(), 4);
        assert!(txs.iter().all(|t| t.source == "csv"));
        // The withdrawal's classification is kept.
        let w = txs
            .iter()
            .find(|t| t.ts.to_rfc3339().starts_with("2021-06-01"))
            .unwrap();
        assert_eq!((w.class, w.note.as_str()), (Class::Own, "Ledger"));
        // No more BTC « sortis sans entrée connue » (left without a known entry).
        let today = "2026-12-06".parse().unwrap();
        let report = tax::analyze(&txs, &Prices::default(), today);
        assert!(
            !report.issues.iter().any(|i| i.code == "missing_history"),
            "{:?}",
            report.issues
        );
        // A partial export reimported afterwards over the statement's period adds nothing.
        let again = save(
            "Date(UTC),Pair,Side,Price,Executed,Amount,Fee\n\
2021-05-10 09:59:59,XLMBTC,BUY,0.00001,300XLM,0.003BTC,0.3XLM\n",
            "trades.csv",
        );
        assert_eq!((again.added, again.duplicates), (0, 1));
    }

    #[test]
    fn binance_fiat_buy_in_statement_counts_and_gets_its_price() {
        use crate::crypto::{csv, prices::Prices, tax};
        let s = Store::in_memory().unwrap();
        let save = |text: &str| {
            let f = csv::parse(text.as_bytes()).unwrap();
            let src = if f.complete { "csv" } else { "csv_partiel" };
            s.save_crypto_txs("binance", src, &f.txs).unwrap()
        };
        // Real French statement (anonymized): the card purchase only has the BTC line.
        save(
            "\u{feff}Identifiant utilisateur,Durée,Compte,Opération,Jeton,Change,Remarque\n\
1,2021-05-03 10:51:09,Spot,Deposit,BTC,0.01473475,\n\
1,2021-05-20 19:44:11,Spot,Binance Convert,ETH,0.10670385,\n\
1,2021-05-20 19:44:11,Spot,Binance Convert,BTC,-0.0075,\n\
1,2021-05-20 19:47:33,Spot,Binance Convert,BNB,0.3689549,\n\
1,2021-05-20 19:47:33,Spot,Binance Convert,BTC,-0.0036,\n\
1,2021-05-20 19:49:12,Spot,Binance Convert,ETH,0.05159296,\n\
1,2021-05-20 19:49:12,Spot,Binance Convert,BTC,-0.00363475,\n\
1,2024-03-05 08:37:53,Spot,Binance Convert,BNB,-0.3689549,\n\
1,2024-03-05 08:37:53,Spot,Binance Convert,BTC,0.00231658,\n\
1,2024-03-05 09:48:21,Spot,Buy Crypto With Fiat,BTC,0.00781293,Ref - N1\n\
1,2026-09-06 14:16:33,Spot,Withdraw,BTC,-0.01012951,Withdraw fee is included\n",
        );
        let txs = s.list_crypto_txs().unwrap();
        let buy = txs
            .iter()
            .find(|t| t.label.starts_with("Buy Crypto"))
            .unwrap();
        assert_eq!(buy.kind, TxKind::Buy);
        let today = "2026-12-06".parse().unwrap();
        let report = tax::analyze(&txs, &Prices::default(), today);
        assert!(
            !report.issues.iter().any(|i| i.code == "missing_history"),
            "{:?}",
            report.issues
        );
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.code == "buy_price_estimated")
        );
        // The « Acheter des cryptos » history then gives the amount paid.
        let r = save(
            "Date(UTC),Method,Amount,Price,Fees,Final Amount,Status,Transaction ID\n\
2024-03-05 09:48:00,Card,500.00 EUR,61000 EUR/BTC,9.90 EUR,0.00781293 BTC,Completed,x1\n",
        );
        assert_eq!(r.added, 0);
        let buy = s.get_crypto_tx(buy.id).unwrap();
        assert_eq!(buy.eur_cents, Some(490_10));
        let report = tax::analyze(&s.list_crypto_txs().unwrap(), &Prices::default(), today);
        assert!(
            !report
                .issues
                .iter()
                .any(|i| i.code == "buy_price_estimated")
        );
    }

    #[test]
    fn csv_wins_over_api_on_its_period() {
        let s = Store::in_memory().unwrap();
        let api = vec![
            t("2024-01-01T10:00:00Z", 0.001, "api-1"),
            t("2024-06-01T10:00:00Z", 0.002, "api-2"),
        ];
        assert_eq!(s.save_crypto_txs("binance", "api", &api).unwrap().added, 2);
        // The file covers up to 1 March: replaces api-1, keeps api-2.
        let csv = vec![
            t("2024-01-01T10:00:00Z", 0.001, "csv-1"),
            t("2024-03-01T10:00:00Z", 0.003, "csv-2"),
        ];
        let r = s.save_crypto_txs("binance", "csv", &csv).unwrap();
        assert_eq!(
            r,
            CryptoSave {
                added: 2,
                duplicates: 0,
                replaced: 1
            }
        );
        assert_eq!(s.list_crypto_txs().unwrap().len(), 3);
        // Reimporting the same file: nothing new.
        assert_eq!(s.save_crypto_txs("binance", "csv", &csv).unwrap().added, 0);
        // The API does not rewrite the file's period.
        assert_eq!(
            s.save_crypto_txs(
                "binance",
                "api",
                &[t("2024-02-01T10:00:00Z", 0.004, "api-3")]
            )
            .unwrap()
            .added,
            0
        );
        let id = s.list_crypto_txs().unwrap()[0].id;
        s.set_crypto_tx_review(id, Class::External, Some(50_00), None, "achat ailleurs")
            .unwrap();
        let tx = s.get_crypto_tx(id).unwrap();
        assert_eq!(tx.class, Class::External);
        assert_eq!(tx.acq_cents, Some(50_00));
    }

    #[test]
    fn manual_prices_are_kept() {
        let s = Store::in_memory().unwrap();
        let d: NaiveDate = "2024-01-01".parse().unwrap();
        s.save_crypto_prices("BTC", &[(d, 1.0)], "operation")
            .unwrap();
        s.save_crypto_prices("BTC", &[(d, 2.0)], "marche").unwrap();
        assert_eq!(s.crypto_prices().unwrap().get("BTC", d), Some(2.0));
        s.save_crypto_prices("BTC", &[(d, 3.0)], "manuel").unwrap();
        s.save_crypto_prices("BTC", &[(d, 4.0)], "marche").unwrap();
        assert_eq!(s.crypto_prices().unwrap().get("BTC", d), Some(3.0));
    }
}
