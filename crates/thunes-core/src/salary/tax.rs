//! Impôt sur le revenu : barème, quotient familial (avec son plafonnement),
//! décote et tranche marginale.
//!
//! Sert à chiffrer les conseils (versement PER, intéressement placé, option
//! barème des cryptos). Si l'avis d'impôt est saisi, ses chiffres font foi ;
//! sinon c'est une estimation à partir des salaires, signalée comme telle.

use crate::model::Cents;

/// Barème 2026 (revenus 2025), loi de finances pour 2026 : limites hautes des
/// tranches pour une part, en centimes, et taux. Barème, abattements de 10 %,
/// plafonnement du quotient familial et décote vérifiés le 06/12/2026 dans la
/// brochure pratique IR 2026 d'impots.gouv.fr (« Chiffres clés » et « Calcul de
/// l'impôt »). Le barème des revenus 2026 viendra de la loi de finances 2027
/// (le projet propose +2,1 % sur les tranches, pas encore voté).
pub const BRACKETS: [(Cents, f64); 5] = [
    (11_600_00, 0.0),
    (29_579_00, 0.11),
    (84_577_00, 0.30),
    (181_917_00, 0.41),
    (Cents::MAX, 0.45),
];

/// Abattement forfaitaire de 10 % pour frais professionnels, par personne et
/// sur ses seuls salaires (revenus 2025, indexé de 0,9 %).
pub const PRO_ALLOWANCE_CAP_CENTS: Cents = 14_555_00;
pub const PRO_ALLOWANCE_FLOOR_CENTS: Cents = 509_00;

/// Abattement de 10 % sur les pensions et retraites (revenus 2025, déclarés en
/// 2026) : plancher de 454 € par retraité, plafond de 4 439 € pour tout le foyer
/// fiscal. Revenus 2024 : 450 € et 4 399 €, indexés de 0,9 % comme le barème
/// (CGI art. 158-5-a ; impots.gouv.fr, page « Pensions de retraite » ; brochure
/// pratique IR 2025 pour les montants 2024 ; vérifié le 05/12/2026).
pub const PENSION_ALLOWANCE_CAP_CENTS: Cents = 4_439_00;
pub const PENSION_ALLOWANCE_FLOOR_CENTS: Cents = 454_00;

/// Plafonnement du quotient familial (revenus 2025) : avantage maximal par
/// demi-part au-delà de la base (1 part seul, 2 parts en couple), et pour la
/// part du premier enfant d'un parent isolé (case T).
pub const QF_HALF_PART_CAP_CENTS: Cents = 1_807_00;
pub const QF_SINGLE_PARENT_CAP_CENTS: Cents = 4_262_00;

/// Décote (revenus 2025) : 897 € seul, 1 483 € en couple, moins 45,25 % de l'impôt.
pub const DECOTE_SINGLE_CENTS: Cents = 897_00;
pub const DECOTE_COUPLE_CENTS: Cents = 1_483_00;
pub const DECOTE_RATE: f64 = 0.4525;

/// Revenu net imposable (après abattement de 10 %) des salaires d'une personne.
pub fn taxable_from_salaries(net_taxable_cents: Cents) -> Cents {
    if net_taxable_cents <= 0 {
        return 0;
    }
    let allowance =
        (net_taxable_cents / 10).clamp(PRO_ALLOWANCE_FLOOR_CENTS, PRO_ALLOWANCE_CAP_CENTS);
    (net_taxable_cents - allowance).max(0)
}

/// Revenu net imposable des pensions du foyer, après l'abattement de 10 % :
/// plancher par retraité, plafond commun à tout le foyer fiscal.
pub fn taxable_from_pensions(pensions_cents: &[Cents]) -> Cents {
    let total: Cents = pensions_cents.iter().map(|p| (*p).max(0)).sum();
    let allowance: Cents = pensions_cents
        .iter()
        .filter(|p| **p > 0)
        .map(|p| (p / 10).max(PENSION_ALLOWANCE_FLOOR_CENTS.min(*p)))
        .sum::<Cents>()
        .min(PENSION_ALLOWANCE_CAP_CENTS);
    (total - allowance).max(0)
}

/// Impôt du barème pour un nombre de parts, sans plafonnement ni décote, et
/// taux de la tranche atteinte.
fn gross(taxable_cents: Cents, parts: f64) -> (f64, f64) {
    let parts = parts.max(1.0);
    let per_part = taxable_cents.max(0) as f64 / parts;
    let mut tax = 0.0;
    let mut lower = 0.0;
    let mut marginal = 0.0;
    for (upper, rate) in BRACKETS {
        let upper = upper as f64;
        if per_part > lower {
            tax += (per_part.min(upper) - lower) * rate;
            marginal = rate;
        }
        lower = upper;
    }
    (tax * parts, marginal)
}

/// Foyer fiscal : nombre de parts, couple imposé ensemble, parent isolé (case T).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Household {
    pub parts: f64,
    pub couple: bool,
    pub single_parent: bool,
}

impl Household {
    pub fn base_parts(&self) -> f64 {
        if self.couple { 2.0 } else { 1.0 }
    }

    /// Avantage maximal du quotient familial pour les demi-parts au-delà de la base.
    pub fn qf_cap(&self) -> f64 {
        let halves = ((self.parts - self.base_parts()) * 2.0).round().max(0.0);
        if self.single_parent && halves >= 2.0 {
            QF_SINGLE_PARENT_CAP_CENTS as f64 + (halves - 2.0) * QF_HALF_PART_CAP_CENTS as f64
        } else {
            halves * QF_HALF_PART_CAP_CENTS as f64
        }
    }
}

/// Résultat du calcul de l'impôt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Computed {
    /// Impôt après plafonnement et décote.
    pub tax_cents: Cents,
    /// Taux de la tranche atteinte (0, 11, 30, 41 ou 45 %).
    pub bracket_rate: f64,
    pub qf_capped: bool,
    pub decote_cents: Cents,
}

/// Impôt sur le revenu : barème, plafonnement du quotient familial, décote.
pub fn compute(taxable_cents: Cents, h: Household) -> Computed {
    compute_effective(taxable_cents, 0, h)
}

/// Impôt avec des revenus retenus pour le seul taux effectif (CGI art. 197 C,
/// revenu micro soumis au versement libératoire) : l'impôt du barème est
/// calculé sur R + X, puis seule la part R / (R + X) est due ; la décote
/// s'applique ensuite. La tranche est celle atteinte par R + X.
pub fn compute_effective(taxable_cents: Cents, extra_cents: Cents, h: Household) -> Computed {
    let extra = extra_cents.max(0);
    let total = taxable_cents.max(0) + extra;
    let base = h.base_parts().min(h.parts.max(1.0));
    let (t_all, r_all) = gross(total, h.parts);
    let (t_base, r_base) = gross(total, base);
    let cap = h.qf_cap();
    let (mut tax, bracket_rate, qf_capped) = if t_base - t_all > cap {
        (t_base - cap, r_base, true)
    } else {
        (t_all, r_all, false)
    };
    if extra > 0 {
        tax = if total > 0 {
            tax * taxable_cents.max(0) as f64 / total as f64
        } else {
            0.0
        };
    }
    let limit = if h.couple {
        DECOTE_COUPLE_CENTS
    } else {
        DECOTE_SINGLE_CENTS
    } as f64;
    let mut decote = 0.0;
    if tax > 0.0 && tax < limit / DECOTE_RATE {
        decote = (limit - DECOTE_RATE * tax).min(tax);
        tax -= decote;
    }
    Computed {
        tax_cents: tax.round() as Cents,
        bracket_rate,
        qf_capped,
        decote_cents: decote.round() as Cents,
    }
}

/// Taux marginal réel : impôt en plus pour 1 000 € de revenu en plus. Seul
/// indicateur juste dans la zone de décote (≈ 16 %) ou de plafonnement.
pub fn effective_marginal(taxable_cents: Cents, h: Household) -> f64 {
    effective_marginal_with(taxable_cents, 0, h)
}

/// Taux marginal réel, avec des revenus retenus pour le taux effectif.
pub fn effective_marginal_with(taxable_cents: Cents, extra_cents: Cents, h: Household) -> f64 {
    let a = compute_effective(taxable_cents, extra_cents, h).tax_cents;
    let b = compute_effective(taxable_cents + 1_000_00, extra_cents, h).tax_cents;
    ((b - a) as f64 / 1_000_00.0).max(0.0)
}

/// Impôt évité par une déduction (versement PER…), calculé tranche par tranche.
pub fn saving_from_deduction(taxable_cents: Cents, deduction_cents: Cents, h: Household) -> Cents {
    saving_from_deduction_with(taxable_cents, 0, deduction_cents, h)
}

/// Impôt évité par une déduction, avec des revenus retenus pour le taux effectif.
pub fn saving_from_deduction_with(
    taxable_cents: Cents,
    extra_cents: Cents,
    deduction_cents: Cents,
    h: Household,
) -> Cents {
    let d = deduction_cents.clamp(0, taxable_cents.max(0));
    compute_effective(taxable_cents, extra_cents, h).tax_cents
        - compute_effective(taxable_cents - d, extra_cents, h).tax_cents
}

/// Impôt brut (après plafonnement et décote) et tranche, pour une personne seule
/// ou un foyer dont on ne connaît que les parts.
pub fn income_tax(taxable_cents: Cents, parts: f64) -> (Cents, f64) {
    let h = Household {
        parts,
        couple: parts >= 2.0,
        single_parent: false,
    };
    let r = compute(taxable_cents, h);
    (r.tax_cents, r.bracket_rate)
}

/// Nombre de parts : 1 par adulte imposé ensemble, + 0,5 pour chacun des deux
/// premiers enfants, + 1 à partir du troisième ; + 0,5 pour un parent qui vit
/// seul (case T, pas en concubinage).
pub fn parts(adults: u32, children: u32, lives_alone: bool) -> f64 {
    let adults = adults.clamp(1, 2) as f64;
    let kids = match children {
        0 => 0.0,
        1 => 0.5,
        2 => 1.0,
        n => 1.0 + (n - 2) as f64,
    };
    let single_parent = if adults == 1.0 && children > 0 && lives_alone {
        0.5
    } else {
        0.0
    };
    adults + kids + single_parent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(parts: f64, couple: bool, single_parent: bool) -> Household {
        Household {
            parts,
            couple,
            single_parent,
        }
    }

    #[test]
    fn bareme_2026() {
        // 30 000 € pour une part : (29 579 − 11 600) × 11 % + 421 × 30 %, au-dessus de la décote
        let r = compute(30_000_00, h(1.0, false, false));
        assert_eq!(r.bracket_rate, 0.30);
        assert_eq!(
            r.tax_cents,
            ((17_979.0 * 0.11 + 421.0 * 0.30) * 100.0_f64).round() as Cents
        );
        assert_eq!(compute(10_000_00, h(1.0, false, false)).tax_cents, 0);
        assert_eq!(compute(200_000_00, h(1.0, false, false)).bracket_rate, 0.45);
    }

    #[test]
    fn plafonnement_du_quotient_familial() {
        // Couple, 2 enfants, 80 000 € : 2 parts → 10 208 €, plafonné à 10 208 − 2 × 1 807
        let r = compute(80_000_00, h(3.0, true, false));
        assert!(r.qf_capped);
        assert_eq!(r.bracket_rate, 0.30);
        assert!((r.tax_cents - 6_594_00).abs() < 2_00, "{}", r.tax_cents);
        assert!((effective_marginal(80_000_00, h(3.0, true, false)) - 0.30).abs() < 0.001);
        // Parent isolé, 1 enfant, 60 000 € : 11 104 − 4 262
        let r = compute(60_000_00, h(2.0, false, true));
        assert!(r.qf_capped);
        assert!((r.tax_cents - 6_842_00).abs() < 2_00, "{}", r.tax_cents);
        // Couple, 2 enfants, 60 000 € : 20 000 €/part, pas de plafonnement
        assert!(!compute(60_000_00, h(3.0, true, false)).qf_capped);
    }

    #[test]
    fn decote() {
        // 15 000 € seul : 374 € de barème, décote 897 − 45,25 % × 374 = 728 → 0
        assert_eq!(compute(15_000_00, h(1.0, false, false)).tax_cents, 0);
        // 20 000 € seul : 924 €, décote 897 − 418 = 479 → 445 €
        let r = compute(20_000_00, h(1.0, false, false));
        assert!((r.tax_cents - 445_00).abs() < 1_00, "{}", r.tax_cents);
        // Dans la zone de décote, 11 % devient environ 16 %
        assert!((effective_marginal(20_000_00, h(1.0, false, false)) - 0.16).abs() < 0.005);
    }

    #[test]
    fn gain_per_tranche_par_tranche() {
        // 31 000 € seul, 3 100 € versés : 1 421 × 30 % + 1 679 × 11 % ≈ 611 €,
        // plus 86 € de décote retrouvée à 27 900 € : 697 €, pas 3 100 × 30 % = 930 €
        let g = saving_from_deduction(31_000_00, 3_100_00, h(1.0, false, false));
        assert!((g - 697_00).abs() < 2_00, "{g}");
        // Sans décote (60 000 €, une part) : 3 100 × 30 %
        assert!(
            (saving_from_deduction(60_000_00, 3_100_00, h(1.0, false, false)) - 930_00).abs()
                < 1_00
        );
    }

    #[test]
    fn quotient_familial() {
        assert_eq!(parts(2, 0, false), 2.0);
        assert_eq!(parts(2, 2, false), 3.0);
        assert_eq!(parts(2, 3, false), 4.0);
        assert_eq!(parts(1, 1, true), 2.0);
        // Concubin avec un enfant : pas de case T
        assert_eq!(parts(1, 1, false), 1.5);
        assert_eq!(parts(1, 0, true), 1.0);
    }

    #[test]
    fn taux_effectif_du_versement_liberatoire() {
        // Couple, 50 000 € au barème et 26 400 € de micro BNC au libératoire :
        // impôt sur 76 400 € ≈ 9 128 €, taux moyen 11,95 %, appliqué à 50 000 € ≈ 5 974 €
        let r = compute_effective(50_000_00, 26_400_00, h(2.0, true, false));
        assert!((r.tax_cents - 5_974_00).abs() < 3_00, "{}", r.tax_cents);
        assert_eq!(r.bracket_rate, 0.30);
        // Sans le libératoire : 2 948 € − 149 € de décote, tranche à 11 %
        let seul = compute(50_000_00, h(2.0, true, false));
        assert_eq!(seul.bracket_rate, 0.11);
        assert!(
            (seul.tax_cents - 2_799_00).abs() < 3_00,
            "{}",
            seul.tax_cents
        );
        assert_eq!(
            compute_effective(0, 26_400_00, h(2.0, true, false)).tax_cents,
            0
        );
    }

    #[test]
    fn abattement_des_pensions() {
        // Couple de retraités, 66 000 € de pensions : abattement plafonné pour le foyer
        assert_eq!(
            taxable_from_pensions(&[33_000_00, 33_000_00]),
            66_000_00 - PENSION_ALLOWANCE_CAP_CENTS
        );
        // Petite pension : 10 %, avec un plancher par retraité
        assert_eq!(taxable_from_pensions(&[20_000_00]), 18_000_00);
        assert_eq!(
            taxable_from_pensions(&[3_000_00]),
            3_000_00 - PENSION_ALLOWANCE_FLOOR_CENTS
        );
        assert_eq!(taxable_from_pensions(&[300_00]), 0);
        assert_eq!(taxable_from_pensions(&[]), 0);
    }

    #[test]
    fn abattement_dix_pour_cent() {
        assert_eq!(taxable_from_salaries(40_000_00), 36_000_00);
        assert_eq!(
            taxable_from_salaries(200_000_00),
            200_000_00 - PRO_ALLOWANCE_CAP_CENTS
        );
        assert_eq!(
            taxable_from_salaries(3_000_00),
            3_000_00 - PRO_ALLOWANCE_FLOOR_CENTS
        );
    }
}
