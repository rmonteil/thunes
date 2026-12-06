//! Stockage de l'historique crypto et des cours.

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
    /// Déjà présentes (même identifiant ou même empreinte).
    pub duplicates: usize,
    /// Opérations lues par l'API remplacées par celles du fichier sur la même période.
    pub replaced: usize,
}

/// Informations d'un compte crypto pour le formulaire 3916-bis.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlatformInfo {
    pub platform: String,
    /// Raison sociale et pays de l'entité qui tient le compte.
    #[serde(default)]
    pub entity: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub country: String,
    /// Identifiant ou e-mail du compte.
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
    /// Enregistre des opérations. Un fichier fait foi sur sa période : les opérations
    /// lues par l'API sur cette période sont remplacées. L'API ne complète qu'après.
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
        // Précisions de l'utilisateur sur des opérations d'exports partiels remplacées par le relevé complet.
        let mut carried: Vec<Tx> = Vec::new();
        // Achats par carte lus ailleurs (historique « Acheter des cryptos », API) : ils donnent
        // le montant payé que le relevé complet n'a pas.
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
            // Un export complet fait foi sur sa période : ce qu'un export précédent avait lu
            // et qu'il ne contient plus (lecture corrigée depuis) disparaît. Les opérations
            // gardées conservent leurs précisions (classement, prix d'acquisition).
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
            // Le relevé complet fait aussi foi face aux exports partiels (conversions, trades,
            // dépôts…) : Binance n'y écrit pas toujours la même seconde ni le même découpage
            // (un ordre en plusieurs exécutions), donc l'empreinte ne suffit pas à reconnaître
            // un doublon, et une opération comptée deux fois fausse les quantités.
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
        // Un dépôt ou un retrait lu dans deux exports (relevé, historique des dépôts, API)
        // n'a pas toujours la même heure : même quantité à quelques heures près = doublon.
        // Seulement face aux opérations déjà là : deux dépôts identiques d'un même fichier restent deux.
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
            // API, ou export partiel, sur la période d'un relevé complet : déjà dans le relevé.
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
            // Seulement face aux opérations déjà là : deux exécutions identiques d'un même
            // ordre, dans un même fichier, restent deux (le réimport, lui, bute sur l'identifiant).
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

    /// Le relevé Binance écrit un achat par carte (« Buy Crypto With Fiat ») sans le
    /// montant payé. Un achat lu ailleurs (même actif, même quantité à 1 % près, à
    /// quelques heures près) le complète : jambes et montant en euros.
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

    /// Reporte le classement d'un envoi ou d'une réception (portefeuille à moi, don,
    /// prix d'acquisition…) sur la même opération lue dans le relevé complet :
    /// même type, même actif, quantité proche, à quelques heures près.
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

    /// Ce que l'utilisateur précise sur une opération.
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

    /// Efface l'historique d'une plateforme (pour le réimporter proprement).
    pub fn delete_crypto_platform(&self, platform: &str) -> Result<usize> {
        Ok(self
            .conn
            .execute("DELETE FROM crypto_txs WHERE platform = ?1", [platform])?)
    }

    /// Plus ancienne et plus récente opération d'une plateforme, par source.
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

    // ----------------------------------------------------------------- cours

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

    /// Enregistre des cours. Un cours saisi à la main n'est jamais remplacé ;
    /// un cours de marché remplace celui tiré d'une opération.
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

    // ------------------------------------------------------- comptes (3916-bis)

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

    /// Retire les valeurs reconstituées d'un compte (avant de les recalculer).
    pub fn delete_valuations_from_source(&self, account_id: i64, source: &str) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM valuations WHERE account_id = ?1 AND source = ?2",
            params![account_id, source],
        )?)
    }

    /// Fixe le cumul versé sur la valeur la plus récente d'un compte.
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
    fn partial_export_keeps_api_and_merges_same_deposit() {
        let s = Store::in_memory().unwrap();
        // Relevé complet : un dépôt et un achat.
        s.save_crypto_txs(
            "binance",
            "csv",
            &[
                dep("2021-05-03T10:50:12Z", 0.5, "st-1"),
                t("2021-06-01T10:00:00Z", 0.1, "st-2"),
            ],
        )
        .unwrap();
        // Historique des dépôts : même dépôt, heure un peu différente ; deux dépôts identiques nouveaux.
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
        // Avant la fin du relevé complet : ignoré ; après : ajouté, même si un export partiel va plus loin.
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
        // Exports partiels d'abord : un retrait classé par l'utilisateur, et un ordre
        // XLM/BTC exécuté en deux fois, une seconde avant ce que dit le relevé.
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
        // Puis le relevé complet.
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
        // Le classement du retrait est gardé.
        let w = txs
            .iter()
            .find(|t| t.ts.to_rfc3339().starts_with("2021-06-01"))
            .unwrap();
        assert_eq!((w.class, w.note.as_str()), (Class::Own, "Ledger"));
        // Plus de BTC « sortis sans entrée connue ».
        let today = "2026-12-06".parse().unwrap();
        let report = tax::analyze(&txs, &Prices::default(), today);
        assert!(
            !report.issues.iter().any(|i| i.code == "missing_history"),
            "{:?}",
            report.issues
        );
        // Un export partiel réimporté ensuite sur la période du relevé n'ajoute rien.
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
        // Relevé français réel (anonymisé) : l'achat par carte n'a que la ligne BTC.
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
        // L'historique « Acheter des cryptos » donne ensuite le montant payé.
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
        // Le fichier couvre jusqu'au 1er mars : remplace api-1, garde api-2.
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
        // Réimport du même fichier : rien de neuf.
        assert_eq!(s.save_crypto_txs("binance", "csv", &csv).unwrap().added, 0);
        // L'API ne réécrit pas la période du fichier.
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
