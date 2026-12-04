//! Impôt sur le revenu : barème, quotient familial et tranche marginale.
//!
//! Sert à chiffrer les conseils (versement PER, intéressement placé) : c'est une
//! estimation à partir des seuls salaires, signalée comme telle à l'écran.

use crate::model::Cents;

/// Barème 2026 (revenus 2025), loi de finances pour 2026 : limites hautes des
/// tranches pour une part, en centimes, et taux.
pub const BRACKETS: [(Cents, f64); 5] = [
    (11_600_00, 0.0),
    (29_579_00, 0.11),
    (84_577_00, 0.30),
    (181_917_00, 0.41),
    (Cents::MAX, 0.45),
];

/// Abattement forfaitaire de 10 % pour frais professionnels : plafond (revenus 2025).
pub const PRO_ALLOWANCE_CAP_CENTS: Cents = 14_426_00;
pub const PRO_ALLOWANCE_FLOOR_CENTS: Cents = 504_00;

/// Revenu net imposable (après abattement de 10 %) à partir des salaires nets imposables.
pub fn taxable_from_salaries(net_taxable_cents: Cents) -> Cents {
    if net_taxable_cents <= 0 {
        return 0;
    }
    let allowance = (net_taxable_cents / 10).clamp(PRO_ALLOWANCE_FLOOR_CENTS, PRO_ALLOWANCE_CAP_CENTS);
    (net_taxable_cents - allowance).max(0)
}

/// Impôt brut (avant décote et réductions) et tranche marginale.
pub fn income_tax(taxable_cents: Cents, parts: f64) -> (Cents, f64) {
    let parts = parts.max(1.0);
    let per_part = taxable_cents as f64 / parts;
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
    ((tax * parts).round() as Cents, marginal)
}

/// Nombre de parts : 1 par adulte imposé ensemble, + 0,5 pour chacun des deux
/// premiers enfants, + 1 à partir du troisième ; + 0,5 pour un parent isolé.
pub fn parts(adults: u32, children: u32) -> f64 {
    let adults = adults.clamp(1, 2) as f64;
    let kids = match children {
        0 => 0.0,
        1 => 0.5,
        2 => 1.0,
        n => 1.0 + (n - 2) as f64,
    };
    let single_parent = if adults == 1.0 && children > 0 { 0.5 } else { 0.0 };
    adults + kids + single_parent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bareme_2026() {
        // 30 000 € pour une part : (29 579 − 11 600) × 11 % + (30 000 − 29 579) × 30 %
        let (tax, tmi) = income_tax(30_000_00, 1.0);
        assert_eq!(tmi, 0.30);
        assert_eq!(tax, ((29_579.0 - 11_600.0) * 0.11 * 100.0 + 421.0 * 0.30 * 100.0_f64).round() as Cents);
        // Un couple avec 60 000 € reste dans la tranche à 30 %, à 11 % avec deux enfants ? Non : 20 000 €/part.
        assert_eq!(income_tax(60_000_00, 3.0).1, 0.11);
        assert_eq!(income_tax(10_000_00, 1.0), (0, 0.0));
        assert_eq!(income_tax(200_000_00, 1.0).1, 0.45);
    }

    #[test]
    fn quotient_familial() {
        assert_eq!(parts(2, 0), 2.0);
        assert_eq!(parts(2, 2), 3.0);
        assert_eq!(parts(2, 3), 4.0);
        assert_eq!(parts(1, 1), 2.0);
        assert_eq!(parts(1, 0), 1.0);
    }

    #[test]
    fn abattement_dix_pour_cent() {
        assert_eq!(taxable_from_salaries(40_000_00), 36_000_00);
        assert_eq!(taxable_from_salaries(200_000_00), 200_000_00 - PRO_ALLOWANCE_CAP_CENTS);
        assert_eq!(taxable_from_salaries(3_000_00), 3_000_00 - PRO_ALLOWANCE_FLOOR_CENTS);
    }
}
