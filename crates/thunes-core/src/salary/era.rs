//! Payslip rules by era.
//!
//! A 2012 payslip doesn't read like a 2026 one: no withholding tax
//! (prélèvement à la source) before 2019 (so neither "net avant impôt" nor tax
//! withheld), optional company health insurance before 2016, employee
//! unemployment and health contributions until 2018… This module is the single
//! source of these dates: checks, PDF parsing and the form use it so as not to
//! ask for an amount that didn't exist.
//!
//! Sources: 2017 finance act (withholding tax from 1 January 2019),
//! loi 2013-504 (ANI, mandatory supplementary health insurance from 1 January 2016),
//! 2014 finance act (employer share of health insurance taxable from 2013
//! income), décret 2016-190 (clarified payslip: 2017 from 300 employees,
//! 2018 for all), 2018 social security financing act (CSG
//! +1.7 points, employee health and unemployment contributions removed in January
//! and October 2018), loi TEPA (overtime exempt from October 2007
//! to August 2012), loi 2018-1213 (exemption restored in January 2019, €5,000
//! per year, €7,500 since 2022), décret 2022-1388 (montant net social from
//! 1 July 2023; employer share of supplementary health and provident cover
//! included from 1 January 2027), simplified payslip postponed to 1 January
//! 2028 (arrêté of 17 December 2026, entreprendre.service-public.gouv.fr A19192).

use serde::Serialize;

/// First month of each rule ("YYYY-MM").
pub const PAS_FROM: &str = "2019-01";
pub const HEALTH_MANDATORY_FROM: &str = "2016-01";
pub const EMPLOYER_HEALTH_TAXABLE_FROM: &str = "2013-01";
pub const CLARIFIED_FROM: &str = "2018-01";
pub const NET_SOCIAL_FROM: &str = "2023-07";
pub const SIMPLIFIED_FROM: &str = "2028-01";

/// A regulatory landmark useful for reading this payslip.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EraFact {
    pub title: String,
    pub text: String,
}

/// What appears (or not) on a payslip for the given month.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PayslipEra {
    pub month: String,
    /// Income tax withheld at source (since January 2019). Before that,
    /// tax was paid separately: neither tax nor "net avant impôt" on the payslip.
    pub withholding: bool,
    /// Mandatory company supplementary health insurance (since January 2016).
    pub health_mandatory: bool,
    /// Employer share of health insurance added to taxable net (since 2013).
    pub employer_health_taxable: bool,
    /// Clarified layout (2017 in large companies, 2018 for all).
    pub clarified: bool,
    /// "Montant net social" printed (since July 2023).
    pub net_social: bool,
    /// Overtime exempt from tax that month.
    pub overtime_exempt: bool,
    /// Labels to display for this month.
    pub net_paid_label: String,
    /// Landmarks to know to read this payslip, most useful first.
    pub facts: Vec<EraFact>,
}

fn fact(title: &str, text: &str) -> EraFact {
    EraFact {
        title: title.into(),
        text: text.into(),
    }
}

/// Does withholding tax apply to this month? An unreadable month
/// is treated as recent (current rules).
pub fn withholding(month: &str) -> bool {
    month.len() < 7 || month >= PAS_FROM
}

/// Payslip rules for a "YYYY-MM" month.
pub fn of(month: &str) -> PayslipEra {
    let m = if month.len() >= 7 {
        &month[..7]
    } else {
        "9999-12"
    };
    let withholding = m >= PAS_FROM;
    let health_mandatory = m >= HEALTH_MANDATORY_FROM;
    let employer_health_taxable = m >= EMPLOYER_HEALTH_TAXABLE_FROM;
    let clarified = m >= CLARIFIED_FROM;
    let net_social = m >= NET_SOCIAL_FROM;
    let overtime_exempt = ("2007-10".."2012-09").contains(&m) || m >= PAS_FROM;

    let mut facts = vec![];
    if !withholding {
        facts.push(fact(
            "Pas de prélèvement à la source",
            "Avant janvier 2019, l'impôt sur le revenu se payait à part (tiers provisionnels ou mensualisation) : il n'apparaît pas sur le bulletin. Le « net à payer » est à la fois ton net avant impôt et ce qui a été versé sur ton compte.",
        ));
    }
    if ("2018-09".."2019-01").contains(&m) {
        facts.push(fact(
            "Impôt affiché à titre d'information",
            "Fin 2018, certains bulletins montraient le taux et l'impôt « qui aurait été prélevé » : c'était une simulation, rien n'a été retenu sur ton salaire.",
        ));
    }
    if !health_mandatory {
        facts.push(fact(
            "Mutuelle d'entreprise facultative",
            "La complémentaire santé n'est obligatoire dans toutes les entreprises que depuis janvier 2016 : si ton bulletin n'a pas de ligne « mutuelle » ou « frais de santé », laisse le champ vide.",
        ));
    }
    if !employer_health_taxable {
        facts.push(fact(
            "Net imposable proche du net",
            "Jusqu'en 2012, la part de mutuelle payée par l'employeur n'était pas imposable : l'écart entre net imposable et net à payer vient seulement de la CSG et de la CRDS non déductibles.",
        ));
    }
    if !clarified {
        facts.push(fact(
            "Ancien modèle de bulletin",
            "Avant le bulletin « clarifié » (2017 dans les entreprises de 300 salariés et plus, 2018 pour toutes), les cotisations sont détaillées caisse par caisse (URSSAF, retraite complémentaire, chômage…) et le total « salarié » s'appelle souvent « Total des retenues ».",
        ));
    }
    if m < "2018-10" {
        facts.push(fact(
            if m < "2018-01" { "Cotisations chômage et maladie" } else { "Cotisation chômage réduite" },
            if m < "2018-01" {
                "Jusqu'en 2017, tu payais une cotisation chômage (2,40 % du brut) et maladie (0,75 %). Elles ont été supprimées en 2018 en échange d'une CSG plus forte : le net d'avant 2018 est donc un peu plus bas pour le même brut."
            } else {
                "De janvier à septembre 2018, la cotisation chômage salariale est passée à 0,95 % (supprimée en octobre) et la cotisation maladie a disparu ; la CSG a augmenté de 1,7 point."
            },
        ));
    }
    if ("2007-10".."2012-09").contains(&m) {
        facts.push(fact(
            "Heures supplémentaires exonérées",
            "D'octobre 2007 à août 2012 (loi TEPA), les heures supplémentaires n'étaient pas imposables : elles sont dans le net à payer mais pas dans le net imposable.",
        ));
    } else if m >= PAS_FROM {
        facts.push(fact(
            "Heures supplémentaires exonérées",
            if m < "2022-01" {
                "Depuis 2019, les heures supplémentaires sont exonérées d'impôt jusqu'à 5 000 € net par an : le net imposable peut être plus bas que le net avant impôt."
            } else {
                "Depuis 2019, les heures supplémentaires sont exonérées d'impôt (jusqu'à 7 500 € net par an depuis 2022) : le net imposable peut être plus bas que le net avant impôt."
            },
        ));
    }
    if ("2018-12".."2019-04").contains(&m)
        || ("2020-01".."2021-01").contains(&m)
        || ("2021-06".."2022-04").contains(&m)
    {
        facts.push(fact(
            "Prime exceptionnelle de pouvoir d'achat",
            "La « prime Macron » versée à cette période est exonérée d'impôt et de cotisations (dans la limite de 1 000 € ou 2 000 €) : elle s'ajoute au net payé sans entrer dans le net imposable.",
        ));
    } else if m >= "2022-07" {
        // No text for 2027 yet: the decree setting the ceilings is awaited (F35235).
        facts.push(fact(
            "Prime de partage de la valeur",
            if m >= "2027-01" {
                "Une « PPV » s'ajoute au net payé. Son régime de 2024 à 2026 s'arrêtait au 31 décembre 2026 ; sa prolongation en 2027 et son plafond restaient à confirmer au 1er janvier : vérifie sur ton bulletin si elle est imposée."
            } else {
                "Une « PPV » s'ajoute au net payé. Pour les salaires sous 3 SMIC, elle était exonérée d'impôt jusqu'à fin 2023 ; depuis 2024, elle ne l'est plus que dans les entreprises de moins de 50 salariés, ou si tu la places sur un PEE ou un PER."
            },
        ));
    }
    if ("2020-03".."2022-07").contains(&m) {
        facts.push(fact(
            "Activité partielle",
            "Pendant la crise sanitaire, les heures chômées étaient payées en « indemnité d'activité partielle », sans cotisations sociales : le brut baisse mais le net baisse moins.",
        ));
    }
    if net_social {
        facts.push(fact(
            "Montant net social",
            if m >= "2027-01" {
                "Il sert à la CAF (RSA, prime d'activité) : ce n'est ni le net payé ni le net imposable. Depuis janvier 2027, il compte aussi la part de mutuelle et de prévoyance payée par l'employeur : il peut monter sans que ton salaire change."
            } else {
                "Depuis juillet 2023, le bulletin affiche un « montant net social » : il sert à la CAF (RSA, prime d'activité). Ce n'est ni le net payé ni le net imposable, ne le confonds pas avec eux."
            },
        ));
    }
    if m >= SIMPLIFIED_FROM {
        facts.push(fact(
            "Bulletin simplifié",
            "Depuis 2028, les cotisations sont regroupées en quelques lignes (santé, retraite, famille, chômage…). Les totaux à saisir ne changent pas.",
        ));
    }

    PayslipEra {
        month: month.into(),
        withholding,
        health_mandatory,
        employer_health_taxable,
        clarified,
        net_social,
        overtime_exempt,
        net_paid_label: if withholding {
            "Net payé (versé sur ton compte)".into()
        } else {
            "Net à payer (versé sur ton compte)".into()
        },
        facts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_dates() {
        let e = of("2012-05");
        assert!(
            !e.withholding
                && !e.health_mandatory
                && !e.employer_health_taxable
                && !e.clarified
                && e.overtime_exempt
        );
        assert!(
            e.facts
                .iter()
                .any(|f| f.title == "Pas de prélèvement à la source")
        );
        assert!(!of("2012-09").overtime_exempt);
        let e = of("2016-01");
        assert!(e.health_mandatory && !e.withholding && !e.clarified);
        assert!(
            of("2018-11")
                .facts
                .iter()
                .any(|f| f.title.contains("information"))
        );
        let e = of("2019-01");
        assert!(e.withholding && e.clarified && e.overtime_exempt && !e.net_social);
        assert!(of("2023-07").net_social);
        assert!(!of("2023-06").net_social);
        // The simplified payslip was postponed to 2028 (A19192).
        let has = |m: &str, t: &str| of(m).facts.iter().any(|f| f.title.contains(t));
        assert!(!has("2027-01", "simplifié") && has("2028-01", "simplifié"));
        assert!(of("2027-01").facts.iter().any(|f| f.text.contains("payée par l'employeur")));
        // 2020 bonus: until 31 December 2020.
        assert!(has("2020-12", "pouvoir d'achat") && !has("2021-01", "pouvoir d'achat"));
        // Unknown month: current rules.
        assert!(of("").withholding);
        assert!(withholding("") && !withholding("2018-12") && withholding("2019-01"));
    }
}
