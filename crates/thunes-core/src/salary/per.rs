//! Intérêt d'un versement sur un PER : la source unique du conseil.
//!
//! Le plan d'épargne, le rappel de fin d'année, la boîte « À faire » et la page
//! « Mon impôt » lisent tous ce verdict. Il repose sur un calcul réel :
//!
//! - **Économie d'impôt** = impôt net du foyer avant le versement moins impôt
//!   net après, tranche par tranche (décote et quotient familial compris).
//!   L'impôt net retire les **réductions** d'impôt (dons, investissement
//!   locatif… : non remboursables, la part qui dépasse l'impôt est perdue) et
//!   n'est pas réclamé sous **61 €** (CGI art. 1657-1 bis). Les **crédits**
//!   d'impôt (emploi à domicile, garde d'enfant) sont remboursés de toute façon :
//!   ils ne changent pas l'économie.
//! - **Montant utile** : on verse par pas de 100 € tant que chaque pas fait
//!   gagner nettement plus (≥ 4 points) que la tranche supposée à la sortie.
//!   Au-delà, la déduction ne fait que reporter l'impôt.
//! - **Comparaison à effort égal** : le PER (versement V, impôt évité S) est
//!   comparé au PEA et à l'assurance vie alimentés avec V − S, même rendement,
//!   jusqu'à la retraite. Fiscalité de sortie : `projection::exit_tax_cents`
//!   (versements déduits au barème à la tranche de sortie, gains au PFU).
//! - **Préalables** : épargne de précaution complète et capacité d'épargne,
//!   car l'argent est bloqué jusqu'à la retraite.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use super::{TaxEstimate, euros, tax};
use crate::model::{AccountKind, Cents};
use crate::projection::{Exit, exit_tax_cents};

/// Impôt non réclamé en dessous de ce montant (avant crédits d'impôt).
pub const RECOVERY_THRESHOLD_CENTS: Cents = 61_00;
/// Rendement annuel supposé, le même pour le PER, le PEA et l'assurance vie :
/// seule la fiscalité les distingue dans la comparaison.
pub const ASSUMED_RETURN: f64 = 0.04;
/// Horizon retenu quand la date de retraite est inconnue.
pub const DEFAULT_HORIZON_YEARS: f64 = 20.0;
/// Pas de calcul du montant utile.
const STEP_CENTS: Cents = 100_00;
/// Un pas de versement est utile s'il fait gagner au moins la tranche de
/// sortie + 4 points (sinon, la déduction ne fait que reporter l'impôt).
const USEFUL_MARGIN: f64 = 0.04;
/// Seuils du verdict : avantage sur la meilleure alternative et taux d'économie.
const GOOD_ADVANTAGE: f64 = 0.10;
const GOOD_RATE: f64 = 0.20;
/// Pension imposable ≈ pension nette × 1,035 (CSG déductible 5,9 %, CSG non
/// déductible, CRDS et CASA 3,2 % : taux plein).
const PENSION_TAXABLE_PER_NET: f64 = 1.035;

/// Ce que vaut un versement sur un PER pour ce foyer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Économie nette nettement supérieure à un PEA ou une assurance vie.
    Interessant,
    /// Possible, mais l'avantage est trop faible pour bloquer l'argent.
    Neutre,
    /// La déduction rapporte à peine plus (ou moins) que l'impôt à la sortie.
    PasInteressant,
    /// Intéressant, mais d'abord l'épargne de précaution (ou pas d'épargne possible).
    PasMaintenant,
    /// Aucun impôt à réduire : non imposable, ou impôt effacé par les réductions.
    ImpotNul,
    /// Plafond de l'année déjà utilisé.
    PlafondAtteint,
    /// Versements faits à partir de 70 ans : plus déductibles (LF 2026).
    TropAge,
}

/// Tranche supposée à la sortie du PER et horizon de blocage.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExitGuess {
    /// Taux réel d'impôt sur les euros retirés (barème, décote comprise).
    pub tmi: f64,
    /// Années jusqu'au départ à la retraite (le premier du foyer).
    pub years: f64,
    /// true si la tranche vient des pensions estimées (écran Retraite).
    pub from_pension: bool,
    /// true si l'horizon vient d'une date de départ connue.
    pub known_date: bool,
}

/// Tranche de sortie quand les pensions sont inconnues : celle juste en dessous
/// de la tranche actuelle (les revenus baissent à la retraite), 11 % sinon.
pub fn bracket_below(current: Option<f64>) -> f64 {
    const RATES: [f64; 5] = [0.0, 0.11, 0.30, 0.41, 0.45];
    match current {
        Some(t) => RATES
            .iter()
            .rev()
            .copied()
            .find(|b| *b < t - 1e-9)
            .unwrap_or(0.0),
        None => 0.11,
    }
}

/// Tranche à la sortie et horizon, d'après les pensions nettes mensuelles
/// estimées des adultes du foyer et leur premier départ. Sans pension connue,
/// la tranche juste en dessous de l'actuelle.
pub fn guess_exit(
    current: Option<&TaxEstimate>,
    pensions_net_monthly: &[Cents],
    first_retirement: Option<NaiveDate>,
    today: NaiveDate,
) -> ExitGuess {
    let known_date = first_retirement.is_some_and(|d| d > today);
    let years = first_retirement
        .filter(|d| *d > today)
        .map_or(DEFAULT_HORIZON_YEARS, |d| {
            ((d - today).num_days() as f64 / 365.25).max(1.0)
        });
    let pensions: Vec<Cents> = pensions_net_monthly
        .iter()
        .filter(|p| **p > 0)
        .map(|p| (*p as f64 * 12.0 * PENSION_TAXABLE_PER_NET).round() as Cents)
        .collect();
    match current {
        Some(t) if !pensions.is_empty() => {
            // À la retraite, les enfants ne sont en général plus à charge : parts de base.
            let h = tax::Household {
                parts: t.household().base_parts(),
                couple: t.couple,
                single_parent: false,
            };
            let taxable = tax::taxable_from_pensions(&pensions);
            ExitGuess {
                tmi: tax::effective_marginal(taxable, h),
                years,
                from_pension: true,
                known_date,
            }
        }
        _ => ExitGuess {
            tmi: bracket_below(current.map(|t| t.marginal_rate)),
            years,
            from_pension: false,
            known_date,
        },
    }
}

/// Ce que le moteur doit savoir en plus de l'impôt du foyer.
pub struct PerInputs<'a> {
    pub tax: &'a TaxEstimate,
    /// Plafond de l'année (avis d'impôt reports compris, ou estimé).
    pub ceiling_cents: Cents,
    pub ceiling_from_notice: bool,
    /// Déjà versé cette année sur les PER du foyer.
    pub paid_cents: Cents,
    /// Tous les adultes ont 70 ans ou plus.
    pub all_too_old: bool,
    /// Certains adultes seulement ont 70 ans ou plus.
    pub some_too_old: bool,
    pub exit: ExitGuess,
    /// Manque pour l'épargne de précaution (> 0 : incomplète).
    pub precaution_gap_cents: Cents,
    /// Ce que le foyer peut épargner sur un an, s'il est connu.
    pub yearly_capacity_cents: Option<Cents>,
    pub today: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PerAdvice {
    pub verdict: Verdict,
    /// Titre et explication, prêts à afficher (plan d'épargne, Mon impôt).
    pub title: String,
    pub detail: String,
    pub ceiling_cents: Cents,
    pub ceiling_from_notice: bool,
    pub paid_cents: Cents,
    /// Reste déductible cette année.
    pub room_cents: Cents,
    /// Impôt du barème (après décote), puis après réductions et seuil de 61 €.
    pub gross_tax_cents: Cents,
    pub net_tax_cents: Cents,
    pub reductions_cents: Cents,
    pub credits_cents: Cents,
    /// Versement au-delà duquel la déduction ne rapporte presque plus rien.
    pub useful_cents: Cents,
    /// Montant conseillé (ou examiné, si le PER n'est pas conseillé).
    pub amount_cents: Cents,
    /// Impôt évité pour ce montant, et ce qu'il représente du versement.
    pub saving_cents: Cents,
    pub saving_rate: f64,
    /// Impôt évité si tout le reste du plafond était versé.
    pub saving_room_cents: Cents,
    pub exit: ExitGuess,
    /// Effort réel : versement moins impôt évité.
    pub effort_cents: Cents,
    /// Valeur nette d'impôt à la retraite, pour cet effort, de chaque solution.
    pub per_net_cents: Cents,
    pub pea_net_cents: Cents,
    pub av_net_cents: Cents,
    /// PER ÷ meilleure alternative − 1.
    pub advantage: f64,
    /// « PEA » ou « assurance vie ».
    pub best_alternative: &'static str,
}

impl PerAdvice {
    /// À présenter comme une action à faire (rappels, fin d'année).
    pub fn worth_it(&self) -> bool {
        self.verdict == Verdict::Interessant
    }
}

/// Impôt évité par une déduction, sur l'impôt réellement dû.
fn saving(t: &TaxEstimate, d: Cents) -> Cents {
    t.saving(d)
}

/// Valeur nette d'impôt, à la sortie, de chaque solution pour un versement V.
struct Compared {
    effort: f64,
    per: f64,
    pea: f64,
    av: f64,
}

fn compare(v: Cents, s: Cents, exit: &ExitGuess, couple: bool) -> Compared {
    let v = v as f64;
    let effort = (v - s as f64).max(0.0);
    let n = exit.years;
    let f = (1.0 + ASSUMED_RETURN).powf(n);
    let net = |kind: AccountKind, basis: f64, deducted: bool| {
        let value = basis * f;
        value
            - exit_tax_cents(
                kind,
                Exit {
                    value,
                    basis,
                    held_years: n,
                    tmi: exit.tmi,
                    per_deducted: deducted,
                    couple,
                },
            )
    };
    Compared {
        effort,
        per: net(AccountKind::Per, v, true),
        pea: net(AccountKind::Pea, effort, false),
        av: net(AccountKind::AssuranceVie, effort, false),
    }
}

/// Plus grand versement (par pas de 100 €, sans dépasser `room`) dont chaque
/// pas fait gagner au moins la tranche de sortie + 4 points.
fn useful_amount(t: &TaxEstimate, room: Cents, exit_tmi: f64) -> Cents {
    let mut done = 0;
    let mut prev = 0;
    while done < room {
        let next = (done + STEP_CENTS).min(room);
        let s = saving(t, next);
        let rate = (s - prev) as f64 / (next - done) as f64;
        if rate < exit_tmi + USEFUL_MARGIN {
            break;
        }
        done = next;
        prev = s;
    }
    done
}

fn rate_str(r: f64) -> String {
    format!("{} %", (r * 100.0).round())
}

/// Verdict et chiffres du PER pour ce foyer.
pub fn evaluate(inp: &PerInputs) -> PerAdvice {
    let t = inp.tax;
    let room = (inp.ceiling_cents - inp.paid_cents.max(0)).max(0);
    let gross = t.gross_tax_cents();
    let net = t.net_tax_at(t.taxable_cents);
    let useful = if inp.all_too_old {
        0
    } else {
        useful_amount(t, room, inp.exit.tmi)
    };
    let capacity = inp
        .yearly_capacity_cents
        .map(|c| c.max(0) / STEP_CENTS * STEP_CENTS);
    let mut amount = useful.min(capacity.unwrap_or(Cents::MAX));
    if amount <= 0 {
        // Rien d'utile (ou pas d'épargne possible) : on chiffre un versement
        // modeste pour montrer ce qu'il rapporterait.
        amount = if useful > 0 {
            useful.min(1_000_00)
        } else {
            room.min(1_000_00)
        };
    }
    let s = saving(t, amount);
    let s_room = saving(t, room);
    let cmp = compare(amount, s, &inp.exit, t.couple);
    let (best, best_name) = if cmp.av > cmp.pea {
        (cmp.av, "assurance vie")
    } else {
        (cmp.pea, "PEA")
    };
    let advantage = if best > 0.0 {
        cmp.per / best - 1.0
    } else {
        0.0
    };
    let rate = if amount > 0 {
        s as f64 / amount as f64
    } else {
        0.0
    };

    let verdict = if inp.all_too_old {
        Verdict::TropAge
    } else if room == 0 {
        Verdict::PlafondAtteint
    } else if s_room == 0 {
        Verdict::ImpotNul
    } else if useful == 0 || advantage < 0.0 {
        Verdict::PasInteressant
    } else if advantage < GOOD_ADVANTAGE || rate < GOOD_RATE {
        Verdict::Neutre
    } else if inp.precaution_gap_cents > 0 || capacity == Some(0) {
        // Intéressant, mais l'argent serait bloqué : d'abord la précaution.
        Verdict::PasMaintenant
    } else {
        Verdict::Interessant
    };

    let mut a = PerAdvice {
        verdict,
        title: String::new(),
        detail: String::new(),
        ceiling_cents: inp.ceiling_cents,
        ceiling_from_notice: inp.ceiling_from_notice,
        paid_cents: inp.paid_cents.max(0),
        room_cents: room,
        gross_tax_cents: gross,
        net_tax_cents: net,
        reductions_cents: t.reductions_cents,
        credits_cents: t.credits_cents,
        useful_cents: useful,
        amount_cents: amount,
        saving_cents: s,
        saving_rate: rate,
        saving_room_cents: s_room,
        exit: inp.exit.clone(),
        effort_cents: cmp.effort.round() as Cents,
        per_net_cents: cmp.per.round() as Cents,
        pea_net_cents: cmp.pea.round() as Cents,
        av_net_cents: cmp.av.round() as Cents,
        advantage,
        best_alternative: best_name,
    };
    let (title, detail) = texts(&a, inp, capacity);
    a.title = title;
    a.detail = detail;
    a
}

fn texts(a: &PerAdvice, inp: &PerInputs, capacity: Option<Cents>) -> (String, String) {
    let ceiling_src = if a.ceiling_from_notice {
        "d'après ton avis d'impôt, reports compris"
    } else {
        "estimé d'après tes revenus, hors reports"
    };
    let paid_note = if a.paid_cents > 0 {
        format!(", dont {} déjà versés cette année", euros(a.paid_cents))
    } else {
        String::new()
    };
    let years = a.exit.years.round() as i64;
    let horizon = if a.exit.known_date {
        format!("ta retraite, dans environ {years} ans")
    } else {
        "ta retraite".to_string()
    };
    let exit_src = if a.exit.from_pension {
        "d'après ta retraite estimée"
    } else {
        "supposée une tranche en dessous de la tienne"
    };
    let old_note = if inp.some_too_old && !inp.all_too_old {
        " Les versements faits à partir de 70 ans ne sont plus déductibles : seul compte le plafond des membres du foyer plus jeunes."
    } else {
        ""
    };
    let carry = "Ce qui reste de ton plafond se reporte sur les années suivantes (3 ans pour les plafonds 2023 à 2025, 5 ans à partir de 2026) : ton avis d'impôt indique ce qui expire en premier.";
    let credits_note = if a.credits_cents > 0 {
        format!(
            " Tes crédits d'impôt ({}, emploi à domicile, garde d'enfant…) te sont remboursés de toute façon : ils ne changent rien au calcul.",
            euros(a.credits_cents)
        )
    } else {
        String::new()
    };
    let reductions_note = if a.reductions_cents > 0 {
        format!(
            " Calcul fait sur ton impôt après tes réductions d'impôt ({}).",
            euros(a.reductions_cents)
        )
    } else if !inp.tax.from_notice {
        " Si tu as des réductions d'impôt (dons, investissement locatif, frais de scolarité…), indique-les avec ton avis d'impôt : elles peuvent rendre le PER inutile.".to_string()
    } else {
        String::new()
    };
    let compare = format!(
        "À effort égal ({} de ta poche une fois l'impôt évité), à {horizon} avec 4 % par an, le PER laisserait {} après impôt, contre {} pour un PEA et {} pour une assurance vie. Tranche à la sortie : {} ({exit_src}), en retirant par morceaux sur plusieurs années.",
        euros(a.effort_cents),
        euros(a.per_net_cents),
        euros(a.pea_net_cents),
        euros(a.av_net_cents),
        rate_str(a.exit.tmi)
    );
    let unlock = "L'argent est bloqué jusqu'à la retraite, sauf pour acheter ta résidence principale ou en cas d'accident de la vie (invalidité, décès du conjoint, fin des droits au chômage, surendettement).";
    let year_end = format!(
        "Pour réduire l'impôt sur les revenus {}, le versement doit être encaissé avant le 31 décembre.",
        inp.today.year()
    );
    match a.verdict {
        Verdict::TropAge => (
            "PER : versements plus déductibles après 70 ans".into(),
            "Depuis 2026, les versements faits à partir de 70 ans ne réduisent plus l'impôt (seuls leurs gains sont imposés à la sortie). Pour transmettre, l'assurance vie reste plus adaptée.".into(),
        ),
        Verdict::PlafondAtteint => (
            "PER : plafond de l'année atteint".into(),
            format!("Tu as déjà versé {} cette année, pour un plafond {ceiling_src} de {} : un versement de plus ne serait pas déductible.{old_note}", euros(a.paid_cents), euros(a.ceiling_cents)),
        ),
        Verdict::ImpotNul => {
            let why = if a.gross_tax_cents == 0 {
                "Tu ne paies pas d'impôt sur le revenu : une déduction ne te ferait rien gagner.".to_string()
            } else if a.reductions_cents > 0 && a.gross_tax_cents <= a.reductions_cents {
                format!("Ton impôt ({}) est déjà effacé par tes réductions d'impôt ({}) : une déduction ne te ferait rien gagner.", euros(a.gross_tax_cents), euros(a.reductions_cents))
            } else {
                "Ton impôt est sous le seuil de 61 €, qui n'est pas réclamé : une déduction ne te ferait rien gagner.".to_string()
            };
            (
                "PER : aucune économie d'impôt pour toi".into(),
                format!("{why} Les sommes versées seraient en plus imposées à la sortie. Préfère le PEA ou l'assurance vie, sans blocage.{credits_note} {carry}"),
            )
        }
        Verdict::PasInteressant => (
            "PER : pas intéressant pour toi aujourd'hui".into(),
            format!(
                "Verser {} ne ferait baisser ton impôt que de {} ({}), à peine plus que l'impôt payé à la sortie.{reductions_note} {compare} Un {} fait aussi bien sans bloquer l'argent.{credits_note} {carry}",
                euros(a.amount_cents),
                euros(a.saving_cents),
                rate_str(a.saving_rate),
                a.best_alternative
            ),
        ),
        Verdict::PasMaintenant => {
            let first = if inp.precaution_gap_cents > 0 {
                format!("complète d'abord ton épargne de précaution ({} manquants)", euros(inp.precaution_gap_cents))
            } else {
                "ton budget ne laisse pas d'épargne aujourd'hui : commence par dégager une marge chaque mois".to_string()
            };
            (
                format!("Ensuite, un PER : environ {} d'impôt en moins pour {}", euros(a.saving_cents), euros(a.amount_cents)),
                format!("Le PER est intéressant pour toi, mais l'argent y est bloqué jusqu'à la retraite : {first}.{reductions_note} {compare}{credits_note}{old_note}"),
            )
        }
        Verdict::Neutre => (
            "PER : possible, mais pas prioritaire".into(),
            format!(
                "Verser {} ferait environ {} d'impôt en moins ({}).{reductions_note} {compare} L'écart est trop faible pour bloquer l'argent jusqu'à la retraite : le {} reste plus souple. Si tu n'as pas besoin de cet argent avant, c'est possible.{credits_note} {carry}{old_note}",
                euros(a.amount_cents),
                euros(a.saving_cents),
                rate_str(a.saving_rate),
                a.best_alternative
            ),
        ),
        Verdict::Interessant => {
            let limit = if a.useful_cents < a.room_cents {
                format!(
                    " Au-delà de {}, tu passerais dans la tranche du dessous : chaque euro de plus ne rapporterait presque rien de plus que l'impôt à la sortie (verser tout le reste du plafond, {}, ne ferait que {} d'économie).",
                    euros(a.useful_cents),
                    euros(a.room_cents),
                    euros(a.saving_room_cents)
                )
            } else {
                String::new()
            };
            let cap = match capacity {
                Some(c) if c < a.useful_cents => format!(" Montant limité à ce que tu peux épargner en un an ({}).", euros(c)),
                _ => String::new(),
            };
            (
                format!("Verser {} sur un PER : environ {} d'impôt en moins", euros(a.amount_cents), euros(a.saving_cents)),
                format!(
                    "Soit {} du versement, calculé sur ton impôt réel. Plafond {ceiling_src} : reste {}{paid_note}.{limit}{cap}{reductions_note} {compare} {unlock} {year_end}{credits_note}{old_note}",
                    rate_str(a.saving_rate),
                    euros(a.room_cents)
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::salary::{TaxHousehold, TaxNotice, estimate_tax};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn est(adults: u32, taxable: Cents, reductions: Cents, credits: Cents) -> TaxEstimate {
        let n = TaxNotice {
            taxable_cents: Some(taxable),
            reductions_cents: Some(reductions).filter(|r| *r > 0),
            credits_cents: Some(credits).filter(|c| *c > 0),
            ..Default::default()
        };
        estimate_tax(
            &TaxHousehold {
                adults,
                children: 0,
                lives_alone: false,
                taxable_cents: taxable,
                effective_rate_extra_cents: 0,
            },
            Some(&n),
        )
        .unwrap()
    }

    fn exit(tmi: f64) -> ExitGuess {
        ExitGuess {
            tmi,
            years: 25.0,
            from_pension: false,
            known_date: true,
        }
    }

    fn inputs(t: &TaxEstimate, ceiling: Cents) -> PerInputs<'_> {
        PerInputs {
            tax: t,
            ceiling_cents: ceiling,
            ceiling_from_notice: true,
            paid_cents: 0,
            all_too_old: false,
            some_too_old: false,
            exit: exit(0.11),
            precaution_gap_cents: 0,
            yearly_capacity_cents: None,
            today: d("2026-12-05"),
        }
    }

    #[test]
    fn cas_a_tranche_30_interessant() {
        // Seul, 45 000 € imposables : 4 500 € versés → 1 350 € (30 %), utile jusqu'au bas de la tranche à 30 %.
        let t = est(1, 45_000_00, 0, 0);
        let mut inp = inputs(&t, 4_500_00);
        let a = evaluate(&inp);
        assert_eq!(a.verdict, Verdict::Interessant, "{a:?}");
        assert!(
            (a.saving_cents - 1_350_00).abs() <= 1_00,
            "{}",
            a.saving_cents
        );
        assert!((a.advantage - 0.227).abs() < 0.01, "{}", a.advantage);
        // Plafond plus grand : montant utile ≈ 45 000 − 29 579 = 15 421 €
        // (sortie à 16 % : la tranche à 11 % d'une personne seule est en zone de décote)
        inp.ceiling_cents = 30_000_00;
        inp.exit = exit(0.16);
        let a = evaluate(&inp);
        assert!(
            (a.useful_cents - 15_421_00).abs() <= 150_00,
            "{}",
            a.useful_cents
        );
        assert!(a.detail.contains("tranche du dessous"));
        // Capacité d'épargne : le montant s'y limite
        inp.exit = exit(0.11);
        inp.yearly_capacity_cents = Some(6_000_00);
        assert_eq!(evaluate(&inp).amount_cents, 6_000_00);
        // Précaution incomplète : pas maintenant
        inp.precaution_gap_cents = 2_000_00;
        assert_eq!(evaluate(&inp).verdict, Verdict::PasMaintenant);
    }

    #[test]
    fn cas_b_reductions_d_impot() {
        // Seul, 31 000 €, 2 000 € de réductions : l'impôt restant (≈ 404 €) borne l'économie.
        let t = est(1, 31_000_00, 2_000_00, 0);
        let a = evaluate(&inp_with(&t, 3_100_00));
        assert!(
            (a.net_tax_cents - 404_00).abs() <= 2_00,
            "{}",
            a.net_tax_cents
        );
        assert!((a.saving_room_cents - a.net_tax_cents).abs() <= 1, "{a:?}");
        // Seul le début du versement est utile (≈ 1 150 €), et il rapporte bien plus de 30 %.
        assert!(
            a.useful_cents > 900_00 && a.useful_cents < 1_400_00,
            "{}",
            a.useful_cents
        );
        assert!(a.saving_rate > 0.30);
        assert_eq!(a.verdict, Verdict::Interessant);
        // Réductions qui effacent tout l'impôt : aucune économie
        let t = est(1, 31_000_00, 3_000_00, 0);
        let a = evaluate(&inp_with(&t, 3_100_00));
        assert_eq!(a.verdict, Verdict::ImpotNul);
        assert!(a.detail.contains("réductions"));
    }

    fn inp_with(t: &TaxEstimate, ceiling: Cents) -> PerInputs<'_> {
        inputs(t, ceiling)
    }

    #[test]
    fn cas_c_credits_sans_effet_et_decote() {
        // Couple, 50 000 € : zone de décote, 3 000 € → ≈ 479 € (16 %) ; le crédit ne change rien.
        let with = est(2, 50_000_00, 0, 1_000_00);
        let without = est(2, 50_000_00, 0, 0);
        let a = evaluate(&inputs(&with, 3_000_00));
        let b = evaluate(&inputs(&without, 3_000_00));
        assert_eq!(a.saving_room_cents, b.saving_room_cents);
        assert!(
            (a.saving_room_cents - 479_00).abs() <= 3_00,
            "{}",
            a.saving_room_cents
        );
        assert_ne!(a.verdict, Verdict::Interessant);
        assert!(a.detail.contains("remboursés"));
    }

    #[test]
    fn non_imposable_et_tranche_egale() {
        let t = est(1, 14_000_00, 0, 0);
        assert_eq!(evaluate(&inputs(&t, 4_710_00)).verdict, Verdict::ImpotNul);
        // 30 % aujourd'hui et 30 % à la sortie : utile seulement si la marge dépasse 4 points → non.
        let t = est(1, 45_000_00, 0, 0);
        let mut inp = inputs(&t, 4_500_00);
        inp.exit = exit(0.30);
        assert_eq!(evaluate(&inp).verdict, Verdict::PasInteressant);
        // Plafond déjà versé, 70 ans
        inp.exit = exit(0.11);
        inp.paid_cents = 4_500_00;
        assert_eq!(evaluate(&inp).verdict, Verdict::PlafondAtteint);
        inp.all_too_old = true;
        assert_eq!(evaluate(&inp).verdict, Verdict::TropAge);
    }

    #[test]
    fn tranche_de_sortie() {
        assert_eq!(bracket_below(Some(0.41)), 0.30);
        assert_eq!(bracket_below(Some(0.11)), 0.0);
        assert_eq!(bracket_below(None), 0.11);
        let t = est(1, 45_000_00, 0, 0);
        // 1 800 € nets de pension par mois : ≈ 22 360 € imposables, tranche à 11 %
        // en zone de décote, soit 16 % réels.
        let g = guess_exit(
            Some(&t),
            &[1_800_00],
            Some(d("2050-01-01")),
            d("2026-12-05"),
        );
        assert!(g.from_pension && g.known_date);
        assert!((g.tmi - 0.16).abs() < 0.005, "{}", g.tmi);
        assert!((g.years - 23.1).abs() < 0.2);
        let g = guess_exit(Some(&t), &[], None, d("2026-12-05"));
        assert_eq!(
            (g.tmi, g.years, g.from_pension),
            (0.11, DEFAULT_HORIZON_YEARS, false)
        );
    }
}
