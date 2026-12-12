//! Self-employment income commands: activities, issued invoices (entered
//! or read from a PDF, checked before saving), payments found
//! in the transactions, URSSAF contributions, thresholds and net income.

use chrono::{Local, NaiveDate};
use serde::Serialize;
use tauri::State;
use thunes_core::freelance::pdf::{self, InvoiceDraft};
use thunes_core::freelance::{self, Activity, Credit, FreelanceReport, Invoice, PaymentMatch};
use thunes_core::model::Cents;
use thunes_core::people::Scope;
use thunes_core::store::{InvoiceQueueAdd, QueuedInvoice};
use thunes_core::{Error, Result, Store};

use crate::AppState;

/// The budget's « Revenu d'indépendant » (self-employment income) line and its link to the invoices.
#[derive(Serialize)]
pub struct FreelanceBudgetLink {
    pub person_id: i64,
    pub linked: bool,
    /// Amount entered by hand (unlinked lines).
    pub manual_monthly_cents: Cents,
}

#[derive(Serialize)]
pub struct FreelanceOverview {
    pub report: FreelanceReport,
    pub activities: Vec<Activity>,
    /// Invoices in the scope, most recent first.
    pub invoices: Vec<Invoice>,
    /// Clients already invoiced (autocompletion).
    pub clients: Vec<String>,
    /// Received transfers that probably pay a pending invoice.
    pub matches: Vec<PaymentMatch>,
    pub links: Vec<FreelanceBudgetLink>,
    pub persons: Vec<i64>,
}

fn overview(s: &Store, scope: &Scope, today: NaiveDate) -> Result<FreelanceOverview> {
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let all_acts = s.list_activities()?;
    let all_invoices = s.list_invoices()?;
    let report = freelance::report(&all_acts, &all_invoices, &persons, today);
    let activities: Vec<Activity> = all_acts
        .into_iter()
        .filter(|a| persons.contains(&a.person_id))
        .collect();
    let ids: Vec<i64> = activities.iter().map(|a| a.id).collect();
    let mut invoices: Vec<Invoice> = all_invoices
        .into_iter()
        .filter(|i| ids.contains(&i.activity_id))
        .collect();
    let mut clients: Vec<String> = invoices
        .iter()
        .map(|i| i.client.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    clients.sort();
    clients.dedup();

    // Received transfers: only those that aren't already an invoice's payment.
    let ops = if invoices.iter().any(|i| i.paid_on.is_none()) {
        s.all_operation_rows()?
    } else {
        vec![]
    };
    let credits: Vec<Credit<'_>> = ops
        .iter()
        .filter(|o| o.amount_cents > 0)
        .map(|o| Credit {
            id: o.id,
            account_id: o.account_id,
            date: o.date,
            label: o
                .counterparty
                .as_deref()
                .filter(|c| !c.is_empty())
                .unwrap_or(&o.label),
            amount_cents: o.amount_cents,
        })
        .collect();
    let taken: Vec<(NaiveDate, Cents)> = invoices
        .iter()
        .filter_map(|i| i.paid_on.map(|p| (p, i.ttc_cents())))
        .collect();
    let credits: Vec<Credit<'_>> = credits
        .into_iter()
        .filter(|c| !taken.contains(&(c.date, c.amount_cents)))
        .collect();
    let matches = freelance::match_payments(&invoices, &credits);

    let profile = s.finance_profile()?;
    let with_acts: Vec<i64> = {
        let mut v: Vec<i64> = activities.iter().map(|a| a.person_id).collect();
        v.sort();
        v.dedup();
        v
    };
    let links = with_acts
        .iter()
        .map(|pid| {
            let lines: Vec<_> = profile
                .incomes
                .iter()
                .filter(|l| {
                    l.person_id == Some(*pid)
                        && l.kind == thunes_core::finance::profile::IncomeKind::SelfEmployed
                })
                .collect();
            FreelanceBudgetLink {
                person_id: *pid,
                linked: lines.iter().any(|l| l.from_invoices),
                manual_monthly_cents: lines
                    .iter()
                    .filter(|l| !l.from_invoices)
                    .map(|l| l.frequency.monthly(l.amount_cents).round() as Cents)
                    .sum(),
            }
        })
        .collect();
    invoices.reverse();
    Ok(FreelanceOverview {
        report,
        activities,
        invoices,
        clients,
        matches,
        links,
        persons,
    })
}

#[tauri::command(async)]
pub fn freelance_overview(
    state: State<'_, AppState>,
    scope: Option<Scope>,
) -> Result<FreelanceOverview> {
    let today = Local::now().date_naive();
    state.with_reader(|s| overview(s, &scope.unwrap_or_default(), today))
}

#[tauri::command(async)]
pub fn save_activity(state: State<'_, AppState>, activity: Activity) -> Result<i64> {
    state.with_store(|s| s.save_activity(&activity, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_activity(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_activity(id, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn save_invoice(state: State<'_, AppState>, invoice: Invoice) -> Result<i64> {
    state.with_store(|s| s.save_invoice(&invoice, Local::now().date_naive()))
}

#[tauri::command(async)]
pub fn delete_invoice(state: State<'_, AppState>, id: i64) -> Result<()> {
    state.with_store(|s| s.delete_invoice(id, Local::now().date_naive()))
}

/// Marks an invoice as paid on a date (or unpaid).
#[tauri::command(async)]
pub fn set_invoice_paid(
    state: State<'_, AppState>,
    id: i64,
    paid_on: Option<NaiveDate>,
) -> Result<()> {
    state.with_store(|s| s.set_invoice_paid(id, paid_on, Local::now().date_naive()))
}

/// Consistency checks on an invoice being entered (never blocking).
#[tauri::command(async)]
pub fn invoice_checks(state: State<'_, AppState>, invoice: Invoice) -> Result<Vec<String>> {
    let today = Local::now().date_naive();
    state.with_store(|s| {
        let activity = s.get_activity(invoice.activity_id).ok();
        let mut out = invoice.checks(activity.as_ref(), today);
        if let Some(e) = s.find_invoice(invoice.activity_id, &invoice.number)?
            && e.id != invoice.id
        {
            out.insert(
                0,
                format!(
                    "La facture n° {} est déjà enregistrée ({} HT) : choisis un autre numéro.",
                    e.number,
                    thunes_core::salary::euros(e.amount_ht_cents)
                ),
            );
        }
        Ok(out)
    })
}

#[tauri::command(async)]
pub fn next_invoice_number(state: State<'_, AppState>, activity_id: i64) -> Result<String> {
    state.with_store(|s| s.next_invoice_number(activity_id, Local::now().date_naive()))
}

/// Reads an invoice (PDF, scan or photo), without saving anything: the user checks first.
#[tauri::command]
pub async fn invoice_read(
    state: State<'_, AppState>,
    bytes: Vec<u8>,
    activity_id: i64,
) -> Result<InvoiceDraft> {
    let mut d = tauri::async_runtime::spawn_blocking(move || pdf::parse(&bytes))
        .await
        .map_err(|e| Error::Invalid(e.to_string()))??;
    let activities = state.with_store(|s| s.list_activities())?;
    d.invoice.activity_id =
        freelance::best_activity(&activities, activity_id, &d.sirets, d.invoice.issued_on);
    // Misread client: we take the name of an already-invoiced client.
    let known: Vec<String> = state.with_store(|s| {
        Ok(s.list_invoices()?
            .into_iter()
            .map(|i| i.client)
            .filter(|c| !c.is_empty())
            .collect())
    })?;
    if let Some(name) = thunes_core::salary::pdf::closest_employer(&d.invoice.client, &known) {
        d.invoice.client = name;
    }
    Ok(d)
}

#[tauri::command(async)]
pub fn invoice_queue(state: State<'_, AppState>) -> Result<Vec<QueuedInvoice>> {
    state.with_store(|s| s.invoice_queue())
}

#[tauri::command(async)]
pub fn enqueue_invoices(
    state: State<'_, AppState>,
    items: Vec<QueuedInvoice>,
    include_saved: bool,
    save_complete: Option<bool>,
) -> Result<InvoiceQueueAdd> {
    let today = save_complete
        .unwrap_or(false)
        .then(|| Local::now().date_naive());
    state.with_store(|s| s.import_invoices(items, include_saved, today))
}

#[tauri::command(async)]
pub fn set_invoice_queue(state: State<'_, AppState>, queue: Vec<QueuedInvoice>) -> Result<()> {
    state.with_store(|s| s.set_invoice_queue(&queue))
}

#[tauri::command(async)]
pub fn link_freelance_budget(
    state: State<'_, AppState>,
    person_id: i64,
    linked: bool,
) -> Result<()> {
    state.with_store(|s| s.link_freelance_budget(person_id, linked, Local::now().date_naive()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunes_core::freelance::Regime;

    #[test]
    fn overview_with_matched_payment() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let today = Local::now().date_naive();
        let o = overview(&s, &Scope::default(), today).unwrap();
        assert!(o.activities.is_empty() && o.report.invoices == 0);
        let a = Activity {
            id: 0,
            person_id: me,
            name: "Conseil".into(),
            regime: Regime::MicroBnc,
            artisan: false,
            liberatoire: false,
            vat_liable: false,
            quarterly: false,
            ..Default::default()
        };
        let id = s.save_activity(&a, today).unwrap();
        let issued = today - chrono::Days::new(20);
        s.save_invoice(
            &Invoice {
                activity_id: id,
                number: "1".into(),
                client: "ACME".into(),
                issued_on: Some(issued),
                amount_ht_cents: 1_000_00,
                ..Default::default()
            },
            today,
        )
        .unwrap();
        let o = overview(&s, &Scope::default(), today).unwrap();
        assert_eq!(o.invoices.len(), 1);
        assert_eq!(o.clients, ["ACME"]);
        assert!(o.links[0].linked);
        assert!(o.matches.is_empty());
    }
}
