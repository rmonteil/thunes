//! ECB exchange rates and foreign-currency accounts (see `crate::fx`).
//!
//! A foreign-currency account keeps its amounts in its currency in `valuations` and
//! `operations`. The "all accounts" reads (`all_valuations`,
//! `operations_since`, `all_operation_rows`, `latest_value`) return them in euros.

use std::collections::{BTreeMap, HashMap};

use chrono::{Days, NaiveDate};
use rusqlite::params;

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::fx::{self, FxSummary, FxTable};
use crate::model::{Account, Cents, Valuation};

/// First day published by the ECB (EXR series).
pub const ECB_FIRST_DAY: (i32, u32, u32) = (1999, 1, 4);

impl Store {
    /// All stored rates.
    pub fn fx_table(&self) -> Result<FxTable> {
        let mut stmt = self
            .conn
            .prepare("SELECT currency, date, rate FROM fx_rates")?;
        let mut t = FxTable::default();
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                parse_date(1, &r.get::<_, String>(1)?)?,
                r.get::<_, f64>(2)?,
            ))
        })?;
        for row in rows {
            let (c, d, v) = row?;
            t.insert(&c, d, v);
        }
        Ok(t)
    }

    /// Saves rates (currency units per €1). An ECB rate replaces a
    /// manually entered rate on the same day; an entered rate does not replace the ECB one.
    pub fn save_fx_rates(
        &self,
        rates: &BTreeMap<String, BTreeMap<NaiveDate, f64>>,
        source: &str,
    ) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO fx_rates (currency, date, rate, source) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (currency, date) DO UPDATE SET rate = excluded.rate, source = excluded.source
                 WHERE fx_rates.source != 'bce' OR excluded.source = 'bce'",
            )?;
            for (cur, series) in rates {
                if !fx::is_foreign(cur) {
                    continue;
                }
                for (d, r) in series {
                    if *r > 0.0 && r.is_finite() {
                        n += stmt.execute(params![cur, d.to_string(), r, source])?;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(n)
    }

    /// Manually entered rate (offline, currency not published by the ECB).
    pub fn set_fx_rate(&self, currency: &str, date: NaiveDate, rate: f64) -> Result<()> {
        if !fx::is_foreign(currency) || !(rate > 0.0 && rate.is_finite()) {
            return Err(Error::Invalid(
                "taux de change invalide : indique combien vaut 1 € dans la devise".into(),
            ));
        }
        let mut m = BTreeMap::new();
        m.insert(currency.to_owned(), BTreeMap::from([(date, rate)]));
        self.save_fx_rates(&m, "manuel")?;
        Ok(())
    }

    /// Currency of each account that is not in euros.
    pub(crate) fn foreign_currencies(&self) -> Result<HashMap<i64, String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, currency FROM accounts WHERE currency != 'EUR' AND currency != ''",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Currencies to download and start date: from the first value or
    /// transaction of the accounts concerned (at least one year, for the 12-month
    /// exchange-rate effect), or following on from the rates already stored.
    pub fn fx_needs(&self, today: NaiveDate) -> Result<Vec<(String, NaiveDate)>> {
        let foreign = self.foreign_currencies()?;
        if foreign.is_empty() {
            return Ok(vec![]);
        }
        let first_ecb = NaiveDate::from_ymd_opt(ECB_FIRST_DAY.0, ECB_FIRST_DAY.1, ECB_FIRST_DAY.2)
            .expect("date");
        let mut earliest: BTreeMap<String, NaiveDate> = BTreeMap::new();
        for (id, cur) in &foreign {
            let first: Option<String> = self.conn.query_row(
                "SELECT MIN(d) FROM (SELECT MIN(date) AS d FROM valuations WHERE account_id = ?1
                                     UNION ALL SELECT MIN(date) FROM operations WHERE account_id = ?1)",
                [id],
                |r| r.get(0),
            )?;
            let first = first
                .and_then(|s| s.parse::<NaiveDate>().ok())
                .unwrap_or(today);
            let start = first.min(today - Days::new(400)) - Days::new(7);
            let e = earliest.entry(cur.clone()).or_insert(start);
            *e = (*e).min(start);
        }
        let table = self.fx_table()?;
        let mut out = vec![];
        for (cur, start) in earliest {
            let start = start.max(first_ecb);
            let from = match table
                .rates
                .get(&cur)
                .and_then(|s| Some((*s.keys().next()?, *s.keys().next_back()?)))
            {
                Some((lo, hi)) if lo <= start + Days::new(10) => hi + Days::new(1),
                _ => start,
            };
            if from <= today {
                out.push((cur, from));
            }
        }
        Ok(out)
    }

    /// Changes an account's currency. `convert`: the amounts already stored
    /// were in the old currency and are converted, at the rate of their date;
    /// otherwise they are kept as is (they were already in the new currency).
    pub fn set_account_currency(&self, id: i64, currency: &str, convert: bool) -> Result<Account> {
        let account = self.get_account(id)?;
        let currency = currency.trim().to_ascii_uppercase();
        if !fx::is_known(&currency) {
            return Err(Error::Invalid(format!("devise inconnue : {currency}")));
        }
        if fx::is_foreign(&currency) && !fx::allows_currency(account.kind) {
            return Err(Error::Invalid(
                "ce type de compte est toujours en euros".into(),
            ));
        }
        if account.currency == currency {
            return Ok(account);
        }
        let tx = self.conn.unchecked_transaction()?;
        if convert {
            let t = self.fx_table()?;
            let old = account.currency.clone();
            let conv = |cents: Cents, d: NaiveDate| -> Result<Cents> {
                t.to_eur(cents, &old, d)
                    .and_then(|eur| t.from_eur(eur, &currency, d))
                    .ok_or_else(|| Error::Invalid("taux de change BCE pas encore téléchargés : réessaie une fois connecté à internet".into()))
            };
            let vals: Vec<(i64, NaiveDate, Cents, Option<Cents>)> = {
                let mut stmt = tx.prepare("SELECT id, date, value_cents, invested_cents FROM valuations WHERE account_id = ?1")?;
                let rows = stmt.query_map([id], |r| {
                    Ok((
                        r.get(0)?,
                        parse_date(1, &r.get::<_, String>(1)?)?,
                        r.get(2)?,
                        r.get(3)?,
                    ))
                })?;
                rows.collect::<std::result::Result<_, _>>()?
            };
            for (vid, d, v, inv) in vals {
                let inv = inv.map(|i| conv(i, d)).transpose()?;
                tx.execute(
                    "UPDATE valuations SET value_cents = ?2, invested_cents = ?3 WHERE id = ?1",
                    params![vid, conv(v, d)?, inv],
                )?;
            }
            let ops: Vec<(i64, NaiveDate, Cents)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, date, amount_cents FROM operations WHERE account_id = ?1",
                )?;
                let rows = stmt.query_map([id], |r| {
                    Ok((
                        r.get(0)?,
                        parse_date(1, &r.get::<_, String>(1)?)?,
                        r.get(2)?,
                    ))
                })?;
                rows.collect::<std::result::Result<_, _>>()?
            };
            for (oid, d, a) in ops {
                tx.execute(
                    "UPDATE operations SET amount_cents = ?2 WHERE id = ?1",
                    params![oid, conv(a, d)?],
                )?;
            }
        }
        tx.execute(
            "UPDATE accounts SET currency = ?2 WHERE id = ?1",
            params![id, currency],
        )?;
        tx.commit()?;
        self.get_account(id)
    }

    /// Foreign-currency values of foreign-currency accounts (date, amount), for the summary.
    pub fn native_points(&self) -> Result<BTreeMap<i64, Vec<(NaiveDate, Cents)>>> {
        let foreign = self.foreign_currencies()?;
        let mut out: BTreeMap<i64, Vec<(NaiveDate, Cents)>> = BTreeMap::new();
        for id in foreign.keys() {
            out.insert(
                *id,
                self.list_valuations(*id)?
                    .into_iter()
                    .map(|v| (v.date, v.value_cents))
                    .rev()
                    .collect(),
            );
        }
        Ok(out)
    }

    /// Summary of foreign-currency accounts: exposure per currency, 12-month exchange-rate effect.
    pub fn fx_summary(&self, today: NaiveDate) -> Result<FxSummary> {
        Ok(fx::summarize(
            &self.list_accounts()?,
            &self.native_points()?,
            &self.fx_table()?,
            today,
        ))
    }

    /// Converts the valuations of foreign-currency accounts to euros (`rows` sorted
    /// by date). An account's latest value uses the latest known rate; the
    /// cumulative deposits convert each deposit at the rate of its date. Without any rate
    /// for the currency, the account's values are dropped (see `FxSummary::missing_rates`).
    pub(crate) fn valuations_in_eur(&self, rows: Vec<Valuation>) -> Result<Vec<Valuation>> {
        let foreign = self.foreign_currencies()?;
        if foreign.is_empty() {
            return Ok(rows);
        }
        let t = self.fx_table()?;
        let mut last: HashMap<i64, NaiveDate> = HashMap::new();
        for v in rows.iter().filter(|v| foreign.contains_key(&v.account_id)) {
            let e = last.entry(v.account_id).or_insert(v.date);
            *e = (*e).max(v.date);
        }
        // Cumulative deposits: (last cumulative total in currency, converted cumulative total).
        let mut invested: HashMap<i64, (Cents, Cents)> = HashMap::new();
        let mut out = Vec::with_capacity(rows.len());
        for mut v in rows {
            let Some(cur) = foreign.get(&v.account_id) else {
                out.push(v);
                continue;
            };
            let latest = last.get(&v.account_id) == Some(&v.date);
            let rate = if latest {
                t.latest(cur)
            } else {
                t.rate(cur, v.date)
            };
            let Some((_, rate)) = rate else { continue };
            if let Some(inv) = v.invested_cents {
                let (prev_native, prev_eur) =
                    invested.get(&v.account_id).copied().unwrap_or((0, 0));
                let delta_eur = t.to_eur(inv - prev_native, cur, v.date).unwrap_or(0);
                invested.insert(v.account_id, (inv, prev_eur + delta_eur));
                v.invested_cents = Some(prev_eur + delta_eur);
            }
            v.value_cents = (v.value_cents as f64 / rate).round() as Cents;
            out.push(v);
        }
        Ok(out)
    }

    /// Converts an account amount to euros at the rate of its date (transactions).
    pub(crate) fn op_converter(
        &self,
    ) -> Result<impl Fn(i64, Cents, NaiveDate) -> Option<(Cents, String)> + use<>> {
        let foreign = self.foreign_currencies()?;
        let t = if foreign.is_empty() {
            FxTable::default()
        } else {
            self.fx_table()?
        };
        Ok(move |account_id: i64, cents: Cents, date: NaiveDate| {
            let cur = foreign.get(&account_id)?;
            Some((t.to_eur(cents, cur, date).unwrap_or(0), cur.clone()))
        })
    }

    /// Euro amount of an account value at the latest known rate (current value).
    pub(crate) fn latest_in_eur(&self, account_id: i64, cents: Cents) -> Result<Cents> {
        let foreign = self.foreign_currencies()?;
        let Some(cur) = foreign.get(&account_id) else {
            return Ok(cents);
        };
        Ok(self
            .fx_table()?
            .latest(cur)
            .map_or(0, |(_, r)| (cents as f64 / r).round() as Cents))
    }

    /// Euros → account currency at today's rate (value computed from euro prices).
    pub(crate) fn eur_to_account(
        &self,
        account_id: i64,
        eur_cents: Cents,
        date: NaiveDate,
    ) -> Result<Option<Cents>> {
        let foreign = self.foreign_currencies()?;
        let Some(cur) = foreign.get(&account_id) else {
            return Ok(Some(eur_cents));
        };
        Ok(self.fx_table()?.from_eur(eur_cents, cur, date))
    }
}

/// Parts of a split transaction of a foreign-currency account, converted to euros
/// pro rata: the sum of the parts stays exactly the converted amount.
pub(crate) fn scale_parts(
    parts: &mut [crate::finance::split::SplitPart],
    native_total: Cents,
    eur_total: Cents,
) {
    if parts.is_empty() || native_total == 0 || native_total == eur_total {
        return;
    }
    let mut done = 0;
    let n = parts.len();
    for (i, p) in parts.iter_mut().enumerate() {
        p.amount_cents = if i + 1 == n {
            eur_total - done
        } else {
            (p.amount_cents as f64 * eur_total as f64 / native_total as f64).round() as Cents
        };
        done += p.amount_cents;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountKind, NewAccount};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn rates(s: &Store) {
        let mut m = BTreeMap::new();
        m.insert(
            "USD".to_owned(),
            BTreeMap::from([(d("2026-01-02"), 1.25), (d("2026-12-04"), 1.0)]),
        );
        s.save_fx_rates(&m, "bce").unwrap();
    }

    #[test]
    fn foreign_account_is_converted_in_household_reads() {
        let s = Store::in_memory().unwrap();
        let a = s
            .create_account(&NewAccount {
                name: "Wise USD".into(),
                institution: "Wise".into(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        let e = s
            .create_account(&NewAccount {
                name: "Courant".into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        rates(&s);
        s.set_account_currency(a.id, "USD", false).unwrap();
        s.set_valuation(a.id, d("2026-01-10"), 1_000_00, "manual")
            .unwrap();
        s.set_valuation(a.id, d("2026-06-10"), 2_000_00, "manual")
            .unwrap();
        s.set_valuation(e.id, d("2026-06-10"), 500_00, "manual")
            .unwrap();
        // The account record stays in dollars.
        assert_eq!(s.list_valuations(a.id).unwrap()[0].value_cents, 2_000_00);
        let all = s.all_valuations().unwrap();
        let usd: Vec<Cents> = all
            .iter()
            .filter(|v| v.account_id == a.id)
            .map(|v| v.value_cents)
            .collect();
        // $1,000 at the January rate (€0.80), the latest value at the latest rate (€1).
        assert_eq!(usd, vec![800_00, 2_000_00]);
        assert_eq!(
            all.iter()
                .find(|v| v.account_id == e.id)
                .unwrap()
                .value_cents,
            500_00
        );
        assert_eq!(s.latest_value(a.id).unwrap().unwrap().1, 2_000_00);
        let sum = s.fx_summary(d("2026-12-06")).unwrap();
        assert_eq!(sum.exposures[0].native_cents, 2_000_00);
        assert_eq!(sum.exposures[0].eur_cents, Some(2_000_00));
    }

    #[test]
    fn invested_is_converted_at_each_deposit_date() {
        let s = Store::in_memory().unwrap();
        let a = s
            .create_account(&NewAccount {
                name: "IBKR".into(),
                institution: String::new(),
                kind: AccountKind::Cto,
            })
            .unwrap();
        rates(&s);
        s.set_account_currency(a.id, "USD", false).unwrap();
        s.set_valuation_with_invested(a.id, d("2026-01-10"), 1_000_00, Some(1_000_00), "manual")
            .unwrap();
        s.set_valuation_with_invested(a.id, d("2026-12-05"), 2_500_00, Some(2_000_00), "manual")
            .unwrap();
        let all = s.all_valuations().unwrap();
        // $1,000 deposited at €0.80 then $1,000 at €1: €1,800 deposited.
        assert_eq!(all[1].invested_cents, Some(1_800_00));
        assert_eq!(all[1].value_cents, 2_500_00);
    }

    #[test]
    fn changing_currency_can_convert_existing_amounts() {
        let s = Store::in_memory().unwrap();
        let a = s
            .create_account(&NewAccount {
                name: "Compte".into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        rates(&s);
        s.set_valuation(a.id, d("2026-12-04"), 1_000_00, "manual")
            .unwrap();
        s.set_account_currency(a.id, "USD", true).unwrap();
        assert_eq!(s.list_valuations(a.id).unwrap()[0].value_cents, 1_000_00);
        s.set_account_currency(a.id, "EUR", false).unwrap();
        s.set_valuation(a.id, d("2026-01-05"), 800_00, "manual")
            .unwrap();
        s.set_account_currency(a.id, "USD", true).unwrap();
        let v = s.list_valuations(a.id).unwrap();
        assert_eq!(v[1].value_cents, 1_000_00); // €800 × 1.25
        // A Livret A stays in euros.
        let la = s
            .create_account(&NewAccount {
                name: "LA".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        assert!(s.set_account_currency(la.id, "USD", false).is_err());
        assert!(s.set_account_currency(a.id, "XXX", false).is_err());
    }

    #[test]
    fn split_parts_keep_the_converted_total() {
        use crate::finance::categorize::OpCategory;
        use crate::finance::split::SplitPart;
        let part = |c| SplitPart {
            amount_cents: c,
            category: OpCategory::Savings,
            custom: None,
            note: String::new(),
        };
        let mut parts = vec![part(-3_333), part(-3_333), part(-3_334)];
        scale_parts(&mut parts, -10_000, -8_001);
        assert_eq!(parts.iter().map(|p| p.amount_cents).sum::<Cents>(), -8_001);
        assert_eq!(parts[0].amount_cents, -2_667);
    }

    #[test]
    fn needs_start_from_history_then_continue() {
        let s = Store::in_memory().unwrap();
        let a = s
            .create_account(&NewAccount {
                name: "Wise".into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        assert!(s.fx_needs(d("2026-12-06")).unwrap().is_empty());
        s.set_account_currency(a.id, "CHF", false).unwrap();
        s.set_valuation(a.id, d("2020-03-01"), 100_00, "manual")
            .unwrap();
        let n = s.fx_needs(d("2026-12-06")).unwrap();
        assert_eq!(n, vec![("CHF".to_owned(), d("2020-02-23"))]);
        let mut m = BTreeMap::new();
        m.insert(
            "CHF".to_owned(),
            BTreeMap::from([(d("2020-02-24"), 1.06), (d("2026-12-04"), 0.9223)]),
        );
        s.save_fx_rates(&m, "bce").unwrap();
        assert_eq!(
            s.fx_needs(d("2026-12-06")).unwrap(),
            vec![("CHF".to_owned(), d("2026-12-05"))]
        );
        // A manual rate does not replace the ECB one.
        s.set_fx_rate("CHF", d("2026-12-04"), 2.0).unwrap();
        assert_eq!(s.fx_table().unwrap().latest("CHF").unwrap().1, 0.9223);
    }
}
