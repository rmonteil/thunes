//! Aperçu d'un import : doublons, soldes reconstitués, contrôles de cohérence
//! et comparaison avec ce qui est déjà dans Thunes. Fonction pure, sans base.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};

use super::{BalanceKind, Parsed, ParsedOp, StatedBalance};
use crate::model::Cents;

/// Valorisation déjà enregistrée pour le compte visé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExistingValuation {
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
    pub source: String,
}

/// Opération déjà enregistrée pour le compte visé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExistingOp {
    pub date: NaiveDate,
    pub amount_cents: Cents,
    pub fingerprint: String,
    /// Reçue de la banque (synchro) : sa date peut différer de celle d'un relevé.
    pub from_bank: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewOp {
    #[serde(flatten)]
    pub op: ParsedOp,
    /// Empreinte calculée sur le fichier entier.
    pub fingerprint: String,
    /// Déjà présente dans Thunes : sera ignorée.
    pub duplicate: bool,
    /// Pourquoi : « import » (relevé déjà importé) ou « banque » (déjà synchronisée).
    pub duplicate_of: Option<String>,
}

/// Repère les opérations déjà présentes : même empreinte qu'une opération
/// importée, ou même montant qu'une opération reçue de la banque à
/// `MATCH_DAYS` jours près (chaque opération existante ne sert qu'une fois).
pub fn find_duplicates(
    ops: &[ParsedOp],
    fps: &[String],
    existing: &[ExistingOp],
) -> Vec<Option<String>> {
    let known: HashSet<&str> = existing.iter().map(|e| e.fingerprint.as_str()).collect();
    let mut used: HashSet<usize> = HashSet::new();
    ops.iter()
        .zip(fps)
        .map(|(op, fp)| {
            if known.contains(fp.as_str()) {
                return Some("import".to_owned());
            }
            let best = existing
                .iter()
                .enumerate()
                .filter(|(i, e)| {
                    e.from_bank
                        && !used.contains(i)
                        && e.amount_cents == op.amount_cents
                        && (e.date - op.date).num_days().abs() <= crate::store::MATCH_DAYS
                })
                .min_by_key(|(_, e)| (e.date - op.date).num_days().abs())
                .map(|(i, _)| i);
            best.map(|i| {
                used.insert(i);
                "banque".to_owned()
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct ProposedValuation {
    pub date: NaiveDate,
    pub value_cents: Cents,
    pub invested_cents: Option<Cents>,
    /// « fichier » (écrit tel quel) ou « calculé » (reconstitué à partir des opérations).
    pub origin: String,
    pub evidence: Option<String>,
    pub existing: Option<ExistingValuation>,
    /// Coché par défaut dans l'aperçu.
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Ok,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub level: Level,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analysis {
    pub operations: Vec<PreviewOp>,
    pub new_operations: usize,
    pub duplicate_operations: usize,
    pub period: Option<(NaiveDate, NaiveDate)>,
    pub valuations: Vec<ProposedValuation>,
    pub checks: Vec<Check>,
    /// Il manque un solde de référence pour reconstituer l'historique.
    pub needs_closing_balance: bool,
}

/// Empreinte de chaque opération : date, montant et rang parmi les opérations
/// identiques du même jour. Le libellé n'en fait pas partie, car il change d'un
/// format d'export à l'autre (CSV, OFX) pour la même opération.
pub fn fingerprints(ops: &[ParsedOp]) -> Vec<String> {
    let mut seen: BTreeMap<(NaiveDate, Cents), usize> = BTreeMap::new();
    ops.iter()
        .map(|o| {
            let n = seen.entry((o.date, o.amount_cents)).or_default();
            let fp = format!("{}|{}|{}", o.date, o.amount_cents, n);
            *n += 1;
            fp
        })
        .collect()
}

pub fn euros(cents: Cents) -> String {
    let neg = cents < 0;
    let abs = cents.unsigned_abs();
    let int = (abs / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            grouped.push('\u{202f}');
        }
        grouped.push(ch);
    }
    format!(
        "{}{},{:02} €",
        if neg { "−" } else { "" },
        grouped,
        abs % 100
    )
}

fn fr(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

fn month_end(d: NaiveDate) -> NaiveDate {
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).expect("date valide") - Days::new(1)
}

fn check(level: Level, title: impl Into<String>, detail: impl Into<String>) -> Check {
    Check {
        level,
        title: title.into(),
        detail: detail.into(),
    }
}

/// Construit l'aperçu d'un import.
///
/// - `existing_ops`: opérations déjà enregistrées pour ce compte ;
/// - `existing`: valorisations déjà enregistrées pour ce compte ;
/// - `closing`: solde de fin saisi ou corrigé à la main (prioritaire) ;
/// - `already_imported`: date d'un import précédent du même fichier.
pub fn analyze(
    parsed: &Parsed,
    existing_ops: &[ExistingOp],
    existing: &[ExistingValuation],
    closing: Option<(NaiveDate, Cents)>,
    already_imported: Option<&str>,
    today: NaiveDate,
) -> Analysis {
    let mut checks = Vec::new();
    for note in &parsed.notes {
        checks.push(check(Level::Info, "Lecture du fichier", note.clone()));
    }
    if let Some(when) = already_imported {
        checks.push(check(
            Level::Warning,
            "Fichier déjà importé",
            format!("Ce même fichier a déjà été importé le {when}. Les opérations en double seront ignorées."),
        ));
    }

    // ---- opérations et doublons
    let fps = fingerprints(&parsed.operations);
    let dups = find_duplicates(&parsed.operations, &fps, existing_ops);
    let mut operations: Vec<PreviewOp> = parsed
        .operations
        .iter()
        .zip(&fps)
        .zip(dups)
        .map(|((op, fp), dup)| PreviewOp {
            op: op.clone(),
            fingerprint: fp.clone(),
            duplicate: dup.is_some(),
            duplicate_of: dup,
        })
        .collect();
    operations.sort_by_key(|o| std::cmp::Reverse(o.op.date));
    let duplicate_operations = operations.iter().filter(|o| o.duplicate).count();
    let new_operations = operations.len() - duplicate_operations;
    if duplicate_operations > 0 {
        let (level, title) = if new_operations == 0 {
            (Level::Warning, "Opérations déjà toutes présentes")
        } else {
            (Level::Info, "Doublons écartés")
        };
        checks.push(check(
            level,
            title,
            format!("{duplicate_operations} opération(s) déjà présente(s) dans Thunes (relevé déjà importé ou synchro bancaire) : elles ne seront pas ajoutées une deuxième fois."),
        ));
    }
    let future: Vec<&ParsedOp> = parsed
        .operations
        .iter()
        .filter(|o| o.date > today)
        .collect();
    if !future.is_empty() {
        checks.push(check(
            Level::Warning,
            "Dates dans le futur",
            format!(
                "{} opération(s) datée(s) après aujourd'hui (ex. le {}).",
                future.len(),
                fr(future[0].date)
            ),
        ));
    }

    let op_dates = || parsed.operations.iter().map(|o| o.date);
    let stated_dates = parsed.balances.iter().map(|b| b.date);
    let period = match (
        op_dates().chain(stated_dates.clone()).min(),
        op_dates().chain(stated_dates).max(),
    ) {
        (Some(a), Some(b)) => Some((a, b)),
        _ => None,
    };

    // ---- solde de référence
    let anchor: Option<StatedBalance> = match closing {
        Some((date, value)) => Some(StatedBalance {
            date,
            value_cents: value,
            kind: BalanceKind::Closing,
            evidence: "saisi par toi".into(),
            date_guessed: false,
        }),
        None => parsed
            .balances
            .iter()
            .filter(|b| b.kind == BalanceKind::Closing)
            .max_by_key(|b| b.date)
            .cloned(),
    };
    if let Some(a) = &anchor
        && a.date_guessed
        && closing.is_none()
    {
        checks.push(check(
                Level::Warning,
                "Date du solde supposée",
                format!("Le solde {} n'est pas daté dans le fichier ; il est considéré au {}. Corrige-le si besoin.", euros(a.value_cents), fr(a.date)),
            ));
    }

    let mut valuations: Vec<ProposedValuation> = Vec::new();
    let mut needs_closing_balance = false;

    if !parsed.operations.is_empty() {
        match &anchor {
            None => {
                needs_closing_balance = true;
                checks.push(check(
                    Level::Error,
                    "Solde manquant",
                    "Le fichier ne donne aucun solde : indique le solde du compte à la date de la dernière opération pour reconstituer l'historique.",
                ));
            }
            Some(a) => {
                let balance_at = |d: NaiveDate| -> Cents {
                    let mut v = a.value_cents;
                    for o in &parsed.operations {
                        if o.date > a.date && o.date <= d {
                            v += o.amount_cents;
                        } else if o.date > d && o.date <= a.date {
                            v -= o.amount_cents;
                        }
                    }
                    v
                };
                // Cohérence : les autres soldes écrits dans le fichier doivent retomber juste.
                let mut verified = 0;
                for b in parsed
                    .balances
                    .iter()
                    .filter(|b| !(b.date == a.date && b.value_cents == a.value_cents))
                {
                    let computed = balance_at(b.date);
                    if computed == b.value_cents {
                        verified += 1;
                    } else {
                        checks.push(check(
                            Level::Error,
                            "Soldes incohérents",
                            format!(
                                "Au {}, le fichier annonce {} mais les opérations donnent {} (écart de {}). Il manque peut-être des opérations.",
                                fr(b.date), euros(b.value_cents), euros(computed), euros(b.value_cents - computed)
                            ),
                        ));
                    }
                }
                if verified > 0 {
                    checks.push(check(
                        Level::Ok,
                        "Soldes cohérents",
                        format!("{verified} solde(s) du fichier retrouvé(s) au centime près à partir des opérations."),
                    ));
                }

                let first = op_dates().min().expect("au moins une opération");
                let last = op_dates()
                    .max()
                    .expect("au moins une opération")
                    .max(a.date);
                let mut dates: Vec<NaiveDate> = vec![first - Days::new(1)];
                let mut m = month_end(first);
                while m < last {
                    dates.push(m);
                    m = month_end(m + Days::new(1));
                }
                dates.push(last);
                if a.date < last && !dates.contains(&a.date) {
                    dates.push(a.date);
                }
                dates.sort();
                dates.dedup();
                for d in dates {
                    let from_file = parsed
                        .balances
                        .iter()
                        .find(|b| b.date == d && b.value_cents == balance_at(d));
                    let is_anchor = d == a.date;
                    valuations.push(ProposedValuation {
                        date: d,
                        value_cents: balance_at(d),
                        invested_cents: None,
                        origin: if is_anchor || from_file.is_some() {
                            "fichier"
                        } else {
                            "calculé"
                        }
                        .into(),
                        evidence: if is_anchor {
                            Some(a.evidence.clone())
                        } else {
                            from_file.map(|b| b.evidence.clone())
                        },
                        existing: None,
                        selected: true,
                    });
                }
            }
        }
    } else {
        // Pas d'opérations (PDF, série de valeurs) : on propose les valeurs écrites.
        let mut balances: Vec<&StatedBalance> = parsed.balances.iter().collect();
        if let Some(a) = &anchor
            && closing.is_some()
        {
            balances.retain(|b| b.date != a.date);
            balances.push(a);
        }
        balances.sort_by_key(|b| b.date);
        let mut seen_dates = HashSet::new();
        for b in balances {
            let first_for_date = seen_dates.insert(b.date);
            valuations.push(ProposedValuation {
                date: b.date,
                value_cents: b.value_cents,
                invested_cents: None,
                origin: "fichier".into(),
                evidence: Some(b.evidence.clone()),
                existing: None,
                selected: first_for_date,
            });
        }
        if seen_dates.len() < valuations.len() {
            checks.push(check(
                Level::Warning,
                "Plusieurs valeurs pour une même date",
                "Le fichier contient plusieurs montants candidats pour une même date : seul le premier est coché, choisis le bon.",
            ));
        }
        let opening = parsed
            .balances
            .iter()
            .find(|b| b.kind == BalanceKind::Opening);
        let closing_b = parsed
            .balances
            .iter()
            .filter(|b| b.kind == BalanceKind::Closing)
            .max_by_key(|b| b.date);
        match (opening, closing_b, parsed.totals) {
            (Some(o), Some(c), Some((debit, credit))) => {
                let expected = o.value_cents - debit + credit;
                if expected == c.value_cents {
                    checks.push(check(
                        Level::Ok,
                        "Relevé cohérent",
                        format!("{} − {} + {} = {} : le nouveau solde est juste.", euros(o.value_cents), euros(debit), euros(credit), euros(c.value_cents)),
                    ));
                } else {
                    checks.push(check(
                        Level::Error,
                        "Relevé incohérent",
                        format!(
                            "Ancien solde {} − débits {} + crédits {} = {}, mais le relevé annonce {} (écart de {}).",
                            euros(o.value_cents), euros(debit), euros(credit), euros(expected), euros(c.value_cents),
                            euros(c.value_cents - expected)
                        ),
                    ));
                }
            }
            (Some(_), Some(_), None) => checks.push(check(
                Level::Info,
                "Vérification partielle",
                "Le relevé donne l'ancien et le nouveau solde mais pas les totaux des opérations : l'enchaînement ne peut pas être vérifié.",
            )),
            _ => {}
        }
        if parsed.balances.iter().any(|b| b.date_guessed) {
            checks.push(check(
                Level::Warning,
                "Date supposée",
                "Certaines valeurs ne sont pas datées sur leur ligne : la date du document a été utilisée.",
            ));
        }
    }

    // ---- versements cumulés : rattachés à la valeur de même date (ou la plus proche)
    for inv in &parsed.invested {
        let target = valuations
            .iter_mut()
            .filter(|v| v.selected)
            .min_by_key(|v| (v.date - inv.date).num_days().abs());
        match target {
            Some(v) if (v.date - inv.date).num_days().abs() <= 31 => {
                v.invested_cents = Some(inv.cents);
            }
            _ => checks.push(check(
                Level::Info,
                "Versements non rattachés",
                format!(
                    "Total versé {} au {} : aucune valeur proche à laquelle le rattacher.",
                    euros(inv.cents),
                    fr(inv.date)
                ),
            )),
        }
    }

    // ---- comparaison avec ce qui est déjà enregistré
    let by_date: BTreeMap<NaiveDate, &ExistingValuation> =
        existing.iter().map(|e| (e.date, e)).collect();
    let mut conflicts = Vec::new();
    let mut identical = 0;
    for v in &mut valuations {
        if v.date > today {
            v.selected = false;
        }
        let Some(e) = by_date.get(&v.date) else {
            continue;
        };
        v.existing = Some((*e).clone());
        if e.value_cents == v.value_cents
            && (v.invested_cents.is_none() || v.invested_cents == e.invested_cents)
        {
            identical += 1;
            v.selected = false;
        } else {
            v.selected = false;
            conflicts.push(format!(
                "{} : {} dans Thunes ({}) contre {} ici",
                fr(v.date),
                euros(e.value_cents),
                source_label(&e.source),
                euros(v.value_cents)
            ));
        }
    }
    let compared = valuations.iter().filter(|v| v.existing.is_some()).count();
    if conflicts.len() >= 3
        && conflicts.len() * 2 > valuations.len()
        && conflicts.len() * 2 > compared
    {
        checks.push(check(
            Level::Warning,
            "Est-ce le bon compte ?",
            format!(
                "{} valeur(s) sur {} ne correspondent pas à celles déjà enregistrées sur ce compte : elles ne seront pas écrites. \
                 Si ce fichier concerne un autre contrat, choisis le bon compte ou crée-en un nouveau. \
                 S'il corrige un historique déjà importé, remplace les valeurs qui diffèrent.",
                conflicts.len(),
                valuations.len()
            ),
        ));
    }
    if !conflicts.is_empty() {
        let more = if conflicts.len() > 4 {
            format!(" … et {} autre(s)", conflicts.len() - 4)
        } else {
            String::new()
        };
        checks.push(check(
            Level::Warning,
            "Écarts avec tes données",
            format!(
                "{} valeur(s) diffèrent de celles déjà enregistrées ; elles ne sont pas cochées, à toi de trancher. {}{more}",
                conflicts.len(),
                conflicts.iter().take(4).cloned().collect::<Vec<_>>().join(" ; ")
            ),
        ));
    }
    if identical > 0 {
        checks.push(check(
            Level::Ok,
            "Déjà à jour",
            format!("{identical} valeur(s) identique(s) à celles déjà enregistrées."),
        ));
    }
    if valuations.iter().any(|v| v.value_cents < 0) {
        checks.push(check(
            Level::Info,
            "Solde négatif",
            "Au moins un solde proposé est négatif : vérifie que c'est bien le cas.",
        ));
    }

    // Les erreurs d'abord, puis les alertes…
    checks.sort_by_key(|c| std::cmp::Reverse(c.level as u8));
    Analysis {
        operations,
        new_operations,
        duplicate_operations,
        period,
        valuations,
        checks,
        needs_closing_balance,
    }
}

fn source_label(s: &str) -> &str {
    match s {
        "manual" => "saisie manuelle",
        "sync" | "coinbase" | "enable_banking" => "synchro",
        s if s.starts_with("import") => "import",
        s => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::StatedInvested;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn op(date: &str, cents: Cents) -> ParsedOp {
        ParsedOp {
            date: d(date),
            label: "x".into(),
            amount_cents: cents,
        }
    }
    fn bal(date: &str, cents: Cents, kind: BalanceKind) -> StatedBalance {
        StatedBalance {
            date: d(date),
            value_cents: cents,
            kind,
            evidence: "e".into(),
            date_guessed: false,
        }
    }
    fn today() -> NaiveDate {
        d("2026-12-03")
    }

    #[test]
    fn fingerprints_rank_identical_operations() {
        let fps = fingerprints(&[
            op("2026-11-02", -500),
            op("2026-11-02", -500),
            op("2026-11-03", -500),
        ]);
        assert_eq!(
            fps,
            vec![
                "2026-11-02|-500|0",
                "2026-11-02|-500|1",
                "2026-11-03|-500|0"
            ]
        );
    }

    #[test]
    fn rebuilds_month_end_balances_and_checks_consistency() {
        let p = Parsed {
            operations: vec![
                op("2026-10-15", -10000),
                op("2026-11-05", 50000),
                op("2026-11-20", -2000),
            ],
            balances: vec![
                bal("2026-11-20", 148000, BalanceKind::Closing),
                bal("2026-10-31", 100000, BalanceKind::Closing),
            ],
            ..Default::default()
        };
        let a = analyze(&p, &[], &[], None, None, today());
        let got: Vec<(NaiveDate, Cents)> = a
            .valuations
            .iter()
            .map(|v| (v.date, v.value_cents))
            .collect();
        assert_eq!(
            got,
            vec![
                (d("2026-10-14"), 110000),
                (d("2026-10-31"), 100000),
                (d("2026-11-20"), 148000)
            ]
        );
        assert_eq!(a.valuations[1].origin, "fichier");
        assert!(
            a.checks
                .iter()
                .any(|c| c.level == Level::Ok && c.title == "Soldes cohérents")
        );
        assert!(!a.checks.iter().any(|c| c.level == Level::Error));
    }

    #[test]
    fn flags_missing_operations() {
        let p = Parsed {
            operations: vec![op("2026-11-05", 50000)],
            balances: vec![
                bal("2026-11-30", 150000, BalanceKind::Closing),
                bal("2026-10-31", 90000, BalanceKind::Closing),
            ],
            ..Default::default()
        };
        let a = analyze(&p, &[], &[], None, None, today());
        assert_eq!(a.checks[0].level, Level::Error);
        assert!(a.checks[0].detail.contains("écart"));
    }

    #[test]
    fn duplicates_and_missing_balance() {
        let p = Parsed {
            operations: vec![op("2026-11-05", 100), op("2026-11-06", 200)],
            ..Default::default()
        };
        let known = vec![ExistingOp {
            date: d("2026-11-05"),
            amount_cents: 100,
            fingerprint: "2026-11-05|100|0".into(),
            from_bank: false,
        }];
        let a = analyze(&p, &known, &[], None, None, today());
        assert_eq!((a.new_operations, a.duplicate_operations), (1, 1));
        assert!(a.needs_closing_balance);
        assert!(a.valuations.is_empty());

        let a = analyze(
            &p,
            &known,
            &[],
            Some((d("2026-11-06"), 1000)),
            None,
            today(),
        );
        assert!(!a.needs_closing_balance);
        assert_eq!(a.valuations.last().unwrap().value_cents, 1000);
        assert_eq!(a.valuations[0].value_cents, 700);
    }

    #[test]
    fn history_over_another_contract_asks_for_the_account() {
        // L'historique d'une assurance vie déposé sur le PER : mêmes fins de mois, autres montants.
        let months = ["2026-07-31", "2026-08-31", "2026-09-30", "2026-10-31"];
        let p = Parsed {
            balances: months
                .iter()
                .map(|m| bal(m, 50000, BalanceKind::Closing))
                .collect(),
            ..Default::default()
        };
        let existing: Vec<_> = months
            .iter()
            .map(|m| ExistingValuation {
                date: d(m),
                value_cents: 580000,
                invested_cents: None,
                source: "import".into(),
            })
            .collect();
        let a = analyze(&p, &[], &existing, None, None, today());
        assert!(a.valuations.iter().all(|v| !v.selected));
        assert!(
            a.checks
                .iter()
                .any(|c| c.title == "Est-ce le bon compte ?"
                    && c.detail.contains("4 valeur(s) sur 4"))
        );
        // Un compte vide ne déclenche rien.
        let a = analyze(&p, &[], &[], None, None, today());
        assert!(a.valuations.iter().all(|v| v.selected));
        assert!(!a.checks.iter().any(|c| c.title == "Est-ce le bon compte ?"));
    }

    #[test]
    fn conflicts_with_existing_values_are_unchecked() {
        let p = Parsed {
            balances: vec![
                bal("2026-10-31", 100000, BalanceKind::Closing),
                bal("2026-11-30", 120000, BalanceKind::Closing),
            ],
            invested: vec![StatedInvested {
                date: d("2026-11-30"),
                cents: 110000,
                evidence: "e".into(),
            }],
            ..Default::default()
        };
        let existing = vec![
            ExistingValuation {
                date: d("2026-10-31"),
                value_cents: 100000,
                invested_cents: None,
                source: "manual".into(),
            },
            ExistingValuation {
                date: d("2026-11-30"),
                value_cents: 119000,
                invested_cents: None,
                source: "sync".into(),
            },
        ];
        let a = analyze(&p, &[], &existing, None, None, today());
        assert!(a.valuations.iter().all(|v| !v.selected));
        assert_eq!(a.valuations[1].invested_cents, Some(110000));
        assert!(
            a.checks
                .iter()
                .any(|c| c.title == "Écarts avec tes données")
        );
        assert!(a.checks.iter().any(|c| c.title == "Déjà à jour"));
    }

    #[test]
    fn statement_totals() {
        let p = Parsed {
            balances: vec![
                bal("2026-09-30", 100000, BalanceKind::Opening),
                bal("2026-10-31", 75500, BalanceKind::Closing),
            ],
            totals: Some((54500, 30000)),
            ..Default::default()
        };
        let a = analyze(&p, &[], &[], None, None, today());
        assert!(a.checks.iter().any(|c| c.title == "Relevé cohérent"));
        let p = Parsed {
            totals: Some((54500, 30100)),
            ..p
        };
        let a = analyze(&p, &[], &[], None, None, today());
        assert_eq!(a.checks[0].title, "Relevé incohérent");
    }

    #[test]
    fn euro_formatting() {
        assert_eq!(euros(123456), "1\u{202f}234,56 €");
        assert_eq!(euros(-5), "−0,05 €");
    }

    #[test]
    fn bank_operations_count_as_duplicates_within_a_few_days() {
        let op = |date: &str, amount: Cents| ParsedOp {
            date: d(date),
            label: "X".into(),
            amount_cents: amount,
        };
        let ops = vec![
            op("2026-11-02", -4500),
            op("2026-11-02", -4500),
            op("2026-11-20", -999),
        ];
        let fps = fingerprints(&ops);
        let existing = vec![
            ExistingOp {
                date: d("2026-11-04"),
                amount_cents: -4500,
                fingerprint: "bank|E1".into(),
                from_bank: true,
            },
            ExistingOp {
                date: d("2026-11-10"),
                amount_cents: -999,
                fingerprint: "bank|E2".into(),
                from_bank: true,
            },
        ];
        let dups = find_duplicates(&ops, &fps, &existing);
        // Une seule opération bancaire de 45 € : un seul doublon ; 9,99 € dix jours plus tôt n'en est pas un.
        assert_eq!(dups, vec![Some("banque".to_owned()), None, None]);
    }
}
