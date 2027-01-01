//! Assembles the net-worth report (bilan patrimonial) of a scope. No calculations of its own: the
//! totals come from the indicators (same figures as the home screen), the rows from the
//! dashboard, the beneficiaries and donations from the "for my loved ones" file.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};

use super::Store;
use super::dossier::{owners_text, relation_label, usage_label};
use crate::bilan::{
    AssetGroup, AssetRow, Bilan, BilanOptions, Budget, ContractRow, DebtRow, DonationRow, Family,
    FamilyMember, PositionRow, PositionsBlock, PropertyRow, Share, TaxLine, Totals, Transmission,
    ValueOrigin,
};
use crate::dossier::kind_label;
use crate::error::Result;
use crate::finance::{Indicators, Source};
use crate::loan::LoanKind;
use crate::model::{AccountKind, Category, Cents};
use crate::people::{Relation, Right, Scope};
use crate::realestate::PropertyType;

/// Fixed category order (the app's order, which determines their color).
const CATEGORIES: [Category; 8] = [
    Category::Cash,
    Category::RegulatedSavings,
    Category::Stocks,
    Category::InsuranceAndRetirement,
    Category::Crypto,
    Category::RealEstate,
    Category::Other,
    Category::Debts,
];

pub(crate) fn category_label(c: Category) -> &'static str {
    match c {
        Category::Cash => "Liquidités",
        Category::RegulatedSavings => "Épargne réglementée",
        Category::Stocks => "Bourse",
        Category::InsuranceAndRetirement => "Assurance vie et retraite",
        Category::Crypto => "Cryptomonnaies",
        Category::RealEstate => "Immobilier",
        Category::Other => "Autres biens",
        Category::Debts => "Dettes",
    }
}

fn color_of(c: Category) -> usize {
    CATEGORIES.iter().position(|x| *x == c).unwrap_or(7)
}

fn property_type_label(t: PropertyType) -> &'static str {
    match t {
        PropertyType::Apartment => "Appartement",
        PropertyType::House => "Maison",
        PropertyType::Land => "Terrain",
        PropertyType::Parking => "Parking",
        PropertyType::Other => "Bien",
    }
}

fn source_label(s: Source, months: u32) -> String {
    match s {
        Source::Operations => format!("mesurée sur {months} mois d'opérations bancaires"),
        Source::NetWorth => "mesurée sur l'évolution du patrimoine".into(),
        Source::Budget => "budget déclaré".into(),
        Source::Unavailable => "non mesurée".into(),
    }
}

fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} et {last}", init.join(", ")),
    }
}

/// Last day of the month of `d`.
fn month_end(d: NaiveDate) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap_or(d);
    first
        .checked_add_months(Months::new(1))
        .and_then(|n| n.pred_opt())
        .unwrap_or(d)
}

/// Beyond this difference between declared and observed income, the PDF says so:
/// its two ratios are then measured on very different bases.
const INCOME_GAP: f64 = 0.2;

/// Net worth at month end (at most 10 years), from the history.
fn monthly_history(points: &[(NaiveDate, Cents)], today: NaiveDate) -> Vec<(NaiveDate, Cents)> {
    let Some(first) = points.iter().map(|p| p.0).min() else {
        return vec![];
    };
    let start = first.max(today.checked_sub_months(Months::new(120)).unwrap_or(first));
    let mut out = Vec::new();
    let mut m = month_end(start);
    loop {
        let at = m.min(today);
        let idx = points.partition_point(|p| p.0 <= at);
        if idx > 0 {
            out.push((at, points[idx - 1].1));
        }
        if m >= today {
            break;
        }
        m = month_end(m.succ_opt().unwrap_or(m));
    }
    out
}

impl Store {
    /// The net-worth report of a scope, from the indicators of the same
    /// scope (computed by the caller, which has the salary data, etc.).
    pub fn bilan(
        &self,
        scope: &Scope,
        today: NaiveDate,
        ind: &Indicators,
        options: BilanOptions,
    ) -> Result<Bilan> {
        let persons = self.list_persons()?;
        let names: HashMap<i64, String> = persons.iter().map(|p| (p.id, p.name.clone())).collect();
        let me = self.me()?;
        let ownership = self.ownership()?;
        let db = self.dashboard(scope, today)?;
        let properties: HashMap<i64, crate::realestate::Property> = self
            .list_properties()?
            .into_iter()
            .map(|p| (p.account_id, p))
            .collect();
        let meta = self.finance_profile()?.accounts;
        // Latest value (date, amount, origin) of each account.
        let mut last: HashMap<i64, (NaiveDate, Cents, String)> = HashMap::new();
        for v in self
            .all_valuations()?
            .into_iter()
            .filter(|v| v.date <= today)
        {
            let e = last
                .entry(v.account_id)
                .or_insert((v.date, v.value_cents, v.source.clone()));
            if v.date >= e.0 {
                *e = (v.date, v.value_cents, v.source);
            }
        }

        let mut props = Vec::new();
        let mut groups: BTreeMap<usize, AssetGroup> = BTreeMap::new();
        let mut debts = Vec::new();
        let mut by_cat: BTreeMap<usize, Cents> = BTreeMap::new();
        let (mut verified, mut gross) = (0 as Cents, 0 as Cents);
        let mut has_dismemberment = false;
        let mut has_estimated_property = false;
        let mut positions = Vec::new();
        let with_positions = self.accounts_with_positions()?;

        for s in &db.accounts {
            let a = &s.account;
            if s.weight <= 0.0 && s.value_cents == 0 {
                continue;
            }
            if a.archived && s.value_cents == 0 && s.full_value_cents == 0 {
                continue;
            }
            let owners = ownership.owners_of(a.id);
            if owners.iter().any(|o| o.right != Right::FullOwnership) {
                has_dismemberment = true;
            }
            let owners_label = if owners.is_empty() {
                names
                    .get(&me)
                    .map(|n| format!("{n} 100 %"))
                    .unwrap_or_default()
            } else {
                owners_text(&owners, &names)
            };
            let (value_date, origin) = match last.get(&a.id) {
                Some((d, _, src)) => (Some(*d), ValueOrigin::of_source(src)),
                None => (s.last_date, ValueOrigin::Entered),
            };
            let loan_counted = s.loan_cents.unwrap_or(0);
            let counted_gross = s.value_cents + loan_counted;
            let cat = a.kind.category();

            if let Some(p) = properties.get(&a.id) {
                let whole_gross = s.full_value_cents + p.loan_remaining_cents(today);
                if origin == ValueOrigin::MarketEstimate {
                    has_estimated_property = true;
                }
                let mut desc = vec![property_type_label(p.property_type).to_string()];
                if let Some(m2) = p.surface_m2.filter(|m| *m > 0.0) {
                    desc[0].push_str(&format!(", {} m²", m2.round() as i64));
                }
                if !p.commune_name.trim().is_empty() {
                    desc.push(p.commune_name.trim().to_string());
                } else if !p.address.trim().is_empty() {
                    desc.push(p.address.trim().to_string());
                }
                props.push(PropertyRow {
                    account_id: a.id,
                    name: a.name.clone(),
                    description: desc.join(" · "),
                    usage: usage_label(p.usage).into(),
                    acquired_on: p.purchase_date,
                    purchase_price_cents: p.purchase_price_cents,
                    owners: owners_label.clone(),
                    value_cents: whole_gross,
                    value_date,
                    origin,
                    counted_cents: counted_gross,
                });
                gross += counted_gross;
                *by_cat.entry(color_of(cat)).or_default() += counted_gross;
                // The property's loans, at the same ownership share.
                let w = if s.full_value_cents != 0 {
                    s.weight
                } else {
                    s.weight.max(0.0)
                };
                for l in p.loans.iter().filter(|l| l.remaining_cents(today) > 0) {
                    let remaining = l.remaining_cents(today);
                    let insurance = match &l.insurance {
                        None => "non indiquée".to_string(),
                        Some(i) if i.borrowers.is_empty() => names
                            .get(&me)
                            .map(|n| format!("{n} 100 %"))
                            .unwrap_or_default(),
                        Some(i) => i
                            .borrowers
                            .iter()
                            .map(|b| {
                                let n = b
                                    .person_id
                                    .and_then(|p| names.get(&p).cloned())
                                    .unwrap_or_else(|| "co-emprunteur".into());
                                format!("{n} {} %", b.quota_pct.round() as i64)
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                    };
                    let nature = match l.kind {
                        LoanKind::Ptz => "Prêt à taux zéro",
                        LoanKind::Employer => "Prêt employeur",
                        LoanKind::InFine => "Crédit immobilier in fine",
                        _ => "Crédit immobilier",
                    };
                    debts.push(DebtRow {
                        label: if l.label.trim().is_empty() {
                            "Prêt".into()
                        } else {
                            l.label.trim().to_string()
                        },
                        nature: format!("{nature} · {}", a.name),
                        borrowed_cents: Some(l.amount_cents),
                        rate_pct: Some(l.rate_pct),
                        monthly_cents: Some(l.month_at(today).total_cents()).filter(|m| *m > 0),
                        start_date: Some(l.start_date),
                        end_date: Some(l.end_date()),
                        remaining_cents: remaining,
                        counted_cents: (remaining as f64 * w).round() as Cents,
                        insurance,
                    });
                }
                continue;
            }

            // Negative balance: a loan or an overdraft, on the liabilities side.
            if s.value_cents < 0 || (a.kind == AccountKind::Credit && s.full_value_cents < 0) {
                let credit_line = ind.debt.loans.iter().find(|l| l.account_id == a.id);
                debts.push(DebtRow {
                    label: a.name.clone(),
                    nature: if a.kind == AccountKind::Credit {
                        if a.institution.is_empty() {
                            "Crédit".into()
                        } else {
                            format!("Crédit · {}", a.institution)
                        }
                    } else {
                        format!("Solde débiteur · {}", kind_label(a.kind))
                    },
                    borrowed_cents: None,
                    rate_pct: None,
                    monthly_cents: credit_line.map(|l| l.monthly_cents).filter(|m| *m > 0),
                    start_date: meta.get(&a.id).and_then(|m| m.opened_on),
                    end_date: credit_line.and_then(|l| l.end_date),
                    remaining_cents: -s.full_value_cents,
                    counted_cents: -s.value_cents,
                    insurance: String::new(),
                });
                continue;
            }

            gross += s.value_cents;
            if origin.verified() {
                verified += s.value_cents;
            }
            *by_cat.entry(color_of(cat)).or_default() += s.value_cents;
            let idx = color_of(cat);
            let title = if cat == Category::RealEstate {
                "Pierre-papier (SCPI)".to_string()
            } else {
                category_label(cat).to_string()
            };
            let g = groups.entry(idx).or_insert_with(|| AssetGroup {
                title,
                color: idx,
                rows: vec![],
                total_cents: 0,
            });
            g.total_cents += s.value_cents;
            g.rows.push(AssetRow {
                account_id: a.id,
                name: a.name.clone(),
                institution: a.institution.clone(),
                kind: kind_label(a.kind).into(),
                owners: owners_label,
                opened_on: meta.get(&a.id).and_then(|m| m.opened_on),
                value_cents: s.full_value_cents,
                value_date,
                origin,
                counted_cents: s.value_cents,
                invested_cents: s.invested_cents,
                gain_cents: s.invested_cents.map(|i| s.full_value_cents - i),
            });

            if options.sections.positions && with_positions.contains(&a.id) {
                let v = self.positions_view(a.id, today)?;
                if !v.lines.is_empty() {
                    positions.push(PositionsBlock {
                        account: a.name.clone(),
                        lines: v
                            .lines
                            .iter()
                            .map(|l| PositionRow {
                                name: l.security.name.clone(),
                                isin: l.position.isin.clone(),
                                quantity: l.position.quantity,
                                price: l.price,
                                value_cents: l.value_cents,
                                weight: l.weight,
                            })
                            .collect(),
                        cash_cents: v.cash_cents,
                        total_cents: v.total_cents,
                    });
                }
            }
        }
        for g in groups.values_mut() {
            g.rows.sort_by_key(|r| std::cmp::Reverse(r.counted_cents));
        }
        props.sort_by_key(|p| std::cmp::Reverse(p.counted_cents));
        debts.sort_by_key(|d| std::cmp::Reverse(d.counted_cents));

        let assets_total: Cents = by_cat.values().sum();
        let by_category: Vec<Share> = CATEGORIES
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let v = *by_cat.get(&i)?;
                (v > 0).then(|| Share {
                    label: category_label(*c).into(),
                    color: i,
                    value_cents: v,
                    share: if assets_total > 0 {
                        v as f64 / assets_total as f64
                    } else {
                        0.0
                    },
                })
            })
            .collect();
        let by_person: Vec<Share> = if db.by_person.len() > 1 {
            db.by_person
                .iter()
                .enumerate()
                .map(|(i, p)| Share {
                    label: names.get(&p.key).cloned().unwrap_or_else(|| "?".into()),
                    color: i,
                    value_cents: p.value_cents,
                    share: p.share,
                })
                .collect()
        } else {
            vec![]
        };

        // History and 12-month change.
        let points: Vec<(NaiveDate, Cents)> =
            db.history.iter().map(|h| (h.date, h.total_cents)).collect();
        let history = monthly_history(&points, today);
        let change_12m_cents = today.checked_sub_months(Months::new(12)).and_then(|from| {
            let idx = points.partition_point(|p| p.0 <= from);
            (idx > 0).then(|| ind.wealth.net_cents - points[idx - 1].1)
        });

        // A property received is neither savings nor a market effect: told apart.
        let owned = self.owner_shares(scope)?;
        let received_12m_cents: f64 = today
            .checked_sub_months(Months::new(12))
            .map(|from| {
                self.list_properties().map(|l| {
                    l.iter()
                        .filter(|p| {
                            p.acquisition.is_free()
                                && p.purchase_date > from
                                && p.purchase_date <= today
                        })
                        .map(|p| {
                            (p.purchase_price_cents - p.loan_amount_cents()).max(0) as f64
                                * owned.get(&p.account_id).copied().unwrap_or(0.0)
                        })
                        .sum()
                })
            })
            .transpose()?
            .unwrap_or(0.0);

        // Scope and family.
        let selected = scope.resolve_persons(&persons);
        let household: Vec<&crate::people::Person> = persons
            .iter()
            .filter(|p| p.in_household && !p.archived && p.death_date.is_none())
            .collect();
        let who = if scope.persons.is_empty() {
            let couple: Vec<String> = household
                .iter()
                .filter(|p| matches!(p.relation, Relation::Me | Relation::Spouse))
                .map(|p| p.name.clone())
                .collect();
            if couple.len() > 1 {
                format!("Foyer de {}", join_names(&couple))
            } else {
                format!("Patrimoine de {}", join_names(&couple))
            }
        } else {
            let chosen: Vec<String> = persons
                .iter()
                .filter(|p| selected.contains(&p.id))
                .map(|p| p.name.clone())
                .collect();
            format!("Patrimoine de {}", join_names(&chosen))
        };
        let scope_label = if scope.categories.is_empty() {
            who
        } else {
            format!(
                "{who} · {}",
                scope
                    .categories
                    .iter()
                    .map(|c| category_label(*c))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };

        let dossier = self.dossier(today)?;
        let family = Family {
            members: household
                .iter()
                .map(|p| FamilyMember {
                    name: p.name.clone(),
                    relation: relation_label(p.relation).into(),
                    birth_date: p.birth_date,
                    age: p.age_at(today),
                })
                .collect(),
            union: dossier.couple.clone(),
            children: household
                .iter()
                .filter(|p| p.relation == Relation::Child)
                .count(),
        };

        // Income and expenses: the reference figures from the indicators.
        let sv = &ind.savings;
        let income = if sv.income_monthly_cents > 0 {
            sv.income_monthly_cents
        } else {
            ind.budget.income_monthly_cents
        };
        let notice = self.tax_notice()?;
        let budget = (income > 0
            || ind.expenses.monthly_cents > 0
            || ind.debt.monthly_payments_cents > 0
            || notice.is_some())
        .then(|| Budget {
            income_monthly_cents: income,
            contributions_monthly_cents: sv.contributions_monthly_cents,
            savings_base_cents: sv.income_monthly_cents + sv.contributions_monthly_cents,
            debt_income_monthly_cents: ind.debt.income_monthly_cents,
            declared_income_gap_cents: Some(ind.budget.income_monthly_cents)
                .filter(|d| *d > 0 && income > 0)
                .filter(|d| (d - income).abs() as f64 > INCOME_GAP * income as f64),
            exceptional_monthly_cents: sv.exceptional_monthly_cents,
            // Measured on the net worth, the savings hold it without showing it.
            loan_principal_monthly_cents: match sv.source {
                Source::Operations | Source::Budget => sv.loan_principal_cents,
                _ => 0,
            },
            expenses_monthly_cents: ind.expenses.monthly_cents,
            expenses_source: match ind.expenses.source {
                Source::Operations => "dépenses réelles, d'après les opérations".into(),
                Source::Budget => "budget déclaré".into(),
                other => source_label(other, sv.months),
            },
            loan_payments_monthly_cents: ind.debt.monthly_payments_cents,
            debt_ratio: ind.debt.ratio,
            debt_limit: ind.debt.limit,
            debt_income_basis: ind.debt.income_basis.clone(),
            debt_deferred: ind
                .debt
                .deferred
                .iter()
                .map(|d| {
                    format!(
                        "Prêt en différé « {} » : {} par mois de plus à partir du {}.",
                        d.name,
                        crate::finance::euros(d.monthly_cents),
                        d.from.format("%d/%m/%Y")
                    )
                })
                .chain(ind.debt.peak_ratio.map(|p| {
                    format!(
                        "Taux d'endettement une fois ces prêts remboursés chaque mois : {} %.",
                        format!("{:.1}", p * 100.0).replace('.', ",")
                    )
                }))
                .collect(),
            savings_monthly_cents: sv.monthly_cents,
            savings_rate: sv.rate,
            savings_source: source_label(sv.source, sv.months),
            tax: notice.filter(|n| !n.is_empty()).map(|n| TaxLine {
                year: n.year,
                rfr_cents: n.rfr_cents,
                taxable_cents: n.taxable_cents,
                parts: n.parts,
                withholding_rate: n.withholding_rate,
            }),
        });

        // Estate transfer: contracts in scope and donations over the last 15 years.
        let in_scope: std::collections::HashSet<i64> = db
            .accounts
            .iter()
            .filter(|s| s.weight > 0.0)
            .map(|s| s.account.id)
            .collect();
        let since = today
            .checked_sub_months(Months::new(15 * 12))
            .unwrap_or(today);
        let selected_names: Vec<&String> = selected.iter().filter_map(|id| names.get(id)).collect();
        let transmission = Transmission {
            contracts: dossier
                .contracts
                .iter()
                .filter(|c| in_scope.contains(&c.account_id))
                .map(|c| ContractRow {
                    account_id: c.account_id,
                    name: c.name.clone(),
                    insurer: c.insurer.clone(),
                    kind: c.kind.clone(),
                    insured: c.insured.clone(),
                    value_cents: c.value_cents,
                    beneficiaries: c.beneficiaries.clone(),
                    clause_text: c.clause_text.clone(),
                })
                .collect(),
            donations: dossier
                .donations
                .iter()
                .filter(|g| g.date >= since)
                .filter(|g| {
                    scope.persons.is_empty()
                        || selected_names.contains(&&g.donor)
                        || selected_names.contains(&&g.donee)
                })
                .map(|g| DonationRow {
                    date: g.date,
                    donor: g.donor.clone(),
                    donee: g.donee.clone(),
                    kind: g.kind.clone(),
                    value_cents: g.value_cents,
                })
                .collect(),
        };

        let w = &ind.wealth;
        Ok(Bilan {
            as_of: today,
            options,
            author: dossier.owner_name.clone(),
            scope_label,
            totals: Totals {
                gross_cents: w.gross_cents,
                debt_cents: w.debt_cents,
                net_cents: w.net_cents,
                liquid_cents: w.liquid_cents,
                real_estate_net_cents: w.real_estate_net_cents,
                financial_net_cents: w.financial_cents,
                change_12m_cents,
                received_12m_cents: received_12m_cents.round() as Cents,
            },
            by_category,
            by_person,
            family: Some(family),
            properties: props,
            groups: groups.into_values().collect(),
            positions,
            debts,
            budget,
            transmission: Some(transmission),
            history,
            verified_share: if gross > 0 {
                verified as f64 / gross as f64
            } else {
                0.0
            },
            has_dismemberment,
            has_estimated_property,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn history_is_sampled_at_month_ends() {
        let pts = vec![
            (d("2026-01-15"), 100),
            (d("2026-03-02"), 300),
            (d("2026-03-20"), 350),
        ];
        let h = monthly_history(&pts, d("2026-04-10"));
        assert_eq!(
            h,
            vec![
                (d("2026-01-31"), 100),
                (d("2026-02-28"), 100),
                (d("2026-03-31"), 350),
                (d("2026-04-10"), 350)
            ]
        );
        assert!(monthly_history(&[], d("2026-04-10")).is_empty());
    }

    #[test]
    fn joins_names_in_french() {
        assert_eq!(
            join_names(&["A".into(), "B".into(), "C".into()]),
            "A, B et C"
        );
        assert_eq!(join_names(&["A".into()]), "A");
    }
}
