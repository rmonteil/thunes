//! Layout of the wealth report (bilan patrimonial).

use super::pdf::{ACCENT, Col, Doc, Font, INK, MARGIN, MUTED, Rgb, Row, fmt_pct1};
use super::{Bilan, ValueOrigin};
use crate::dossier::{format_date_fr, euros};
use crate::model::Cents;

/// Category colors, in the app's fixed order (light theme).
const SERIES: [u32; 8] = [
    0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0x6b7280,
];
/// Person colors (breakdown by person).
const PEOPLE: [u32; 6] = [0x257de0, 0xee7fac, 0x00b894, 0xf2a600, 0x6a4ce2, 0xf47230];

/// Usufruit scale (article 669 of the CGI): same source as the app's help
/// (`demembrement` in sources.ts, BOFiP).
pub const ART_669_URL: &str = "https://bofip.impots.gouv.fr/bofip/2323-PGP.html/identifiant=BOI-ENR-DMTG-10-40-10-50-20131223";
/// "Demandes de valeurs foncières" (DVF) data (DGFiP) on data.gouv.fr.
pub const DVF_URL: &str = "https://www.data.gouv.fr/fr/datasets/demandes-de-valeurs-foncieres/";

fn color(i: usize) -> Rgb {
    Rgb::hex(SERIES[i % SERIES.len()])
}

/// Amount rounded to the euro: "12 346 €".
fn e0(c: Cents) -> String {
    let rounded = (c as f64 / 100.0).round() as Cents * 100;
    euros(rounded)
}

fn signed(c: Cents) -> String {
    if c > 0 { format!("+{}", e0(c)) } else { e0(c) }
}

/// Chart gridline label: "250 k€", "1,2 M€".
fn compact(euros_value: f64) -> String {
    let a = euros_value.abs();
    let sign = if euros_value < 0.0 { "−" } else { "" };
    if a >= 1_000_000.0 {
        let v = a / 1_000_000.0;
        let s = if (v - v.round()).abs() < 0.05 {
            format!("{}", v.round() as i64)
        } else {
            format!("{v:.1}").replace('.', ",")
        };
        format!("{sign}{s} M€")
    } else if a >= 1_000.0 {
        format!("{sign}{} k€", (a / 1_000.0).round() as i64)
    } else {
        format!("{sign}{} €", a.round() as i64)
    }
}

fn pct(v: f64) -> String {
    format!("{} %", fmt_pct1(v * 100.0))
}

fn value_cell(value: Cents, date: Option<chrono::NaiveDate>, origin: ValueOrigin) -> String {
    match date {
        Some(d) => format!("{}\n{} · {}", e0(value), format_date_fr(d), origin.label()),
        None => format!("{}\n{}", e0(value), origin.label()),
    }
}

/// The report's PDF file.
pub fn render_pdf(b: &Bilan) -> Vec<u8> {
    let mut d = Doc::new();
    let s = b.options.sections;
    // A "Retenu" (counted) column only if a share or a démembrement
    // makes the counted value differ from the value of the whole account.
    let partial = b
        .properties
        .iter()
        .any(|p| p.counted_cents != p.value_cents)
        || b.groups
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| r.counted_cents != r.value_cents)
        || b.debts.iter().any(|r| r.counted_cents != r.remaining_cents);

    // ------------------------------------------------------------ header
    let y = d.y();
    d.text(
        MARGIN,
        y - 8.0,
        "DOCUMENT DÉCLARATIF ÉTABLI AVEC THUNES",
        Font::Bold,
        7.5,
        MUTED,
    );
    d.text(MARGIN, y - 38.0, "Bilan patrimonial", Font::Bold, 26.0, INK);
    d.text(MARGIN, y - 58.0, &b.scope_label, Font::Regular, 12.0, INK);
    let by = if b.author.trim().is_empty() {
        String::new()
    } else {
        format!(" · établi par {}", b.author)
    };
    d.text(
        MARGIN,
        y - 74.0,
        &format!(
            "Situation au {}{by} · {}",
            format_date_fr(b.as_of),
            b.options.audience.label()
        ),
        Font::Regular,
        9.0,
        MUTED,
    );
    d.gap(92.0);

    let t = &b.totals;
    let change = t
        .change_12m_cents
        .map(|c| format!("{} sur 12 mois", signed(c)))
        .unwrap_or_else(|| "Actif brut moins passif".into());
    d.cards(&[
        ("Patrimoine net".into(), e0(t.net_cents), change, ACCENT),
        (
            "Actif brut".into(),
            e0(t.gross_cents),
            "Avant déduction des dettes".into(),
            INK,
        ),
        (
            "Passif".into(),
            e0(t.debt_cents),
            "Capital restant dû et dettes".into(),
            INK,
        ),
        (
            "Disponible".into(),
            e0(t.liquid_cents),
            "Comptes courants et livrets".into(),
            INK,
        ),
    ]);
    d.paragraph(
        &format!(
            "Immobilier net de crédit : {} · Patrimoine financier net : {}. {} de l'actif est lu directement chez les établissements (synchronisation, relevés importés, cours de bourse) ; le reste est déclaré ou estimé, l'origine de chaque valeur est indiquée.",
            e0(t.real_estate_net_cents),
            e0(t.financial_net_cents),
            pct(b.verified_share)
        ),
        8.5,
        MUTED,
    );
    if let Some(c) = t.change_12m_cents.filter(|_| t.received_12m_cents > 0) {
        d.paragraph(
            &format!(
                "Sur 12 mois : {}, dont {} reçus par donation ou succession et {} d'épargne et d'évolution des marchés.",
                signed(c),
                e0(t.received_12m_cents),
                signed(c - t.received_12m_cents)
            ),
            8.5,
            MUTED,
        );
    }
    d.gap(4.0);

    // ------------------------------------------------------------ allocation
    if !b.by_category.is_empty() {
        d.section("Répartition de l'actif brut", 60.0);
        let parts: Vec<_> = b
            .by_category
            .iter()
            .map(|c| (c.label.clone(), e0(c.value_cents), c.share, color(c.color)))
            .collect();
        d.split_bar(&parts);
    }
    if b.by_person.len() > 1 {
        d.subtitle("Patrimoine net par personne", None, 40.0);
        let parts: Vec<_> = b
            .by_person
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    p.label.clone(),
                    e0(p.value_cents),
                    p.share,
                    Rgb::hex(PEOPLE[i % PEOPLE.len()]),
                )
            })
            .collect();
        d.split_bar(&parts);
        if b.has_dismemberment {
            d.paragraph(
                "Usufruit et nue-propriété comptés selon le barème fiscal (article 669 du CGI).",
                8.0,
                MUTED,
            );
        }
    }
    if s.history && b.history.len() >= 3 {
        d.section("Évolution du patrimoine net", 170.0);
        let pts: Vec<_> = b
            .history
            .iter()
            .map(|(dt, c)| (*dt, *c as f64 / 100.0))
            .collect();
        d.line_chart(&pts, compact);
    }

    // ------------------------------------------------------------ family
    if let Some(f) = b.family.as_ref().filter(|_| s.family) {
        d.section("Situation familiale", 60.0);
        if let Some(u) = &f.union {
            d.paragraph(&format!("Couple : {u}."), 9.0, INK);
        }
        if f.children > 0 {
            d.paragraph(
                &format!(
                    "{} enfant{} dans le foyer.",
                    f.children,
                    if f.children > 1 { "s" } else { "" }
                ),
                9.0,
                INK,
            );
        }
        d.gap(4.0);
        let rows: Vec<Row> = f
            .members
            .iter()
            .map(|m| {
                Row::new(vec![
                    m.name.clone(),
                    m.relation.clone(),
                    m.birth_date
                        .map(format_date_fr)
                        .unwrap_or_else(|| "non indiquée".into()),
                    m.age.map(|a| format!("{a} ans")).unwrap_or_default(),
                ])
            })
            .collect();
        d.table(
            &[
                Col::left("Personne", 3.0),
                Col::left("Lien", 2.0),
                Col::left("Date de naissance", 2.0),
                Col::right("Âge", 1.0),
            ],
            &rows,
        );
    }

    // ------------------------------------------------------------ assets
    d.section("Actif", 80.0);
    let re_total: Cents = b.properties.iter().map(|p| p.counted_cents).sum();
    d.subtitle(
        "Immobilier",
        (!b.properties.is_empty()).then(|| e0(re_total)).as_deref(),
        40.0,
    );
    if b.properties.is_empty() {
        d.none("Néant.");
    } else {
        let mut cols = vec![
            Col::left("Bien", 3.0),
            Col::left("Usage", 1.6),
            Col::left("Acquisition", 1.5),
            Col::left("Détention", 2.1),
            Col::right("Valeur du bien", 2.3),
        ];
        if partial {
            cols.push(Col::right("Retenu", 1.4));
        }
        let mut rows: Vec<Row> = b
            .properties
            .iter()
            .map(|p| {
                let mut cells = vec![
                    if p.description.is_empty() {
                        p.name.clone()
                    } else {
                        format!("{}\n{}", p.name, p.description)
                    },
                    p.usage.clone(),
                    format!("{}\n{}", format_date_fr(p.acquired_on), e0(p.purchase_price_cents)),
                    p.owners.clone(),
                    value_cell(p.value_cents, p.value_date, p.origin),
                ];
                if partial {
                    cells.push(e0(p.counted_cents));
                }
                Row::new(cells)
            })
            .collect();
        if partial {
            rows.push(Row::total(vec![
                "Total retenu".into(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                e0(re_total),
            ]));
        }
        d.table(&cols, &rows);
    }

    for g in &b.groups {
        d.subtitle(&g.title, Some(&e0(g.total_cents)), 40.0);
        let show_gain = g.rows.iter().any(|r| r.invested_cents.is_some());
        let mut cols = vec![
            Col::left("Compte", 3.0),
            Col::left("Titulaires", 2.0),
            Col::left("Ouvert le", 1.4),
        ];
        if show_gain {
            cols.push(Col::right("Versé · plus-value", 1.8));
        }
        cols.push(Col::right("Valeur", 2.3));
        if partial {
            cols.push(Col::right("Retenu", 1.4));
        }
        let rows: Vec<Row> = g
            .rows
            .iter()
            .map(|r| {
                let sub = [r.institution.as_str(), r.kind.as_str()]
                    .iter()
                    .filter(|x| !x.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" · ");
                let mut cells = vec![
                    if sub.is_empty() {
                        r.name.clone()
                    } else {
                        format!("{}\n{}", r.name, sub)
                    },
                    r.owners.clone(),
                    r.opened_on.map(format_date_fr).unwrap_or_default(),
                ];
                if show_gain {
                    cells.push(match (r.invested_cents, r.gain_cents) {
                        (Some(i), Some(g)) => format!("{}\n{}", e0(i), signed(g)),
                        (Some(i), None) => e0(i),
                        _ => String::new(),
                    });
                }
                cells.push(value_cell(r.value_cents, r.value_date, r.origin));
                if partial {
                    cells.push(e0(r.counted_cents));
                }
                Row::new(cells)
            })
            .collect();
        d.table(&cols, &rows);
    }
    if b.groups.is_empty() {
        d.subtitle("Comptes et placements", None, 20.0);
        d.none("Néant.");
    }

    if s.positions {
        for p in &b.positions {
            d.subtitle(
                &format!("Lignes de « {} »", p.account),
                Some(&e0(p.total_cents)),
                40.0,
            );
            let mut rows: Vec<Row> = p
                .lines
                .iter()
                .map(|l| {
                    Row::new(vec![
                        format!("{}\n{}", l.name, l.isin),
                        fmt_qty(l.quantity),
                        l.price
                            .map(|x| format!("{} €", fmt_dec(x, 2)))
                            .unwrap_or_else(|| "—".into()),
                        e0(l.value_cents),
                        pct(l.weight),
                    ])
                })
                .collect();
            if p.cash_cents != 0 {
                rows.push(Row::new(vec![
                    "Espèces".into(),
                    String::new(),
                    String::new(),
                    e0(p.cash_cents),
                    String::new(),
                ]));
            }
            d.table(
                &[
                    Col::left("Titre", 4.0),
                    Col::right("Quantité", 1.3),
                    Col::right("Cours", 1.4),
                    Col::right("Valeur", 1.6),
                    Col::right("Poids", 1.0),
                ],
                &rows,
            );
        }
    }

    // ------------------------------------------------------------ liabilities
    d.section("Passif", 60.0);
    if b.debts.is_empty() {
        d.none("Néant : aucun crédit ni dette en cours.");
    } else {
        let mut cols = vec![
            Col::left("Dette", 3.0),
            Col::right("Emprunté · taux", 1.7),
            Col::right("Mensualité", 1.4),
            Col::left("Début · fin", 1.5),
            Col::left("Assurance", 1.8),
            Col::right("Restant dû", 1.6),
        ];
        if partial {
            cols.push(Col::right("Retenu", 1.4));
        }
        let mut rows: Vec<Row> = b
            .debts
            .iter()
            .map(|r| {
                let mut cells = vec![
                    format!("{}\n{}", r.label, r.nature),
                    match (r.borrowed_cents, r.rate_pct) {
                        (Some(a), Some(t)) => format!("{}\n{} %", e0(a), fmt_dec(t, 2)),
                        (Some(a), None) => e0(a),
                        _ => String::new(),
                    },
                    r.monthly_cents.map(e0).unwrap_or_default(),
                    match (r.start_date, r.end_date) {
                        (Some(a), Some(z)) => format!("{}\n{}", format_date_fr(a), format_date_fr(z)),
                        (None, Some(z)) => format!("fin {}", format_date_fr(z)),
                        _ => String::new(),
                    },
                    r.insurance.clone(),
                    e0(r.remaining_cents),
                ];
                if partial {
                    cells.push(e0(r.counted_cents));
                }
                Row::new(cells)
            })
            .collect();
        let monthly: Cents = b.debts.iter().filter_map(|r| r.monthly_cents).sum();
        let mut total = vec![
            "Total".to_string(),
            String::new(),
            e0(monthly),
            String::new(),
            String::new(),
            e0(b.debts.iter().map(|r| r.remaining_cents).sum()),
        ];
        if partial {
            total.push(e0(t.debt_cents));
        }
        rows.push(Row::total(total));
        d.table(&cols, &rows);
    }

    // ------------------------------------------------------------ income
    if let Some(bu) = b.budget.as_ref().filter(|_| s.budget) {
        d.section("Revenus, charges et endettement", 80.0);
        // No income on the accounts followed (paid elsewhere): the income printed
        // is the declared one, and the savings are measured on the contributions.
        let unseen_income = bu.contributions_monthly_cents > 0
            && bu.savings_base_cents == bu.contributions_monthly_cents;
        let mut facts = vec![
            (
                "Revenus mensuels".to_string(),
                if unseen_income {
                    format!(
                        "{} déclarés au budget ; sur les comptes suivis, {} d'apports",
                        e0(bu.income_monthly_cents),
                        e0(bu.contributions_monthly_cents)
                    )
                } else if bu.contributions_monthly_cents > 0 {
                    format!(
                        "{} de revenus et {} d'apports du foyer",
                        e0(bu.income_monthly_cents),
                        e0(bu.contributions_monthly_cents)
                    )
                } else {
                    e0(bu.income_monthly_cents)
                },
            ),
            (
                "Dépenses mensuelles".to_string(),
                format!("{} ({})", e0(bu.expenses_monthly_cents), bu.expenses_source),
            ),
            (
                "Mensualités de crédit".to_string(),
                e0(bu.loan_payments_monthly_cents),
            ),
            (
                "Taux d'endettement".to_string(),
                match bu.debt_ratio {
                    Some(r) => format!(
                        "{} de {} de revenus avant impôt, d'après le budget (plafond du HCSF, décision D-HCSF-2021-7 : {} au plus)",
                        pct(r),
                        e0(bu.debt_income_monthly_cents),
                        pct(bu.debt_limit)
                    ),
                    None => "non calculable (revenus inconnus)".into(),
                },
            ),
            (
                "Épargne mensuelle".to_string(),
                format!(
                    "{}{} ({})",
                    e0(bu.savings_monthly_cents),
                    bu.savings_rate
                        .map(|r| format!(
                            ", soit {} de {}",
                            pct(r),
                            if unseen_income {
                                format!("{} d'apports", e0(bu.savings_base_cents))
                            } else if bu.contributions_monthly_cents > 0 {
                                format!("{} de revenus et apports", e0(bu.savings_base_cents))
                            } else {
                                format!("{} de revenus", e0(bu.savings_base_cents))
                            }
                        ))
                        .unwrap_or_default(),
                    bu.savings_source
                ),
            ),
        ];
        if bu.loan_principal_monthly_cents > 0 {
            facts.push((
                "Capital de crédit remboursé".into(),
                format!(
                    "{} par mois, payés dans les dépenses et comptés dans l'épargne",
                    e0(bu.loan_principal_monthly_cents)
                ),
            ));
        }
        if bu.exceptional_monthly_cents > 0 {
            facts.push((
                "Dépenses exceptionnelles".into(),
                format!(
                    "{} par mois en moyenne, déduites de l'épargne",
                    e0(bu.exceptional_monthly_cents)
                ),
            ));
        }
        if let Some(tx) = &bu.tax {
            let year = tx.year.map(|y| format!(" ({y})")).unwrap_or_default();
            if let Some(r) = tx.rfr_cents {
                facts.push((format!("Revenu fiscal de référence{year}"), e0(r)));
            }
            if let Some(r) = tx.taxable_cents {
                facts.push(("Revenu net imposable".into(), e0(r)));
            }
            if let Some(p) = tx.parts {
                facts.push((
                    "Parts de quotient familial".into(),
                    fmt_dec(p, 2)
                        .trim_end_matches('0')
                        .trim_end_matches(',')
                        .to_string(),
                ));
            }
            if let Some(r) = tx.withholding_rate {
                facts.push(("Taux du prélèvement à la source".into(), pct(r)));
            }
        }
        d.facts(&facts);
        d.paragraph(
            &format!(
                "Taux d'endettement {}.",
                bu.debt_income_basis.trim_end_matches('.')
            ),
            8.0,
            MUTED,
        );
        // Not in the ratio above, which is today's: a lender adds them.
        if !bu.debt_deferred.is_empty() {
            d.paragraph(&bu.debt_deferred.join(" "), 8.0, INK);
        }
        if let Some(declared) = bu.declared_income_gap_cents {
            d.paragraph(
                &format!(
                    "À vérifier : le budget déclare {} de revenus nets par mois, les relevés en montrent {}, soit plus de 20 % d'écart. L'endettement repose sur les premiers, l'épargne sur les seconds.",
                    e0(declared),
                    e0(bu.income_monthly_cents)
                ),
                8.0,
                INK,
            );
        }
    }

    // ------------------------------------------------------------ transmission
    if let Some(tr) = b.transmission.as_ref().filter(|_| s.transmission) {
        d.section("Transmission", 60.0);
        d.subtitle("Assurances vie et PER : bénéficiaires", None, 30.0);
        if tr.contracts.is_empty() {
            d.none("Néant.");
        } else {
            let rows: Vec<Row> = tr
                .contracts
                .iter()
                .map(|c| {
                    let beneficiaries = if !c.beneficiaries.is_empty() {
                        c.beneficiaries.join("\n")
                    } else if !c.clause_text.trim().is_empty() {
                        c.clause_text.trim().to_string()
                    } else {
                        "non indiqués".into()
                    };
                    Row {
                        plain: vec![3],
                        ..Row::new(vec![
                            format!("{}\n{} · {}", c.name, c.insurer, c.kind),
                            c.insured.clone(),
                            c.value_cents.map(e0).unwrap_or_default(),
                            beneficiaries,
                        ])
                    }
                })
                .collect();
            d.table(
                &[
                    Col::left("Contrat", 2.8),
                    Col::left("Assuré", 1.8),
                    Col::right("Valeur de rachat", 1.6),
                    Col::left("Bénéficiaires", 3.6),
                ],
                &rows,
            );
        }
        d.subtitle("Donations des 15 dernières années", None, 30.0);
        if tr.donations.is_empty() {
            d.none("Néant (aucune donation enregistrée).");
        } else {
            let rows: Vec<Row> = tr
                .donations
                .iter()
                .map(|x| {
                    Row::new(vec![
                        format_date_fr(x.date),
                        x.donor.clone(),
                        x.donee.clone(),
                        x.kind.clone(),
                        e0(x.value_cents),
                    ])
                })
                .collect();
            d.table(
                &[
                    Col::left("Date", 1.3),
                    Col::left("Donateur", 2.0),
                    Col::left("Bénéficiaire", 2.0),
                    Col::left("Nature", 2.2),
                    Col::right("Montant", 1.5),
                ],
                &rows,
            );
        }
    }

    // ------------------------------------------------------------ method
    d.section("Méthode et sources", 60.0);
    d.bullet(
        &format!("Valeurs au {} telles qu'enregistrées dans Thunes. Ce document est déclaratif : il n'est pas certifié par les établissements, qui peuvent fournir leurs propres relevés ou attestations.", format_date_fr(b.as_of)),
        8.5,
        INK,
    );
    d.bullet("Origine de chaque valeur : « synchronisé » (lu chez l'établissement), « relevé importé », « cours du jour » (lignes de bourse), « recalculé » (d'après les opérations), « estimé », « déclaré » (saisi à la main).", 8.5, INK);
    d.bullet(
        "Assurance vie et PER : valeur de rachat (encours du contrat) à la date indiquée.",
        8.5,
        INK,
    );
    if b.has_estimated_property {
        d.bullet(
            &format!("Immobilier « estimation DVF » : prix d'achat actualisé selon l'évolution du prix médian au m² des ventes de la commune (données Demandes de valeurs foncières de la DGFiP, {DVF_URL}). Ce n'est pas une expertise."),
            8.5,
            INK,
        );
    }
    d.bullet("Crédits immobiliers : capital restant dû calculé d'après le tableau d'amortissement du prêt. Les biens figurent à leur valeur brute à l'actif, leurs crédits au passif.", 8.5, INK);
    if b.has_dismemberment {
        d.bullet(&format!("Usufruit et nue-propriété : part économique selon le barème de l'article 669 du CGI (BOFiP : {ART_669_URL})."), 8.5, INK);
    }
    if partial {
        d.bullet("« Retenu » : part de la valeur comptée dans ce bilan (quote-part de détention, démembrement, personnes choisies).", 8.5, INK);
    }

    let footer = format!(
        "Bilan patrimonial · {} · situation au {}",
        b.scope_label,
        format_date_fr(b.as_of)
    );
    d.finish("Bilan patrimonial", &b.author, &footer, b.as_of)
}

/// Number with `n` decimals, decimal comma and thousands-separator spaces.
fn fmt_dec(v: f64, n: usize) -> String {
    let s = format!("{:.*}", n, v.abs());
    let (int, frac) = s
        .split_once('.')
        .map(|(a, b)| (a.to_string(), Some(b.to_string())))
        .unwrap_or((s.clone(), None));
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('\u{202f}');
        }
        grouped.push(ch);
    }
    let sign = if v < 0.0 { "−" } else { "" };
    match frac {
        Some(f) => format!("{sign}{grouped},{f}"),
        None => format!("{sign}{grouped}"),
    }
}

/// Number of shares: whole if possible, otherwise up to 4 decimals.
fn fmt_qty(q: f64) -> String {
    if (q - q.round()).abs() < 1e-9 {
        fmt_dec(q, 0)
    } else {
        let s = fmt_dec(q, 4);
        s.trim_end_matches('0').trim_end_matches(',').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers_the_french_way() {
        assert_eq!(e0(12_345_67), "12\u{202f}346\u{a0}€");
        assert_eq!(signed(1_000_00), "+1\u{202f}000\u{a0}€");
        assert_eq!(compact(250_000.0), "250 k€");
        assert_eq!(compact(1_260_000.0), "1,3 M€");
        assert_eq!(compact(2_000_000.0), "2 M€");
        assert_eq!(fmt_dec(1234.5, 2), "1\u{202f}234,50");
        assert_eq!(fmt_qty(12.0), "12");
        assert_eq!(fmt_qty(0.125), "0,125");
    }
}
