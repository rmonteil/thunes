//! Storage of stock-market holdings: securities, positions, transactions, prices and cash.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, Row, params};

use super::Store;
use crate::error::{Error, Result};
use crate::model::{Cents, Valuation};
use crate::securities::{
    self, Position, PositionsView, Prices, SecKind, SecTx, Security, TxKind, VALUE_SOURCE,
    holdings_from_txs, round_qty, supports_positions,
};

const CASH_KEY: &str = "securities.cash";

fn security_from_row(r: &Row) -> rusqlite::Result<Security> {
    Ok(Security {
        isin: r.get(0)?,
        name: r.get(1)?,
        symbol: r.get(2)?,
        currency: r.get(3)?,
        kind: SecKind::parse(&r.get::<_, String>(4)?),
        index_code: r.get(5)?,
        country: r.get(6)?,
        sector: r.get(7)?,
        ter: r.get(8)?,
        pea: r.get::<_, Option<i64>>(9)?.map(|x| x != 0),
    })
}

const SECURITY_SELECT: &str = "SELECT isin, name, symbol, currency, kind, index_code, country, sector, ter, pea FROM securities";

fn position_from_row(r: &Row) -> rusqlite::Result<Position> {
    Ok(Position {
        id: r.get(0)?,
        account_id: r.get(1)?,
        isin: r.get(2)?,
        quantity: r.get(3)?,
        unit_cost: r.get(4)?,
        source: r.get(5)?,
    })
}

fn tx_from_row(r: &Row) -> rusqlite::Result<SecTx> {
    let date: String = r.get(4)?;
    Ok(SecTx {
        id: r.get(0)?,
        account_id: r.get(1)?,
        isin: r.get(2)?,
        name: r.get(3)?,
        date: date.parse().unwrap_or_default(),
        kind: TxKind::parse(&r.get::<_, String>(5)?).unwrap_or(TxKind::Dividend),
        quantity: r.get(6)?,
        unit_price: r.get(7)?,
        gross_cents: r.get(8)?,
        fees_cents: r.get(9)?,
        tax_cents: r.get(10)?,
        net_cents: r.get(11)?,
        reference: r.get(12)?,
        source: r.get(13)?,
    })
}

#[derive(Debug, Clone, Default, serde::Serialize, PartialEq)]
pub struct SecSave {
    pub added: usize,
    pub duplicates: usize,
}

impl Store {
    // ------------------------------------------------------------- securities

    pub fn securities(&self) -> Result<HashMap<String, Security>> {
        let mut stmt = self.conn.prepare(SECURITY_SELECT)?;
        let rows = stmt.query_map([], security_from_row)?;
        Ok(rows
            .map(|r| r.map(|s| (s.isin.clone(), s)))
            .collect::<std::result::Result<_, _>>()?)
    }

    pub fn security(&self, isin: &str) -> Result<Option<Security>> {
        Ok(self
            .conn
            .query_row(
                &format!("{SECURITY_SELECT} WHERE isin = ?1"),
                [isin],
                security_from_row,
            )
            .optional()?)
    }

    /// Saves a security record. `edited` = user correction; otherwise, an
    /// already corrected record keeps its fields and only receives what it is missing.
    pub fn upsert_security(&self, s: &Security, edited: bool) -> Result<()> {
        let was_edited: bool = self
            .conn
            .query_row(
                "SELECT edited FROM securities WHERE isin = ?1",
                [&s.isin],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some_and(|e| e != 0);
        if was_edited && !edited {
            self.conn.execute(
                "UPDATE securities SET symbol = COALESCE(symbol, ?2), currency = ?3 WHERE isin = ?1",
                params![s.isin, s.symbol, s.currency],
            )?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO securities (isin, name, symbol, currency, kind, index_code, country, sector, ter, pea, edited)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (isin) DO UPDATE SET name = excluded.name, symbol = COALESCE(excluded.symbol, securities.symbol),
                currency = excluded.currency, kind = excluded.kind, index_code = excluded.index_code, country = excluded.country,
                sector = excluded.sector, ter = excluded.ter, pea = COALESCE(excluded.pea, securities.pea),
                edited = MAX(securities.edited, excluded.edited)",
            params![s.isin, s.name, s.symbol, s.currency, s.kind.as_str(), s.index_code, s.country, s.sector, s.ter, s.pea, edited],
        )?;
        Ok(())
    }

    /// A security's record: the vault's one, otherwise the catalog's (saved), otherwise a minimal record.
    pub fn ensure_security(&self, isin: &str, name: &str) -> Result<Security> {
        if let Some(s) = self.security(isin)? {
            return Ok(s);
        }
        let s = securities::catalog::entry(isin)
            .map(|e| e.security())
            .unwrap_or_else(|| Security::unknown(isin, name));
        self.upsert_security(&s, false)?;
        Ok(s)
    }

    // ------------------------------------------------------------- positions

    pub fn list_positions(&self, account_id: Option<i64>) -> Result<Vec<Position>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, isin, quantity, pru, source FROM positions
             WHERE ?1 IS NULL OR account_id = ?1 ORDER BY account_id, id",
        )?;
        let rows = stmt.query_map([account_id], position_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Adds or replaces a security's position in an account.
    pub fn save_position(
        &self,
        account_id: i64,
        isin: &str,
        quantity: f64,
        pru: Option<f64>,
        source: &str,
    ) -> Result<Position> {
        let account = self.get_account(account_id)?;
        if !supports_positions(account.kind) {
            return Err(Error::Invalid(
                "les lignes de titres ne concernent que les PEA, PEA-PME et comptes-titres".into(),
            ));
        }
        if !(quantity.is_finite() && quantity > 0.0) {
            return Err(Error::Invalid("la quantité doit être positive".into()));
        }
        if pru.is_some_and(|p| !(p.is_finite() && p > 0.0)) {
            return Err(Error::Invalid(
                "le prix de revient doit être positif".into(),
            ));
        }
        self.conn.execute(
            "INSERT INTO positions (account_id, isin, quantity, pru, source) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (account_id, isin) DO UPDATE SET quantity = excluded.quantity, pru = excluded.pru, source = excluded.source",
            params![account_id, isin, round_qty(quantity), pru, source],
        )?;
        Ok(self.conn.query_row(
            "SELECT id, account_id, isin, quantity, pru, source FROM positions WHERE account_id = ?1 AND isin = ?2",
            params![account_id, isin],
            position_from_row,
        )?)
    }

    /// Removes a position; returns the account concerned.
    pub fn delete_position(&self, id: i64) -> Result<i64> {
        let account_id: i64 = self
            .conn
            .query_row(
                "SELECT account_id FROM positions WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        self.conn
            .execute("DELETE FROM positions WHERE id = ?1", [id])?;
        Ok(account_id)
    }

    /// Uninvested cash of each brokerage account.
    pub fn securities_cash(&self) -> Result<BTreeMap<i64, Cents>> {
        Ok(self
            .get_setting(CASH_KEY)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_securities_cash(&self, account_id: i64, cents: Cents) -> Result<()> {
        let mut all = self.securities_cash()?;
        if cents == 0 {
            all.remove(&account_id);
        } else {
            all.insert(account_id, cents);
        }
        self.set_setting(CASH_KEY, &serde_json::to_string(&all).expect("JSON"))
    }

    // ---------------------------------------------------------- transactions

    /// Saves transactions; those already known (same reference) are ignored.
    pub fn save_sec_txs(&self, account_id: i64, txs: &[SecTx]) -> Result<SecSave> {
        let mut out = SecSave::default();
        let tx = self.conn.unchecked_transaction()?;
        for t in txs {
            let n = tx.execute(
                "INSERT OR IGNORE INTO security_txs (account_id, isin, name, date, kind, quantity, unit_price, gross_cents,
                    fees_cents, tax_cents, net_cents, reference, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    account_id, t.isin, t.name, t.date.to_string(), t.kind.as_str(), t.quantity, t.unit_price, t.gross_cents,
                    t.fees_cents, t.tax_cents, t.net_cents, t.reference, t.source
                ],
            )?;
            if n == 0 {
                out.duplicates += 1;
            } else {
                out.added += 1;
            }
        }
        tx.commit()?;
        Ok(out)
    }

    pub fn list_sec_txs(&self, account_id: Option<i64>) -> Result<Vec<SecTx>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, isin, name, date, kind, quantity, unit_price, gross_cents, fees_cents, tax_cents, net_cents,
                    reference, source
             FROM security_txs WHERE ?1 IS NULL OR account_id = ?1 ORDER BY date DESC, id DESC",
        )?;
        let rows = stmt.query_map([account_id], tx_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn delete_sec_tx(&self, id: i64) -> Result<i64> {
        let account_id: i64 = self
            .conn
            .query_row(
                "SELECT account_id FROM security_txs WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        self.conn
            .execute("DELETE FROM security_txs WHERE id = ?1", [id])?;
        Ok(account_id)
    }

    /// Recomputes the positions of these securities from the account's buys and sells.
    pub fn apply_holdings(&self, account_id: i64, isins: &[String]) -> Result<()> {
        let txs = self.list_sec_txs(Some(account_id))?;
        let holdings = holdings_from_txs(&txs);
        for isin in isins {
            match holdings.get(isin) {
                Some(h) if h.quantity > 0.0 => {
                    self.save_position(account_id, isin, h.quantity, h.unit_cost, "operations")?;
                }
                Some(_) => {
                    self.conn.execute(
                        "DELETE FROM positions WHERE account_id = ?1 AND isin = ?2",
                        params![account_id, isin],
                    )?;
                }
                None => {}
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------- prices

    pub fn security_prices(&self) -> Result<Prices> {
        let mut stmt = self
            .conn
            .prepare("SELECT isin, date, price, source FROM security_prices")?;
        let mut out = Prices::default();
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (isin, date, price, source) = row?;
            if let Ok(d) = date.parse::<NaiveDate>() {
                out.by_isin
                    .entry(isin)
                    .or_default()
                    .insert(d, (price, source));
            }
        }
        Ok(out)
    }

    /// Quotation currency read along with prices (Yahoo Finance).
    pub fn set_security_currency(&self, isin: &str, currency: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE securities SET currency = ?2 WHERE isin = ?1",
            params![isin, currency],
        )?;
        Ok(())
    }

    /// Saves prices. A market price does not replace a price entered by hand.
    pub fn save_security_prices(
        &self,
        isin: &str,
        points: &[(NaiveDate, f64)],
        source: &str,
    ) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        for (d, p) in points.iter().filter(|(_, p)| p.is_finite() && *p > 0.0) {
            n += tx.execute(
                "INSERT INTO security_prices (isin, date, price, source) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (isin, date) DO UPDATE SET price = excluded.price, source = excluded.source
                 WHERE security_prices.source != 'manuel' OR excluded.source = 'manuel'",
                params![isin, d.to_string(), p, source],
            )?;
        }
        tx.commit()?;
        Ok(n)
    }

    // ------------------------------------------------------------- value

    pub fn positions_view(&self, account_id: i64, today: NaiveDate) -> Result<PositionsView> {
        let positions = self.list_positions(Some(account_id))?;
        let secs = self.securities()?;
        let prices = self.security_prices()?;
        let cash = self
            .securities_cash()?
            .get(&account_id)
            .copied()
            .unwrap_or(0);
        let txs = self.list_sec_txs(Some(account_id))?;
        let mut view =
            securities::value_positions(account_id, &positions, &secs, &prices, cash, &txs, today);
        if view
            .lines
            .iter()
            .any(|l| crate::fx::is_foreign(&l.security.currency))
        {
            securities::apply_fx(&mut view, &txs, &self.fx_table()?);
        }
        if !view.realized.is_empty() {
            let others = self.isins_of_other_securities_accounts(account_id)?;
            view.sold_also_elsewhere = securities::sold_also_elsewhere(&view.realized, &others);
        }
        Ok(view)
    }

    /// ISINs bought, sold or held on the ordinary securities accounts other than
    /// this one (nothing when this one is not an ordinary securities account: a
    /// PEA has its own cost and nothing to declare).
    pub fn isins_of_other_securities_accounts(
        &self,
        account_id: i64,
    ) -> Result<std::collections::HashSet<String>> {
        let cto: std::collections::HashSet<i64> = self
            .list_accounts()?
            .iter()
            .filter(|a| a.kind == crate::model::AccountKind::Cto)
            .map(|a| a.id)
            .collect();
        if !cto.contains(&account_id) {
            return Ok(Default::default());
        }
        let other = |id: i64| id != account_id && cto.contains(&id);
        let mut isins: std::collections::HashSet<String> = self
            .list_sec_txs(None)?
            .into_iter()
            .filter(|t| other(t.account_id) && t.kind != securities::TxKind::Dividend)
            .map(|t| t.isin)
            .collect();
        isins.extend(
            self.list_positions(None)?
                .into_iter()
                .filter(|p| other(p.account_id))
                .map(|p| p.isin),
        );
        Ok(isins)
    }

    /// Average fees of the positions of each account that has some (see `securities::line_fee`):
    /// one of the sources of the single fee estimate (`finance::fee`).
    pub fn line_fees(&self, today: NaiveDate) -> Result<BTreeMap<i64, f64>> {
        let positions = self.list_positions(None)?;
        if positions.is_empty() {
            return Ok(BTreeMap::new());
        }
        let secs = self.securities()?;
        let prices = self.security_prices()?;
        let cash = self.securities_cash()?;
        let mut by_account: BTreeMap<i64, Vec<Position>> = BTreeMap::new();
        for p in positions {
            by_account.entry(p.account_id).or_default().push(p);
        }
        let mut out = BTreeMap::new();
        for (id, pos) in by_account {
            let view = securities::value_positions(
                id,
                &pos,
                &secs,
                &prices,
                cash.get(&id).copied().unwrap_or(0),
                &[],
                today,
            );
            if let Some(f) = securities::line_fee(&view) {
                out.insert(id, f);
            }
        }
        Ok(out)
    }

    /// Today's value of an account that has positions: quantities × prices + cash.
    /// A value entered by hand on the same day is kept.
    pub fn refresh_positions_value(
        &self,
        account_id: i64,
        today: NaiveDate,
    ) -> Result<Option<Valuation>> {
        let view = self.positions_view(account_id, today)?;
        if view.lines.is_empty() {
            // No positions left: today's computed value no longer has a reason to exist.
            self.conn.execute(
                "DELETE FROM valuations WHERE account_id = ?1 AND date = ?2 AND source = ?3",
                params![account_id, today.to_string(), VALUE_SOURCE],
            )?;
            return Ok(None);
        }
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT source FROM valuations WHERE account_id = ?1 AND date = ?2",
                params![account_id, today.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if existing.as_deref().is_some_and(|s| s != VALUE_SOURCE) {
            return Ok(None);
        }
        // Foreign-currency brokerage account: the value is saved in its currency.
        let Some(total) = self.eur_to_account(account_id, view.total_cents, today)? else {
            return Ok(None);
        };
        Ok(Some(self.set_valuation(
            account_id,
            today,
            total,
            VALUE_SOURCE,
        )?))
    }

    /// Accounts that have at least one position.
    pub fn accounts_with_positions(&self) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT account_id FROM positions ORDER BY account_id")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn pea(s: &Store) -> i64 {
        s.create_account(&NewAccount {
            name: "PEA".into(),
            institution: "BoursoBank".into(),
            kind: AccountKind::Pea,
        })
        .unwrap()
        .id
    }

    #[test]
    fn lines_value_the_account_without_touching_manual_values() {
        let s = Store::in_memory().unwrap();
        let id = pea(&s);
        s.set_valuation_with_invested(id, d("2026-01-01"), 5_000_00, Some(5_000_00), "manual")
            .unwrap();
        s.ensure_security("FR001400U5Q4", "").unwrap();
        s.save_position(id, "FR001400U5Q4", 1000.0, Some(5.0), "saisie")
            .unwrap();
        s.save_security_prices("FR001400U5Q4", &[(d("2026-12-04"), 6.0)], "marche")
            .unwrap();
        s.set_securities_cash(id, 120_00).unwrap();
        let v = s
            .refresh_positions_value(id, d("2026-12-05"))
            .unwrap()
            .unwrap();
        assert_eq!((v.value_cents, v.source.as_str()), (6_120_00, VALUE_SOURCE));
        // January's contribution remains the reference.
        assert_eq!(s.list_valuations(id).unwrap().len(), 2);
        // A value entered on the same day wins.
        s.set_valuation(id, d("2026-12-06"), 7_000_00, "manual")
            .unwrap();
        assert!(
            s.refresh_positions_value(id, d("2026-12-06"))
                .unwrap()
                .is_none()
        );
        // Position removed: today's computed value disappears.
        let p = s.list_positions(Some(id)).unwrap()[0].id;
        s.delete_position(p).unwrap();
        assert!(
            s.refresh_positions_value(id, d("2026-12-05"))
                .unwrap()
                .is_none()
        );
        assert!(
            s.list_valuations(id)
                .unwrap()
                .iter()
                .all(|v| v.source != VALUE_SOURCE)
        );
    }

    #[test]
    fn only_brokerage_accounts_have_lines() {
        let s = Store::in_memory().unwrap();
        let savings = s
            .create_account(&NewAccount {
                name: "Livret".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap()
            .id;
        assert!(
            s.save_position(savings, "FR001400U5Q4", 1.0, None, "saisie")
                .is_err()
        );
    }

    /// Same security on two securities accounts (professional audit, A5): 10 shares
    /// bought €100 on A, 10 bought €200 on B, 10 sold €250 on A. Per account the gain
    /// is 2,500 − 1,000 = €1,500; at the average cost over both accounts (€150) it
    /// would be €1,000. Thunes keeps the per-account figure and says so on the sale.
    #[test]
    fn same_security_on_two_securities_accounts_is_flagged() {
        let s = Store::in_memory().unwrap();
        let account = |name: &str, kind| {
            s.create_account(&NewAccount {
                name: name.into(),
                institution: String::new(),
                kind,
            })
            .unwrap()
            .id
        };
        let (a, b) = (account("A", AccountKind::Cto), account("B", AccountKind::Cto));
        let t = |r: &str, kind, net| SecTx {
            id: 0,
            account_id: 0,
            isin: "LU1681043599".into(),
            name: "CW8".into(),
            date: d(if kind == TxKind::Sell { "2026-05-04" } else { "2024-01-08" }),
            kind,
            quantity: 10.0,
            unit_price: None,
            gross_cents: None,
            fees_cents: 0,
            tax_cents: 0,
            net_cents: net,
            reference: r.into(),
            source: "test".into(),
        };
        s.save_sec_txs(a, &[t("a1", TxKind::Buy, 1_000_00), t("a2", TxKind::Sell, 2_500_00)])
            .unwrap();
        let alone = s.positions_view(a, d("2026-12-31")).unwrap();
        assert_eq!(alone.realized[0].gain_cents, Some(1_500_00));
        assert!(alone.sold_also_elsewhere.is_empty());
        s.save_sec_txs(b, &[t("b1", TxKind::Buy, 2_000_00)]).unwrap();
        let view = s.positions_view(a, d("2026-12-31")).unwrap();
        assert_eq!(view.realized[0].gain_cents, Some(1_500_00));
        assert_eq!(view.sold_also_elsewhere, vec!["CW8".to_string()]);
        // Nothing sold on B, and a PEA has its own cost: no warning there.
        assert!(s.positions_view(b, d("2026-12-31")).unwrap().sold_also_elsewhere.is_empty());
        let p = pea(&s);
        s.save_sec_txs(p, &[t("p1", TxKind::Buy, 1_000_00), t("p2", TxKind::Sell, 2_500_00)])
            .unwrap();
        assert!(s.positions_view(p, d("2026-12-31")).unwrap().sold_also_elsewhere.is_empty());
    }

    #[test]
    fn imported_trades_rebuild_lines_and_skip_duplicates() {
        let s = Store::in_memory().unwrap();
        let id = pea(&s);
        let t = |r: &str, kind, q, net| SecTx {
            id: 0,
            account_id: 0,
            isin: "LU1681043599".into(),
            name: "CW8".into(),
            date: d("2024-01-08"),
            kind,
            quantity: q,
            unit_price: None,
            gross_cents: None,
            fees_cents: 0,
            tax_cents: 0,
            net_cents: net,
            reference: r.into(),
            source: "boursobank".into(),
        };
        let r = s
            .save_sec_txs(
                id,
                &[
                    t("a", TxKind::Buy, 10.0, 4_000_00),
                    t("b", TxKind::Dividend, 10.0, 12_00),
                ],
            )
            .unwrap();
        assert_eq!(r.added, 2);
        let r = s
            .save_sec_txs(id, &[t("a", TxKind::Buy, 10.0, 4_000_00)])
            .unwrap();
        assert_eq!(r.duplicates, 1);
        s.apply_holdings(id, &["LU1681043599".into()]).unwrap();
        let p = &s.list_positions(Some(id)).unwrap()[0];
        assert_eq!(
            (p.quantity, p.unit_cost, p.source.as_str()),
            (10.0, Some(400.0), "operations")
        );
        s.save_sec_txs(id, &[t("c", TxKind::Sell, 10.0, 4_100_00)])
            .unwrap();
        s.apply_holdings(id, &["LU1681043599".into()]).unwrap();
        assert!(s.list_positions(Some(id)).unwrap().is_empty());
    }

    #[test]
    fn manual_price_wins_over_market_and_edited_security_is_kept() {
        let s = Store::in_memory().unwrap();
        s.save_security_prices("X", &[(d("2026-01-01"), 10.0)], "manuel")
            .unwrap();
        s.save_security_prices("X", &[(d("2026-01-01"), 11.0)], "marche")
            .unwrap();
        assert_eq!(
            s.security_prices()
                .unwrap()
                .at("X", d("2026-01-02"))
                .unwrap()
                .1,
            10.0
        );
        let mut sec = Security::unknown("FR0010315770", "Mon fonds");
        sec.ter = Some(0.003);
        s.upsert_security(&sec, true).unwrap();
        let mut auto = Security::unknown("FR0010315770", "AUTRE NOM");
        auto.symbol = Some("WLD.PA".into());
        s.upsert_security(&auto, false).unwrap();
        let got = s.security("FR0010315770").unwrap().unwrap();
        assert_eq!(
            (got.name.as_str(), got.ter, got.symbol.as_deref()),
            ("Mon fonds", Some(0.003), Some("WLD.PA"))
        );
    }
}
