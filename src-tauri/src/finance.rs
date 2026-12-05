//! Commandes des indicateurs financiers : profil (revenus, dépenses, réglages)
//! et calcul des indicateurs pour un périmètre de personnes et de patrimoine.

use std::collections::{BTreeMap, HashMap};

use chrono::{Local, Months, NaiveDate};
use tauri::State;
use thunes_core::{Result, Store};
use thunes_core::finance::{self, Indicators, Inputs, Insight, InsightAction, Level};
use thunes_core::finance::profile::{AccountMeta, FinanceProfile};
use thunes_core::model::Cents;
use thunes_core::people::Scope;

use crate::AppState;

#[tauri::command]
pub fn finance_profile(state: State<'_, AppState>) -> Result<FinanceProfile> {
    state.with_store(|s| s.finance_profile())
}

/// Enregistre le budget et les hypothèses. Les règles de catégorisation et les
/// infos des comptes ont leurs propres commandes : on garde celles du coffre,
/// pour qu'un écran resté ouvert n'écrase pas une règle créée ailleurs.
#[tauri::command]
pub fn save_finance_profile(state: State<'_, AppState>, profile: FinanceProfile) -> Result<()> {
    state.with_store(|s| {
        let stored = s.finance_profile()?;
        let profile = FinanceProfile { category_rules: stored.category_rules, accounts: stored.accounts, ..profile };
        s.save_finance_profile(&profile)?;
        // Un écran resté ouvert ne doit pas écraser le salaire tenu par les bulletins.
        s.sync_salary_budget(Local::now().date_naive())
    })
}

/// Frais annuels et date d'ouverture d'un compte (fiche du compte).
#[tauri::command]
pub fn account_meta(state: State<'_, AppState>, id: i64) -> Result<AccountMeta> {
    state.with_store(|s| Ok(s.finance_profile()?.accounts.get(&id).cloned().unwrap_or_default()))
}

/// Frais annuels retenus pour un compte : l'estimation unique (`finance::fee`),
/// la même que Mes comptes, « Ce qu'il manque » et les projections.
#[tauri::command]
pub fn fee_estimate(state: State<'_, AppState>, id: i64) -> Result<thunes_core::finance::fee::FeeEstimate> {
    state.with_store(|s| {
        let account = s.get_account(id)?;
        let profile = s.finance_profile()?;
        let lines = s.line_fees(Local::now().date_naive())?;
        Ok(thunes_core::finance::fee::for_account(&account, &profile, &lines))
    })
}

/// Frais estimés d'un compte en cours de création (pas encore de lignes ni de saisie).
#[tauri::command]
pub fn typical_fee(institution: String, kind: thunes_core::model::AccountKind) -> thunes_core::finance::fee::FeeEstimate {
    thunes_core::finance::fee::estimate(kind, &institution, None, None)
}

#[tauri::command]
pub fn set_account_meta(state: State<'_, AppState>, id: i64, meta: AccountMeta) -> Result<()> {
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        if meta == AccountMeta::default() {
            profile.accounts.remove(&id);
        } else {
            profile.accounts.insert(id, meta);
        }
        s.save_finance_profile(&profile)
    })
}

/// Supprime la règle de catégorisation n° `index` (Réglages › Règles de classement).
/// `pattern` vérifie qu'il s'agit bien de la règle affichée.
#[tauri::command]
pub fn delete_category_rule(state: State<'_, AppState>, index: usize, pattern: String) -> Result<()> {
    state.with_store(|s| {
        let mut profile = s.finance_profile()?;
        match profile.category_rules.get(index) {
            Some(r) if r.pattern == pattern => {
                profile.category_rules.remove(index);
            }
            _ => return Err(thunes_core::Error::Invalid("cette règle a déjà changé : rouvre la liste des règles".into())),
        }
        s.save_finance_profile(&profile)
    })
}

#[tauri::command]
pub fn finance_indicators(state: State<'_, AppState>, scope: Option<Scope>) -> Result<Indicators> {
    let scope = scope.unwrap_or_default();
    let today = Local::now().date_naive();
    state.with_store(|s| {
        let mut ind = indicators_for(s, &scope, today)?;
        per_year_end(s, &scope, today, &mut ind)?;
        late_projects(s, &scope, today, &mut ind)?;
        Ok(ind)
    })
}

/// Projets d'épargne en retard sur leur date : une alerte qui mène au plan.
fn late_projects(s: &thunes_core::Store, scope: &Scope, today: NaiveDate, ind: &mut Indicators) -> Result<()> {
    use thunes_core::projects::State as P;
    let sum = crate::projects::summary_for(s, scope, today)?;
    for st in sum.projects.iter().filter(|x| matches!(x.state, P::EnRetard | P::Depasse)) {
        let detail = match (st.state, st.needed_monthly_cents) {
            (P::Depasse, _) => format!("La date est passée et il manque {}.", finance::euros(st.remaining_cents)),
            (_, Some(n)) => format!("Il manque {} : il faudrait {} par mois pour tenir la date.", finance::euros(st.remaining_cents), finance::euros(n)),
            _ => String::new(),
        };
        ind.insights.push(Insight {
            level: Level::Warning,
            title: format!("Projet « {} » en retard", st.project.name),
            detail,
            action: Some(InsightAction { label: "Voir mes projets".into(), view: Some("objectifs".into()), tab: Some("plan".into()), ..Default::default() }),
        });
    }
    Ok(())
}

/// Du 15 novembre au 31 décembre : rappel de verser sur le PER avant la fin de
/// l'année si la tranche le justifie (gain calculé tranche par tranche).
fn per_year_end(s: &thunes_core::Store, scope: &Scope, today: NaiveDate, ind: &mut Indicators) -> Result<()> {
    use chrono::Datelike;
    if !(today.month() == 12 || (today.month() == 11 && today.day() >= 15)) {
        return Ok(());
    }
    let ht = crate::salary::household_tax(s, scope, today)?;
    let Some(tax) = ht.estimate.clone() else { return Ok(()) };
    if ht.all_too_old() || tax.marginal_rate < 0.30 {
        return Ok(());
    }
    // Reste déductible : plafond (avis, ou estimé sans les plus de 70 ans) moins
    // les versements déjà faits cette année sur les PER du foyer.
    let young = |p: &finance::PerCeiling| p.person_id.is_none_or(|id| !ht.per_too_old.contains(&id));
    let paid: Cents = ind.ceilings.per.iter().filter(|p| young(p)).map(|p| p.paid_this_year_cents).sum();
    let ceiling = tax.per_room_cents.unwrap_or_else(|| ind.ceilings.per.iter().filter(|p| young(p)).map(|p| p.ceiling_cents).sum());
    let room = (ceiling - paid).max(0);
    if room <= 0 {
        return Ok(());
    }
    let gain = tax.saving(room);
    ind.insights.insert(
        0,
        Insight {
            level: Level::Info,
            title: if paid > 0 {
                format!("Avant le 31 décembre : encore {} à verser sur un PER ({} déjà versés)", finance::euros(room), finance::euros(paid))
            } else {
                format!("Avant le 31 décembre : jusqu'à {} à verser sur un PER", finance::euros(room))
            },
            detail: format!(
                "Ta tranche est à {} % : un versement encaissé avant le 31 décembre réduit ton impôt {} d'environ {} au plafond{}. Compte 3 à 5 jours ouvrés pour que le versement arrive. L'argent reste bloqué jusqu'à la retraite (sauf achat de la résidence principale).",
                (tax.marginal_rate * 100.0).round(),
                today.year() + 1,
                finance::euros(gain),
                if tax.per_room_cents.is_some() { " (plafond de ton avis d'impôt)" } else { " (plafond estimé : le montant exact est sur ton avis d'impôt)" }
            ),
            action: Some(InsightAction { label: "Voir mon plan d'épargne".into(), view: Some("objectifs".into()), tab: Some("plan".into()), ..Default::default() }),
        },
    );
    Ok(())
}

/// Indicateurs d'un périmètre : partagé avec l'écran Salaire, pour des chiffres identiques.
pub(crate) fn indicators_for(s: &Store, scope: &Scope, today: NaiveDate) -> Result<Indicators> {
    let accounts = s.list_accounts()?;
    let valuations = s.all_valuations()?;
    let properties = s.list_properties()?;
    let since = today.checked_sub_months(Months::new(14)).unwrap_or(today);
    let operations = s.operations_since(since)?;
    let profile = s.finance_profile()?;
    let weights = s.owner_shares(scope)?;
    let people = s.list_persons()?;
    let persons = scope.resolve_persons(&people);
    let household: Vec<i64> = people.iter().filter(|p| p.in_household && !p.archived).map(|p| p.id).collect();
    // Âge de référence : la personne choisie si une seule, sinon « Moi ».
    let me = s.me()?;
    let reference = if persons.len() == 1 { persons[0] } else { me };
    let age = people.iter().find(|p| p.id == reference).and_then(|p| p.age_at(today));
    let salary_taxable = thunes_core::salary::taxable_by_person(&s.list_payslips()?, today);
    let freelance_pro: BTreeMap<i64, Cents> = thunes_core::freelance::income_by_person(&s.list_activities()?, &s.list_invoices()?, today)
        .into_iter()
        .map(|(p, st)| (p, st.professional_cents))
        .collect();
    let msci = s.security_prices()?.series(thunes_core::securities::MSCI_WORLD);
    let reserved = crate::projects::reserved_all(s, today)?;
    let pensions = s.pension_plans(&persons, today)?;
    let holders = holders(s, &accounts)?;
    let withholding = withholding_monthly(s, &profile, &persons, today)?;
    let line_fees = s.line_fees(today)?;
    Ok(finance::indicators(&Inputs {
        accounts: &accounts,
        valuations: &valuations,
        properties: &properties,
        operations: &operations,
        profile: &profile,
        weights: &weights,
        persons: &persons,
        household: &household,
        age,
        today,
        salary_taxable: &salary_taxable,
        freelance_pro: &freelance_pro,
        msci_world: (!msci.is_empty()).then_some(&msci),
        reserved: &reserved,
        pensions: &pensions,
        holders: &holders,
        withholding_monthly_cents: withholding,
        line_fees: &line_fees,
    }))
}

/// Titulaire principal de chaque compte (le premier propriétaire).
pub(crate) fn holders(s: &Store, accounts: &[thunes_core::model::Account]) -> Result<HashMap<i64, i64>> {
    let ownership = s.ownership()?;
    Ok(accounts.iter().filter_map(|a| ownership.owners_of(a.id).first().map(|o| (a.id, o.person_id))).collect())
}

/// Impôt prélevé à la source chaque mois sur les revenus des personnes retenues :
/// moyenne des 12 derniers mois de bulletins, sinon taux de l'avis appliqué aux
/// salaires, pensions et revenus d'indépendant du budget.
fn withholding_monthly(s: &Store, profile: &FinanceProfile, persons: &[i64], today: NaiveDate) -> Result<Cents> {
    let since = today.checked_sub_months(Months::new(12)).unwrap_or(today);
    let slips = s.list_payslips()?;
    let mut total = 0.0;
    let mut with_slips = vec![];
    for p in persons {
        let recent: Vec<_> = slips.iter().filter(|x| x.person_id == *p && x.date().is_some_and(|d| d > since && d <= today)).collect();
        if recent.is_empty() {
            continue;
        }
        with_slips.push(*p);
        let months: std::collections::BTreeSet<&str> = recent.iter().map(|x| x.month.as_str()).collect();
        total += recent.iter().map(|x| x.tax_cents.unwrap_or(0)).sum::<Cents>() as f64 / months.len().max(1) as f64;
    }
    if let Some(rate) = s.tax_notice()?.and_then(|n| n.withholding_rate).filter(|r| *r > 0.0 && *r < 1.0) {
        use thunes_core::finance::profile::IncomeKind;
        let base: f64 = profile
            .incomes
            .iter()
            .filter(|l| matches!(l.kind, IncomeKind::Salaire | IncomeKind::Prime | IncomeKind::TreiziemeMois | IncomeKind::Pension | IncomeKind::Independant))
            .filter(|l| match l.person_id {
                Some(p) => persons.contains(&p) && !with_slips.contains(&p),
                // Ligne du foyer : déjà couverte par les bulletins, sauf une pension.
                None => with_slips.is_empty() || l.kind == IncomeKind::Pension,
            })
            .map(|l| l.frequency.monthly(l.amount_cents))
            .sum();
        // Le net versé est après impôt : net avant impôt = net versé / (1 − taux).
        total += base * rate / (1.0 - rate);
    }
    Ok(total.round() as Cents)
}

/// « Ce qui te concerne » (premier lancement, Préférences) : ce que la personne
/// possède ou fait. Le menu et les écrans masquent le reste. `None` : jamais demandé.
const USAGES_KEY: &str = "usages";
const USAGES: [&str; 9] = ["placements", "immobilier", "location", "crypto", "salarie", "independant", "retraite", "couple", "enfants"];

#[tauri::command]
pub fn usages(state: State<'_, AppState>) -> Result<Option<Vec<String>>> {
    state.with_store(|s| Ok(s.get_setting(USAGES_KEY)?.and_then(|v| serde_json::from_str(&v).ok())))
}

#[tauri::command]
pub fn set_usages(state: State<'_, AppState>, usages: Vec<String>) -> Result<()> {
    let mut list: Vec<String> = usages.into_iter().filter(|u| USAGES.contains(&u.as_str())).collect();
    list.sort();
    list.dedup();
    state.with_store(|s| s.set_setting(USAGES_KEY, &serde_json::to_string(&list).expect("JSON")))
}
