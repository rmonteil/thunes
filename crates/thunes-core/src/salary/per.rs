//! Value of a PER contribution: the single source of advice.
//!
//! The savings plan, the year-end reminder, the "À faire" (to-do) inbox and the
//! "Mon impôt" page all read this verdict. It relies on an actual computation:
//!
//! - **Tax saving** = household net tax before the contribution minus net tax
//!   after, bracket by bracket (décote and quotient familial included).
//!   Net tax subtracts tax **reductions** (donations, rental investment…:
//!   non-refundable, the part exceeding the tax is lost) and is not collected
//!   below **€61** (CGI art. 1657-1 bis). Tax **credits** (home help,
//!   childcare) are refunded anyway: they don't change the saving.
//! - **Useful amount**: we contribute in €100 steps as long as each step saves
//!   clearly more (≥ 4 points) than the bracket assumed at exit.
//!   Beyond that, the deduction only defers the tax.
//! - **Comparison at equal effort**: the PER (contribution V, tax avoided S) is
//!   compared with a PEA and an assurance vie funded with V − S, same return,
//!   until retirement. Exit taxation: `projection::exit_tax_cents`
//!   (deducted contributions taxed at the exit bracket, gains at the PFU).
//! - **Prerequisites**: complete emergency fund and savings capacity,
//!   since the money is locked until retirement.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use super::{TaxEstimate, euros, tax};
use crate::model::{AccountKind, Cents};
use crate::projection::{Exit, exit_tax_cents};

/// Tax not collected below this amount (before tax credits).
pub const RECOVERY_THRESHOLD_CENTS: Cents = 61_00;
/// Assumed annual return, the same for the PER, the PEA and the assurance vie:
/// only taxation tells them apart in the comparison.
pub const ASSUMED_RETURN: f64 = 0.04;
/// Horizon used when the retirement date is unknown.
pub const DEFAULT_HORIZON_YEARS: f64 = 20.0;
/// Step for computing the useful amount.
const STEP_CENTS: Cents = 100_00;
/// A contribution step is useful if it saves at least the exit bracket
/// + 4 points (otherwise, the deduction only defers the tax).
const USEFUL_MARGIN: f64 = 0.04;
/// Verdict thresholds: advantage over the best alternative and saving rate.
const GOOD_ADVANTAGE: f64 = 0.10;
const GOOD_RATE: f64 = 0.20;
/// Taxable pension ≈ net pension × 1.035 (deductible CSG 5.9%, non-deductible
/// CSG, CRDS and CASA 3.2%: full rate).
pub const PENSION_TAXABLE_PER_NET: f64 = 1.035;

/// What a PER contribution is worth for this household.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Net saving clearly better than a PEA or an assurance vie.
    #[serde(rename = "interessant")]
    Worthwhile,
    /// Possible, but the advantage is too small to lock the money away.
    #[serde(rename = "neutre")]
    Neutral,
    /// The deduction saves barely more (or less) than the tax at exit.
    #[serde(rename = "pas_interessant")]
    NotWorthwhile,
    /// Worthwhile, but emergency fund first (or no savings possible).
    #[serde(rename = "pas_maintenant")]
    NotNow,
    /// No tax to reduce: not taxable, or tax wiped out by reductions.
    #[serde(rename = "impot_nul")]
    NoTax,
    /// The year's ceiling already used.
    #[serde(rename = "plafond_atteint")]
    CeilingReached,
    /// Contributions made from age 70: no longer deductible (LF 2026).
    #[serde(rename = "trop_age")]
    TooOld,
}

/// Bracket assumed at PER exit and lock-up horizon.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExitGuess {
    /// Actual tax rate on withdrawn euros (progressive scale, décote included).
    pub tmi: f64,
    /// Years until retirement (the household's first).
    pub years: f64,
    /// true if the bracket comes from estimated pensions (Retraite screen).
    pub from_pension: bool,
    /// true if the horizon comes from a known retirement date.
    pub known_date: bool,
}

/// Exit bracket when pensions are unknown: the one just below the current
/// bracket (income drops in retirement), 11% otherwise.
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

/// Exit bracket and horizon, from the estimated monthly net pensions of the
/// household's adults and their first retirement. Without a known pension,
/// the bracket just below the current one.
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
            // The exit lies ahead: latest known rules, not those of an older
            // notice (pension allowance capped at €1,000 from 2026 income, F415).
            let year = t.income_year.max(crate::rules::latest_income_year());
            // In retirement, children are usually no longer dependent: base parts.
            let h = tax::Household {
                parts: t.household().base_parts() + t.extra.map_or(0.0, |(_, n)| n / 2.0),
                couple: t.couple,
                single_parent: false,
                year,
                extra: t.extra,
            };
            let taxable = tax::taxable_from_pensions(&pensions, year);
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

/// What the engine needs to know besides the household's tax.
pub struct PerInputs<'a> {
    pub tax: &'a TaxEstimate,
    /// The year's ceiling (tax notice including carry-overs, or estimated).
    pub ceiling_cents: Cents,
    pub ceiling_from_notice: bool,
    /// Part of an estimated ceiling left unused on the last notice.
    pub carried_cents: Cents,
    /// Already contributed this year to the household's PERs.
    pub paid_cents: Cents,
    /// All adults are 70 or older.
    pub all_too_old: bool,
    /// Only some adults are 70 or older.
    pub some_too_old: bool,
    pub exit: ExitGuess,
    /// Emergency fund shortfall (> 0: incomplete).
    pub precaution_gap_cents: Cents,
    /// What the household can save over a year, if known.
    pub yearly_capacity_cents: Option<Cents>,
    pub today: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PerAdvice {
    pub verdict: Verdict,
    /// Title and explanation, ready to display (savings plan, Mon impôt).
    pub title: String,
    pub detail: String,
    pub ceiling_cents: Cents,
    pub ceiling_from_notice: bool,
    pub paid_cents: Cents,
    /// Remaining deductible this year.
    pub room_cents: Cents,
    /// Progressive-scale tax (after décote), then after reductions and the €61 threshold.
    pub gross_tax_cents: Cents,
    pub net_tax_cents: Cents,
    pub reductions_cents: Cents,
    pub credits_cents: Cents,
    /// Contribution beyond which the deduction saves almost nothing.
    pub useful_cents: Cents,
    /// Suggested amount (or examined, if the PER is not recommended).
    pub amount_cents: Cents,
    /// Tax avoided for this amount, and its share of the contribution.
    pub saving_cents: Cents,
    pub saving_rate: f64,
    /// Tax avoided if the whole remaining ceiling were contributed.
    pub saving_room_cents: Cents,
    pub exit: ExitGuess,
    /// Actual effort: contribution minus tax avoided.
    pub effort_cents: Cents,
    /// After-tax value at retirement, for this effort, of each option.
    pub per_net_cents: Cents,
    pub pea_net_cents: Cents,
    pub av_net_cents: Cents,
    /// PER ÷ best alternative − 1.
    pub advantage: f64,
    /// "PEA" or "assurance vie".
    pub best_alternative: &'static str,
}

impl PerAdvice {
    /// To be presented as an action to take (reminders, year end).
    pub fn worth_it(&self) -> bool {
        self.verdict == Verdict::Worthwhile
    }
}

/// Tax avoided by a deduction, on the tax actually due.
fn saving(t: &TaxEstimate, d: Cents) -> Cents {
    t.saving(d)
}

/// After-tax value, at exit, of each option for a contribution V.
struct Compared {
    effort: f64,
    per: f64,
    pea: f64,
    life_insurance: f64,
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
                    // Taken out in instalments: every euro at the exit bracket.
                    ..Default::default()
                },
            )
    };
    Compared {
        effort,
        per: net(AccountKind::Per, v, true),
        pea: net(AccountKind::Pea, effort, false),
        life_insurance: net(AccountKind::LifeInsurance, effort, false),
    }
}

/// Largest contribution (in €100 steps, not exceeding `room`) of which each
/// step saves at least the exit bracket + 4 points.
fn useful_amount(t: &TaxEstimate, room: Cents, exit_rate: f64) -> Cents {
    let mut done = 0;
    let mut prev = 0;
    while done < room {
        let next = (done + STEP_CENTS).min(room);
        let s = saving(t, next);
        let rate = (s - prev) as f64 / (next - done) as f64;
        if rate < exit_rate + USEFUL_MARGIN {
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

/// PER verdict and figures for this household.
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
        // Nothing useful (or no savings possible): quantify a modest
        // contribution to show what it would save.
        amount = if useful > 0 {
            useful.min(1_000_00)
        } else {
            room.min(1_000_00)
        };
    }
    let s = saving(t, amount);
    let s_room = saving(t, room);
    let cmp = compare(amount, s, &inp.exit, t.couple);
    let (best, best_name) = if cmp.life_insurance > cmp.pea {
        (cmp.life_insurance, "assurance vie")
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
        Verdict::TooOld
    } else if room == 0 {
        Verdict::CeilingReached
    } else if s_room == 0 {
        Verdict::NoTax
    } else if useful == 0 || advantage < 0.0 {
        Verdict::NotWorthwhile
    } else if advantage < GOOD_ADVANTAGE || rate < GOOD_RATE {
        Verdict::Neutral
    } else if inp.precaution_gap_cents > 0 || capacity == Some(0) {
        // Worthwhile, but the money would be locked: emergency fund first.
        Verdict::NotNow
    } else {
        Verdict::Worthwhile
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
        av_net_cents: cmp.life_insurance.round() as Cents,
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
        "d'après ton avis d'impôt, reports compris".to_string()
    } else if inp.carried_cents > 0 {
        format!(
            "estimé d'après tes revenus, avec {} restants de ton dernier avis, dont la part la plus ancienne a pu expirer (ton prochain avis donnera le montant exact)",
            euros(inp.carried_cents)
        )
    } else {
        "estimé d'après tes revenus, hors reports".to_string()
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
    let carry = "Ce qui reste de ton plafond se reporte sur les années suivantes (3 ans pour les plafonds 2025 et 2026, 5 ans à partir de 2027) : ton avis d'impôt indique ce qui expire en premier.";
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
        " Si tu as des réductions d'impôt (dons, investissement locatif…), indique-les avec ton avis d'impôt : elles peuvent rendre le PER inutile.".to_string()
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
        Verdict::TooOld => (
            "PER : versements plus déductibles après 70 ans".into(),
            "Depuis 2026, les versements faits à partir de 70 ans ne réduisent plus l'impôt (seuls leurs gains sont imposés à la sortie). Pour transmettre, l'assurance vie suit ses propres règles.".into(),
        ),
        Verdict::CeilingReached => (
            "PER : plafond de l'année atteint".into(),
            format!("Tu as déjà versé {} cette année, pour un plafond {ceiling_src} de {} : un versement de plus ne serait pas déductible.{old_note}", euros(a.paid_cents), euros(a.ceiling_cents)),
        ),
        Verdict::NoTax => {
            let why = if a.gross_tax_cents == 0 {
                "Tu ne paies pas d'impôt sur le revenu : une déduction ne te ferait rien gagner.".to_string()
            } else if a.reductions_cents > 0 && a.gross_tax_cents <= a.reductions_cents {
                format!("Ton impôt ({}) est déjà effacé par tes réductions d'impôt ({}) : une déduction ne te ferait rien gagner.", euros(a.gross_tax_cents), euros(a.reductions_cents))
            } else {
                "Ton impôt est sous le seuil de 61 €, qui n'est pas réclamé : une déduction ne te ferait rien gagner.".to_string()
            };
            (
                "PER : aucune économie d'impôt pour toi".into(),
                format!("{why} Les sommes versées seraient en plus imposées à la sortie. Un PEA ou une assurance vie ne bloque pas l'argent jusqu'à la retraite.{credits_note} {carry}"),
            )
        }
        Verdict::NotWorthwhile => (
            "PER : pas d'avantage dans ton cas aujourd'hui".into(),
            format!(
                "Verser {} ne ferait baisser ton impôt que de {} ({}), à peine plus que l'impôt payé à la sortie.{reductions_note} {compare} Un {} fait aussi bien sans bloquer l'argent.{credits_note} {carry}",
                euros(a.amount_cents),
                euros(a.saving_cents),
                rate_str(a.saving_rate),
                a.best_alternative
            ),
        ),
        Verdict::NotNow => {
            let first = if inp.precaution_gap_cents > 0 {
                format!("ton épargne de précaution n'est pas encore complète ({} manquants)", euros(inp.precaution_gap_cents))
            } else {
                "ton budget ne laisse pas d'épargne aujourd'hui".to_string()
            };
            (
                format!("PER, plus tard : environ {} d'impôt en moins pour {}", euros(a.saving_cents), euros(a.amount_cents)),
                format!("Le calcul est favorable, mais l'argent y est bloqué jusqu'à la retraite et {first}.{reductions_note} {compare}{credits_note}{old_note}"),
            )
        }
        Verdict::Neutral => (
            "PER : possible, mais pas prioritaire".into(),
            format!(
                "Verser {} ferait environ {} d'impôt en moins ({}).{reductions_note} {compare} L'écart est trop faible pour bloquer l'argent jusqu'à la retraite : le {} reste plus souple. Si tu n'as pas besoin de cet argent avant, c'est possible.{credits_note} {carry}{old_note}",
                euros(a.amount_cents),
                euros(a.saving_cents),
                rate_str(a.saving_rate),
                a.best_alternative
            ),
        ),
        Verdict::Worthwhile => {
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
                format!("PER : {} versés feraient environ {} d'impôt en moins", euros(a.amount_cents), euros(a.saving_cents)),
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
                income_year: 2025,
                adults,
                children: 0,
                lives_alone: false,
                taxable_cents: taxable,
                widowed: false,
                effective_rate_extra_cents: 0,
            },
            Some(&n),
        )
        .unwrap()
    }

    fn exit(rate: f64) -> ExitGuess {
        ExitGuess {
            tmi: rate,
            years: 25.0,
            from_pension: false,
            known_date: true,
        }
    }

    fn inputs(t: &TaxEstimate, ceiling: Cents) -> PerInputs<'_> {
        PerInputs {
            carried_cents: 0,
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
    fn case_a_30_percent_bracket_worthwhile() {
        // Single, €45,000 taxable: €4,500 contributed → €1,350 (30%), useful down to the bottom of the 30% bracket.
        let t = est(1, 45_000_00, 0, 0);
        let mut inp = inputs(&t, 4_500_00);
        let a = evaluate(&inp);
        assert_eq!(a.verdict, Verdict::Worthwhile, "{a:?}");
        assert!(
            (a.saving_cents - 1_350_00).abs() <= 1_00,
            "{}",
            a.saving_cents
        );
        assert!((a.advantage - 0.227).abs() < 0.01, "{}", a.advantage);
        // Larger ceiling: useful amount ≈ 45,000 − 29,579 = €15,421
        // (exit at 16%: a single person's 11% bracket is in the décote zone)
        inp.ceiling_cents = 30_000_00;
        inp.exit = exit(0.16);
        let a = evaluate(&inp);
        assert!(
            (a.useful_cents - 15_421_00).abs() <= 150_00,
            "{}",
            a.useful_cents
        );
        assert!(a.detail.contains("tranche du dessous"));
        // Savings capacity: the amount is capped by it
        inp.exit = exit(0.11);
        inp.yearly_capacity_cents = Some(6_000_00);
        assert_eq!(evaluate(&inp).amount_cents, 6_000_00);
        // Incomplete emergency fund: not now
        inp.precaution_gap_cents = 2_000_00;
        assert_eq!(evaluate(&inp).verdict, Verdict::NotNow);
    }

    #[test]
    fn case_b_tax_reductions() {
        // Single, €31,000, €2,000 of reductions: the remaining tax (≈ €404) caps the saving.
        let t = est(1, 31_000_00, 2_000_00, 0);
        let a = evaluate(&inp_with(&t, 3_100_00));
        assert!(
            (a.net_tax_cents - 404_00).abs() <= 2_00,
            "{}",
            a.net_tax_cents
        );
        assert!((a.saving_room_cents - a.net_tax_cents).abs() <= 1, "{a:?}");
        // Only the start of the contribution is useful (≈ €1,150), and it saves well over 30%.
        assert!(
            a.useful_cents > 900_00 && a.useful_cents < 1_400_00,
            "{}",
            a.useful_cents
        );
        assert!(a.saving_rate > 0.30);
        assert_eq!(a.verdict, Verdict::Worthwhile);
        // Reductions wiping out all the tax: no saving
        let t = est(1, 31_000_00, 3_000_00, 0);
        let a = evaluate(&inp_with(&t, 3_100_00));
        assert_eq!(a.verdict, Verdict::NoTax);
        assert!(a.detail.contains("réductions"));
    }

    fn inp_with(t: &TaxEstimate, ceiling: Cents) -> PerInputs<'_> {
        inputs(t, ceiling)
    }

    #[test]
    fn case_c_credits_without_effect_and_decote() {
        // Couple, €50,000: décote zone, €3,000 → ≈ €479 (16%); the credit changes nothing.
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
        assert_ne!(a.verdict, Verdict::Worthwhile);
        assert!(a.detail.contains("remboursés"));
    }

    #[test]
    fn non_taxable_and_equal_bracket() {
        let t = est(1, 14_000_00, 0, 0);
        assert_eq!(evaluate(&inputs(&t, 4_710_00)).verdict, Verdict::NoTax);
        // 30% today and 30% at exit: useful only if the margin exceeds 4 points → no.
        let t = est(1, 45_000_00, 0, 0);
        let mut inp = inputs(&t, 4_500_00);
        inp.exit = exit(0.30);
        assert_eq!(evaluate(&inp).verdict, Verdict::NotWorthwhile);
        // Ceiling already contributed, age 70
        inp.exit = exit(0.11);
        inp.paid_cents = 4_500_00;
        assert_eq!(evaluate(&inp).verdict, Verdict::CeilingReached);
        inp.all_too_old = true;
        assert_eq!(evaluate(&inp).verdict, Verdict::TooOld);
    }

    #[test]
    fn exit_bracket() {
        assert_eq!(bracket_below(Some(0.41)), 0.30);
        assert_eq!(bracket_below(Some(0.11)), 0.0);
        assert_eq!(bracket_below(None), 0.11);
        let t = est(1, 45_000_00, 0, 0);
        // €1,800 net pension per month: ≈ €22,360 taxable, 11% bracket
        // in the décote zone, i.e. 16% actual.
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
        // A notice on 2025 income, but the exit follows the latest rules: €2,600
        // net per month is €32,292 taxable, less the €1,000 allowance of 2026
        // income (F415) = €31,292, above €30,230: 30 %. With the former cap it
        // would be €29,063, in the 11 % bracket.
        assert_eq!(t.income_year, 2025);
        let g = guess_exit(Some(&t), &[2_600_00], None, d("2026-12-05"));
        assert!((g.tmi - 0.30).abs() < 0.005, "{}", g.tmi);
    }
}
