//! Règles du bulletin de paie selon son époque.
//!
//! Un bulletin de 2012 ne se lit pas comme un bulletin de 2026 : pas de
//! prélèvement à la source avant 2019 (donc ni « net avant impôt » ni impôt
//! retenu), mutuelle d'entreprise facultative avant 2016, cotisations
//! salariales chômage et maladie jusqu'en 2018… Ce module est la source unique
//! de ces dates : contrôles, lecture des PDF et formulaire s'en servent pour ne
//! pas réclamer un montant qui n'existait pas.
//!
//! Sources : loi de finances 2017 (prélèvement à la source au 1er janvier 2019),
//! loi 2013-504 (ANI, complémentaire santé obligatoire au 1er janvier 2016),
//! loi de finances 2014 (part patronale de la mutuelle imposable sur les
//! revenus 2013), décret 2016-190 (bulletin clarifié : 2017 dès 300 salariés,
//! 2018 pour tous), loi de financement de la sécurité sociale 2018 (CSG
//! +1,7 point, cotisations salariales maladie et chômage supprimées en janvier
//! et octobre 2018), loi TEPA (heures supplémentaires exonérées d'octobre 2007
//! à août 2012), loi 2018-1213 (exonération rétablie en janvier 2019, 5 000 €
//! par an, 7 500 € depuis 2022), décret 2022-1388 (montant net social au
//! 1er juillet 2023), arrêté du 11 août 2025 (bulletin simplifié obligatoire au
//! 1er janvier 2027).

use serde::Serialize;

/// Premier mois de chaque règle (« AAAA-MM »).
pub const PAS_FROM: &str = "2019-01";
pub const HEALTH_MANDATORY_FROM: &str = "2016-01";
pub const EMPLOYER_HEALTH_TAXABLE_FROM: &str = "2013-01";
pub const CLARIFIED_FROM: &str = "2018-01";
pub const NET_SOCIAL_FROM: &str = "2023-07";
pub const SIMPLIFIED_FROM: &str = "2027-01";

/// Un repère réglementaire utile pour lire ce bulletin.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct EraFact {
    pub title: String,
    pub text: String,
}

/// Ce qui figure (ou non) sur un bulletin du mois donné.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PayslipEra {
    pub month: String,
    /// Impôt sur le revenu prélevé à la source (depuis janvier 2019). Avant,
    /// l'impôt se payait à part : ni impôt ni « net avant impôt » sur le bulletin.
    pub withholding: bool,
    /// Complémentaire santé d'entreprise obligatoire (depuis janvier 2016).
    pub health_mandatory: bool,
    /// Part patronale de la mutuelle ajoutée au net imposable (depuis 2013).
    pub employer_health_taxable: bool,
    /// Modèle clarifié (2017 dans les grandes entreprises, 2018 pour tous).
    pub clarified: bool,
    /// « Montant net social » imprimé (depuis juillet 2023).
    pub net_social: bool,
    /// Heures supplémentaires exonérées d'impôt ce mois-là.
    pub overtime_exempt: bool,
    /// Libellés à afficher pour ce mois.
    pub net_paid_label: String,
    /// Repères à connaître pour lire ce bulletin, du plus utile au moins utile.
    pub facts: Vec<EraFact>,
}

fn fact(title: &str, text: &str) -> EraFact {
    EraFact {
        title: title.into(),
        text: text.into(),
    }
}

/// Le prélèvement à la source s'applique-t-il à ce mois ? Un mois illisible
/// est traité comme récent (règles actuelles).
pub fn withholding(month: &str) -> bool {
    month.len() < 7 || month >= PAS_FROM
}

/// Les règles du bulletin d'un mois « AAAA-MM ».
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
        || ("2020-01".."2020-12").contains(&m)
        || ("2021-06".."2022-04").contains(&m)
    {
        facts.push(fact(
            "Prime exceptionnelle de pouvoir d'achat",
            "La « prime Macron » versée à cette période est exonérée d'impôt et de cotisations (dans la limite de 1 000 € ou 2 000 €) : elle s'ajoute au net payé sans entrer dans le net imposable.",
        ));
    } else if m >= "2022-07" {
        facts.push(fact(
            "Prime de partage de la valeur",
            "Une « PPV » s'ajoute au net payé. Pour les salaires sous 3 SMIC, elle était exonérée d'impôt jusqu'à fin 2023 ; depuis 2024, elle ne l'est plus que dans les entreprises de moins de 50 salariés, ou si tu la places sur un PEE ou un PER.",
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
            "Depuis juillet 2023, le bulletin affiche un « montant net social » : il sert à la CAF (RSA, prime d'activité). Ce n'est ni le net payé ni le net imposable, ne le confonds pas avec eux.",
        ));
    }
    if m >= SIMPLIFIED_FROM {
        facts.push(fact(
            "Bulletin simplifié",
            "Depuis 2027, les cotisations sont regroupées en quelques lignes (santé, retraite, famille, chômage…). Les totaux à saisir ne changent pas.",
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
    fn dates_cles() {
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
        // Mois inconnu : règles actuelles.
        assert!(of("").withholding);
        assert!(withholding("") && !withholding("2018-12") && withholding("2019-01"));
    }
}
