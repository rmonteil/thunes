use super::*;
use crate::cash_flow::cash_flow_with;
use crate::earners::{self, How};
use crate::finance::categorize::spending_with;
use crate::ledger::{self, Filter, as_operation};
use crate::model::{AccountKind, NewAccount};
use crate::people::{NewPerson, Owner, Relation, Scope};
use crate::store::{BankOp, Store};

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

/// Robin and Léa, their accounts and a joint one.
struct Couple {
    s: Store,
    robin: i64,
    lea: i64,
    mine: i64,
    hers: i64,
    joint: i64,
}

/// `shared`: the two holders of the joint account were entered, half each
/// (otherwise it stays in Robin's name, like any new account).
fn couple(shared: bool) -> Couple {
    let s = Store::in_memory().unwrap();
    let robin = s.me().unwrap();
    let person = |name: &str, relation| NewPerson {
        name: name.into(),
        relation,
        birth_date: None,
        color: None,
        in_household: true,
        archived: false,
        death_date: None,
        parentage: Default::default(),
        disabled: false,
        sibling_exempt: false,
        family_side: None,
        parent_id: None,
    };
    s.update_person(robin, &person("Robin", Relation::Me))
        .unwrap();
    let lea = s
        .create_person(&person("Léa", Relation::Spouse))
        .unwrap()
        .id;
    let account = |name: &str| {
        s.create_account(&NewAccount {
            name: name.into(),
            institution: "Banque".into(),
            kind: AccountKind::CurrentAccount,
        })
        .unwrap()
        .id
    };
    let (mine, hers, joint) = (account("Robin"), account("Léa"), account("Joint"));
    s.set_account_owners(hers, &[Owner::full(lea, 10_000)])
        .unwrap();
    if shared {
        s.set_account_owners(joint, &[Owner::full(robin, 5_000), Owner::full(lea, 5_000)])
            .unwrap();
    }
    Couple {
        s,
        robin,
        lea,
        mine,
        hers,
        joint,
    }
}

impl Couple {
    fn add(&self, account: i64, ops: &[(&str, &str, Cents)]) {
        let ops: Vec<BankOp> = ops
            .iter()
            .map(|(date, label, amount)| BankOp {
                external_id: None,
                date: d(date),
                value_date: None,
                label: (*label).into(),
                counterparty: None,
                amount_cents: *amount,
            })
            .collect();
        self.s
            .save_bank_operations(account, &ops)
            .expect("operations saved");
    }

    fn scope(&self, persons: &[i64]) -> Scope {
        Scope {
            persons: persons.to_vec(),
            categories: vec![],
        }
    }

    fn view(&self, persons: &[i64], from: &str, to: &str) -> ledger::Overview {
        let (weights, at) = self.s.flows(&self.scope(persons)).unwrap();
        ledger::overview(
            &self.s.all_operation_rows().unwrap(),
            &[],
            &weights,
            &Filter {
                from: Some(d(from)),
                to: Some(d(to)),
                attribution: Some(at),
                ..Default::default()
            },
        )
    }

    fn split(&self, month: &str) -> MonthSplit {
        let at = self.s.attribution(&self.scope(&[self.robin])).unwrap();
        at.joint[&self.joint].split(month).unwrap().clone()
    }

    /// A month where both salaries land on personal accounts and each person
    /// transfers to the joint one: Robin 1,200 €, Léa 800 €.
    fn usual_month(&self, m: &str) {
        let day = |n: u32| format!("{m}-{n:02}");
        self.add(
            self.mine,
            &[
                (&day(1), "VIR SEPA ACME SALAIRE", 3_000_00),
                (&day(3), "VIR VERS COMPTE JOINT", -1_200_00),
                (&day(12), "CB CARREFOUR", -100_00),
            ],
        );
        self.add(
            self.hers,
            &[
                (&day(1), "VIR SEPA GLOBEX SALAIRE", 2_000_00),
                (&day(4), "VIR VERS COMPTE JOINT", -800_00),
            ],
        );
        self.add(
            self.joint,
            &[
                (&day(3), "VIREMENT RECU", 1_200_00),
                (&day(4), "VIREMENT RECU", 800_00),
                (&day(10), "CB AUCHAN", -1_500_00),
            ],
        );
    }
}

fn shares(s: &MonthSplit) -> Vec<f64> {
    s.shares.iter().map(|x| x.share).collect()
}

#[test]
fn joint_expenses_follow_what_each_person_puts_in() {
    let c = couple(true);
    c.usual_month("2026-10");
    let split = c.split("2026-10");
    assert_eq!(split.basis, Basis::Observed);
    assert_eq!(shares(&split), vec![0.6, 0.4]);
    assert_eq!(split.shares[0].paid_cents, 1_200_00);

    let me = c.view(&[c.robin], "2026-10-01", "2026-10-31");
    assert_eq!(me.income_cents, 3_000_00);
    // 100 € alone + 60 % of 1,500 € (not half).
    assert_eq!(me.expense_cents, 1_000_00);
    // The transfer to the joint account is not counted on top.
    assert_eq!(me.co_holders_cents, 0);
    assert_eq!(me.joint_splits.len(), 1);
    assert_eq!(me.joint_splits[0].weight, 0.6);

    let her = c.view(&[c.lea], "2026-10-01", "2026-10-31");
    assert_eq!(her.income_cents, 2_000_00);
    assert_eq!(her.expense_cents, 600_00);
    assert_eq!(her.co_holders_cents, 0);

    // The two views add up to the household.
    let both = c.view(&[], "2026-10-01", "2026-10-31");
    assert_eq!(both.income_cents, me.income_cents + her.income_cents);
    assert_eq!(both.expense_cents, me.expense_cents + her.expense_cents);
    assert!(both.joint_splits.is_empty());
    let chosen = c.view(&[c.robin, c.lea], "2026-10-01", "2026-10-31");
    assert_eq!(chosen.expense_cents, both.expense_cents);
    assert_eq!(chosen.income_cents, both.income_cents);
    // The net worth keeps the ownership.
    let owned = c.s.owner_shares(&c.scope(&[c.robin])).unwrap();
    assert_eq!(owned[&c.joint], 0.5);
}

#[test]
fn every_screen_gives_the_same_figures() {
    let c = couple(true);
    c.usual_month("2026-10");
    let scope = c.scope(&[c.robin]);
    let (weights, at) = c.s.flows(&scope).unwrap();
    let rows = c.s.all_operation_rows().unwrap();
    let ops: Vec<_> = rows.iter().map(as_operation).collect();
    let me = c.view(&[c.robin], "2026-10-01", "2026-10-31");

    let sp = spending_with(&ops, &weights, &[], d("2026-11-15"), 1, Some(&at));
    assert_eq!(sp.avg_income_cents, me.income_cents);
    assert_eq!(sp.avg_expense_cents, me.expense_cents);
    assert_eq!(sp.avg_co_holders_cents, 0);

    let (from, to) = (d("2026-10-01"), d("2026-10-31"));
    let cf = cash_flow_with(&rows, &[], &weights, from, to, 0, Some(&at));
    assert_eq!(cf.income_cents, me.income_cents);
    assert_eq!(cf.expense_cents, me.expense_cents);
    let side = |s| -> Cents {
        cf.nodes
            .iter()
            .filter(|n| n.side == s)
            .map(|n| n.amount_cents)
            .sum()
    };
    assert_eq!(
        side(crate::cash_flow::Side::In),
        side(crate::cash_flow::Side::Out)
    );

    let daily = ledger::daily_expenses(&rows, &[], &weights, Some(&at), from, to);
    assert_eq!(daily.values().sum::<Cents>(), me.expense_cents);
}

#[test]
fn salaries_paid_into_the_joint_account() {
    // The joint account was left in Robin's name: before, both salaries were his.
    let c = couple(false);
    c.add(
        c.joint,
        &[
            ("2026-10-01", "VIR SEPA ACME SALAIRE ROBIN", 3_000_00),
            ("2026-10-01", "VIR SEPA GLOBEX SALAIRE LEA", 1_000_00),
            ("2026-10-10", "CB AUCHAN", -2_000_00),
        ],
    );
    let me = c.view(&[c.robin], "2026-10-01", "2026-10-31");
    assert_eq!(me.income_cents, 3_000_00);
    let rows = c.s.all_operation_rows().unwrap();
    let pieces = ledger::categorize_pieces(&rows, &[]);
    let at = c.s.attribution(&c.scope(&[c.robin])).unwrap();
    let (from, to) = (d("2026-10-01"), d("2026-10-31"));
    let odd = earners::maybe_joint(&rows, &pieces, &at, from, to);
    assert_eq!(odd.len(), 1);
    assert_eq!(
        (odd[0].holder_id, odd[0].others.clone()),
        (c.robin, vec![c.lea])
    );
    // Léa sees her salary even though the account is not in her name.
    let her = c.view(&[c.lea], "2026-10-01", "2026-10-31");
    assert_eq!((her.income_cents, her.expense_cents), (1_000_00, 0));

    // Holders entered: the salaries are what each one puts in, 75 / 25.
    c.s.set_account_owners(
        c.joint,
        &[Owner::full(c.robin, 5_000), Owner::full(c.lea, 5_000)],
    )
    .unwrap();
    let me = c.view(&[c.robin], "2026-10-01", "2026-10-31");
    assert_eq!(me.income_cents, 3_000_00);
    assert_eq!(me.expense_cents, 1_500_00);
    assert_eq!(me.co_holders_cents, 0);
    let her = c.view(&[c.lea], "2026-10-01", "2026-10-31");
    assert_eq!((her.income_cents, her.expense_cents), (1_000_00, 500_00));
    let at = c.s.attribution(&c.scope(&[c.robin])).unwrap();
    assert!(earners::maybe_joint(&rows, &pieces, &at, from, to).is_empty());
}

#[test]
fn a_salary_that_names_nobody_can_be_given_to_its_earner() {
    let c = couple(true);
    c.add(
        c.joint,
        &[
            ("2026-10-28", "VIR SALAIRE ACME OCTOBRE 2026", 3_000_00),
            ("2026-10-28", "VIR SALAIRE GLOBEX OCTOBRE 2026", 1_000_00),
            ("2026-11-28", "VIR SALAIRE GLOBEX NOVEMBRE 2026", 1_000_00),
        ],
    );
    // Nobody named: half of everything, and the screen says it is unknown.
    let me = c.view(&[c.robin], "2026-10-01", "2026-10-31");
    assert_eq!(me.income_cents, 2_000_00);
    let list = || {
        let rows = c.s.all_operation_rows().unwrap();
        let pieces = ledger::categorize_pieces(&rows, &[]);
        let at = c.s.attribution(&Scope::default()).unwrap();
        earners::sources(&rows, &pieces, &at, d("2026-10-01"), d("2026-10-31"))
    };
    let found = list();
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|x| x.how == How::Unknown));
    // Chosen once, for every month.
    c.s.set_income_earner(c.joint, &found[0].label, Some(c.robin))
        .unwrap();
    c.s.set_income_earner(c.joint, &found[1].label, Some(c.lea))
        .unwrap();
    assert!(list().iter().all(|x| x.how == How::Chosen));
    let me = c.view(&[c.robin], "2026-10-01", "2026-11-30");
    assert_eq!(me.income_cents, 3_000_00);
    let her = c.view(&[c.lea], "2026-10-01", "2026-11-30");
    assert_eq!(her.income_cents, 2_000_00);
    // And back to automatic.
    c.s.set_income_earner(c.joint, &found[0].label, None)
        .unwrap();
    assert_eq!(c.s.income_earners().unwrap().len(), 1);
}

#[test]
fn incomplete_months_use_the_usual_split_or_the_plan() {
    let c = couple(true);
    c.usual_month("2026-09");
    c.usual_month("2026-10");
    // November: Léa's transfer is missing.
    c.add(
        c.mine,
        &[("2026-11-03", "VIR VERS COMPTE JOINT", -1_500_00)],
    );
    c.add(
        c.joint,
        &[
            ("2026-11-03", "VIREMENT RECU", 1_500_00),
            ("2026-11-10", "CB AUCHAN", -1_000_00),
        ],
    );
    let split = c.split("2026-11");
    assert_eq!(split.basis, Basis::Usual);
    assert_eq!(shares(&split), vec![0.6, 0.4]);
    let me = c.view(&[c.robin], "2026-11-01", "2026-11-30");
    assert_eq!(me.expense_cents, 600_00);
    // His own transfer still cancels out: no money comes from nowhere.
    assert_eq!(me.co_holders_cents, 0);
    // A plan for that very month is more precise than the habit.
    let plan = crate::joint::compute(
        &crate::joint::PlanInput {
            month: "2026-11".into(),
            budget_cents: 2_000_00,
            mode: crate::joint::SplitMode::Prorata,
            deduct_balance: false,
            cushion_cents: 0,
            rounding_cents: 100,
            participants: [(c.robin, 3_000_00), (c.lea, 1_000_00)]
                .map(|(person_id, income_cents)| crate::joint::Participant {
                    person_id,
                    income_cents,
                    share_bp: None,
                    paid: false,
                })
                .to_vec(),
            note: String::new(),
        },
        None,
    )
    .unwrap();
    c.s.save_joint_plan(&plan, Some(c.joint)).unwrap();
    let split = c.split("2026-11");
    assert_eq!(split.basis, Basis::Planned);
    assert_eq!(shares(&split), vec![0.75, 0.25]);
}

#[test]
fn nothing_known_falls_back_on_the_ownership() {
    let c = couple(true);
    c.add(c.joint, &[("2026-10-10", "CB AUCHAN", -1_000_00)]);
    assert_eq!(c.split("2026-10").basis, Basis::Ownership);
    let me = c.view(&[c.robin], "2026-10-01", "2026-10-31");
    assert_eq!(me.expense_cents, 500_00);
}

#[test]
fn transfers_named_or_sent_early_count_for_the_right_month() {
    let c = couple(true);
    // Neither personal account is tracked. Sent on the 28th for October, and
    // Robin takes 200 € back.
    c.add(
        c.joint,
        &[
            ("2026-09-28", "VIREMENT DE ROBIN", 1_100_00),
            ("2026-09-28", "VIREMENT DE LEA", 300_00),
            ("2026-10-05", "VIR INTERNE VERS ROBIN", -200_00),
            ("2026-10-10", "CB AUCHAN", -1_000_00),
        ],
    );
    let split = c.split("2026-10");
    assert_eq!(split.basis, Basis::Observed);
    assert_eq!(shares(&split), vec![0.75, 0.25]);
    let me = c.view(&[c.robin], "2026-09-01", "2026-09-30");
    // His whole transfer, from an account Thunes does not follow; not Léa's.
    assert_eq!(me.contributions_cents, 1_100_00);
    assert_eq!(me.from_untracked_cents, 1_100_00);
    assert_eq!(me.income_cents, 0);
}
