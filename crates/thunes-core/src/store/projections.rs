//! What the projections start from: the accounts of a scope and the saved
//! scenarios. Read by the Projections screen and by the financial independence
//! figures, so that both use the same assumptions.

use std::collections::{BTreeMap, HashMap};

use chrono::{Months, NaiveDate};

use super::Store;
use crate::error::Result;
use crate::model::{AccountKind, Cents};
use crate::people::{Right, Scope};
use crate::projection::{self, Assumption, Position, Scenario};
use crate::realestate::{SaleTerms, Seller};

pub const SCENARIOS_KEY: &str = "projection.scenarios";

/// Years of loan schedule given to the projections (their longest horizon).
const YEARS: u32 = 60;

impl Store {
    /// Saved scenarios, as written by the Projections screen.
    pub fn scenarios(&self) -> Result<Vec<Scenario>> {
        let raw: Vec<serde_json::Value> = self
            .get_setting(SCENARIOS_KEY)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        Ok(raw
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect())
    }

    /// Return assumptions edited in the reference scenario (the first one).
    pub fn reference_assumptions(&self) -> Result<BTreeMap<AccountKind, Assumption>> {
        Ok(self
            .scenarios()?
            .into_iter()
            .next()
            .map(|s| s.assumptions)
            .unwrap_or_default())
    }

    /// Current net worth of the scope, account by account (active accounts, non-zero value).
    pub fn projection_positions(&self, scope: &Scope, today: NaiveDate) -> Result<Vec<Position>> {
        let db = self.dashboard(scope, today)?;
        let profile = self.finance_profile()?;
        let properties = self.list_properties()?;
        let ownership = self.ownership()?;
        let persons = self.list_persons()?;
        let selected = scope.resolve_persons(&persons);
        let line_fees = self.line_fees(today)?;
        let active = || {
            db.accounts
                .iter()
                .filter(|a| !a.account.archived && a.value_cents != 0)
        };
        // A consumer credit goes down with its monthly payments.
        let credit = |kind| kind == AccountKind::Credit;
        let owed: Cents = active()
            .filter(|a| credit(a.account.kind))
            .map(|a| -a.value_cents.min(0))
            .sum();
        let repaid_monthly = if owed > 0 {
            self.indicators(scope, today)?.debt.consumer_monthly_cents
        } else {
            0
        };
        // Life insurance: premiums known to be paid in before 27/09/2017.
        let last_old_day = NaiveDate::from_ymd_opt(2017, 9, 26).expect("date");
        let mut before_2017: HashMap<i64, Cents> = HashMap::new();
        for v in self
            .all_valuations_shared()?
            .iter()
            .filter(|v| v.date <= last_old_day)
        {
            if let Some(invested) = v.invested_cents {
                before_2017.insert(v.account_id, invested);
            }
        }
        // Deposits left per account; a holder with two accounts of the same capped
        // type still has a single ceiling.
        let mut used: BTreeMap<(AccountKind, Vec<i64>), Cents> = BTreeMap::new();
        for a in active() {
            let basis = a.invested_cents.unwrap_or(a.value_cents);
            *used
                .entry((a.account.kind, holders(&ownership.owners_of(a.account.id))))
                .or_default() += basis;
        }
        let positions = active()
            .map(|a| {
                let kind = a.account.kind;
                let meta = profile.accounts.get(&a.account.id);
                let age_years = meta
                    .and_then(|m| m.opened_on)
                    .map(|o| (today - o).num_days().max(0) as f64 / 365.25);
                let annual_fee =
                    crate::finance::fee::for_account(&a.account, &profile, &line_fees).rate;
                // Real estate: gross value and outstanding principal, prorated to the share owned.
                let property = properties.iter().find(|p| p.account_id == a.account.id);
                let (value_cents, debt_by_year) = match property.filter(|p| !p.loans.is_empty()) {
                    Some(prop) => {
                        // Actual amortization schedule: deferral, tiers, early repayments.
                        let debt_at = |y: u32| {
                            let d = today
                                .checked_add_months(Months::new(12 * y))
                                .unwrap_or(today);
                            (prop.loan_remaining_cents(d) as f64 * a.weight).round() as Cents
                        };
                        let debts: Vec<Cents> = (0..=YEARS).map(debt_at).collect();
                        (a.value_cents + debts[0], debts)
                    }
                    None if credit(kind) && a.value_cents < 0 => {
                        let left = -a.value_cents;
                        // Its rate is unknown: the payments are counted as principal.
                        let share = repaid_monthly as f64 * left as f64 / owed as f64;
                        let debt_at = |y: u32| (left - (share * 12.0 * y as f64) as Cents).max(0);
                        (0, (0..=YEARS).map(debt_at).collect())
                    }
                    None => (a.value_cents, vec![]),
                };
                let fixed_rate = projection::own_rate(kind, meta, today);
                let owners = ownership.owners_of(a.account.id);
                let room_cents = projection::deposit_ceiling_cents(kind).map(|cap| {
                    let cap = (cap as f64 * a.weight).round() as Cents;
                    let own = a.invested_cents.unwrap_or(a.value_cents);
                    // The first account of a holder carries what is left for all.
                    used.remove(&(kind, holders(&owners)))
                        .map_or(0, |all| (cap - all.max(own)).max(0))
                });
                let sale = property.map(|p| {
                    let shares = ownership.economic_shares(a.account.id, &persons, today);
                    let then = ownership.usufruct_at(a.account.id, &persons, p.purchase_date);
                    SaleTerms {
                        property: p.clone(),
                        today,
                        sellers: owners
                            .iter()
                            .filter(|o| {
                                o.right != Right::Usufruct && selected.contains(&o.person_id)
                            })
                            .map(|o| {
                                let share =
                                    f64::from(o.share_bp) / f64::from(crate::people::FULL_SHARE);
                                Seller {
                                    share,
                                    value_share: shares
                                        .iter()
                                        .find(|(id, _)| *id == o.person_id)
                                        .map_or(share, |(_, s)| *s),
                                    price_share: match o.right {
                                        Right::BareOwnership => {
                                            share * (1.0 - then.rate * then.alive_fraction)
                                        }
                                        _ => share,
                                    },
                                }
                            })
                            .collect(),
                    }
                });
                Position {
                    kind,
                    value_cents,
                    // Tax basis: the amount paid in when known, otherwise the current value.
                    invested_cents: a.invested_cents,
                    invested_before_2017_cents: if kind == AccountKind::LifeInsurance {
                        let paid = before_2017.get(&a.account.id).copied().unwrap_or(0);
                        (paid as f64 * a.weight).round() as Cents
                    } else {
                        0
                    },
                    age_years,
                    annual_fee,
                    debt_by_year,
                    fixed_rate,
                    next_rate: fixed_rate
                        .filter(|_| {
                            kind == AccountKind::Pel
                                && meta.is_some_and(|m| m.interest_rate.is_none())
                        })
                        .and_then(|_| projection::pel_switch(meta, today)),
                    room_cents,
                    sale,
                    // Dismembered asset: the nue-propriété (bare ownership) grows with the usufructuary's age.
                    share_outlook: ownership.share_outlook(
                        a.account.id,
                        &selected,
                        &persons,
                        today,
                        YEARS,
                    ),
                }
            })
            .collect();
        Ok(positions)
    }
}

fn holders(owners: &[crate::people::Owner]) -> Vec<i64> {
    let mut ids: Vec<i64> = owners.iter().map(|o| o.person_id).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}
