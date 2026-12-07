//! Rappels : les points de « Ce qu'il manque » qui méritent une notification
//! (échéances, sauvegarde, accord bancaire, relevés…). Pas de second moteur :
//! on choisit dans le rapport de `crate::gaps`, et ignorer un point là-bas
//! (« ne plus me le rappeler ») arrête aussi ses notifications.
//!
//! Le coffre est chiffré : coffre verrouillé, rien n'est lisible. Pendant qu'il
//! est ouvert, on calcule donc l'**agenda** des jours où un nouveau rappel
//! tombera, en rejouant le rapport aux dates à venir. Cet agenda ne contient que
//! des dates, sans sujet ni montant : il peut être gardé en clair, et Thunes
//! verrouillé dit seulement « un rappel t'attend ».

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::gaps::{Gap, Report};

/// Un même point n'est rappelé qu'une fois tous les 14 jours tant qu'il reste ouvert.
pub const REPEAT_DAYS: i64 = 14;
/// Horizon de l'agenda gardé pour le coffre verrouillé.
pub const HORIZON_DAYS: i64 = 62;

/// Familles de rappels, réglables une à une (Réglages › Préférences › Rappels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// PER avant le 31 décembre, déclarations, URSSAF, TVA, 5 et 8 ans.
    Echeances,
    /// Découvert prévu, connexions, accord bancaire, relevés à importer.
    Comptes,
    /// Sauvegarde absente ou ancienne.
    Sauvegarde,
    /// Travaux commencés, bulletins et factures importés à vérifier.
    Travaux,
    /// Bilan du mois écoulé, au début de chaque mois.
    Bilan,
}

impl Family {
    pub const ALL: [Family; 5] = [
        Family::Echeances,
        Family::Comptes,
        Family::Sauvegarde,
        Family::Travaux,
        Family::Bilan,
    ];
}

/// Points de « À faire » qui donnent lieu à une notification (préfixe
/// d'identifiant), avec leur famille.
const NOTIFY: [(&str, Family); 19] = [
    ("backup", Family::Sauvegarde),      // sauvegarde absente ou ancienne
    ("link:", Family::Comptes),          // connexion expirée ou en erreur
    ("linksync:", Family::Comptes),      // connexion non synchronisée depuis 10 jours
    ("consent:", Family::Comptes),       // accord bancaire qui expire sous 15 jours
    ("recent:", Family::Comptes),        // relevés récents à importer
    ("overdraft:", Family::Comptes),     // découvert prévu sous 30 jours
    ("per:", Family::Echeances),         // versement PER avant le 31 décembre
    ("crypto_decl:", Family::Echeances), // déclaration des cryptos
    ("impots_decl:", Family::Echeances), // déclaration de revenus
    ("anniversary:", Family::Echeances), // 8 ans d'une assurance vie, 5 ans d'un PEA
    ("tax_notice_old:", Family::Echeances), // nouvel avis d'impôt disponible
    ("urssaf:", Family::Echeances),      // déclaration URSSAF d'une micro-entreprise sous 10 jours
    ("vat:", Family::Echeances),         // TVA devenue due (franchise perdue)
    ("drafts", Family::Travaux),         // travaux commencés à reprendre
    ("slipqueue", Family::Travaux),      // bulletins importés à vérifier
    ("invoicequeue", Family::Travaux),   // factures importées à vérifier
    ("recap:", Family::Bilan),           // bilan du mois écoulé
    ("rappro:", Family::Comptes),        // mois terminé à rapprocher avec le relevé
    ("rapprorev:", Family::Comptes),     // mois rapproché qui a changé
];

/// Famille d'un point, s'il donne lieu à une notification.
pub fn family(g: &Gap) -> Option<Family> {
    NOTIFY
        .iter()
        .find(|(p, _)| {
            if p.ends_with(':') {
                g.id.starts_with(p)
            } else {
                g.id == *p
            }
        })
        .map(|(_, f)| *f)
}

pub fn notifiable(g: &Gap) -> bool {
    family(g).is_some()
}

/// Derniers rappels envoyés (identifiant → jour), gardés dans le coffre.
pub type Sent = BTreeMap<String, NaiveDate>;

/// Points à notifier aujourd'hui : ouverts, notifiables, d'une famille non
/// coupée, pas rappelés depuis `REPEAT_DAYS`.
pub fn due<'a>(
    report: &'a Report,
    sent: &Sent,
    today: NaiveDate,
    muted: &[Family],
) -> Vec<&'a Gap> {
    report
        .gaps
        .iter()
        .filter(|g| family(g).is_some_and(|f| !muted.contains(&f)))
        .filter(|g| {
            sent.get(&g.id)
                .is_none_or(|d| (today - *d).num_days() >= REPEAT_DAYS)
        })
        .collect()
}

/// Note les rappels envoyés et oublie ceux qui ne sont plus ouverts (un point
/// qui revient plus tard sera rappelé aussitôt).
pub fn mark_sent(sent: &mut Sent, report: &Report, notified: &[&Gap], today: NaiveDate) {
    let open: HashSet<&str> = report.gaps.iter().map(|g| g.id.as_str()).collect();
    sent.retain(|id, _| open.contains(id.as_str()));
    for g in notified {
        sent.insert(g.id.clone(), today);
    }
}

/// Texte d'une notification : un point seul, ou un regroupement.
pub fn message(items: &[&Gap]) -> Option<(String, String)> {
    match items {
        [] => None,
        [g] => Some((g.title.clone(), g.why.clone())),
        many => {
            let titles: Vec<&str> = many.iter().take(3).map(|g| g.title.as_str()).collect();
            let more = many.len().saturating_sub(3);
            let tail = if more > 0 {
                format!("\n… et {more} autre{}", if more > 1 { "s" } else { "" })
            } else {
                String::new()
            };
            Some((
                format!("Thunes : {} rappels", many.len()),
                format!("{}{tail}", titles.join("\n")),
            ))
        }
    }
}

/// Ce qui remplace un montant en mode discret (même masque que l'interface).
pub const MASK: &str = "•••• €";

/// Mode discret : remplace chaque montant en euros d'un texte (« 1 234,56 € »,
/// « 3,5 k€ », « 250 €/mois ») par [`MASK`]. Sert aux notifications du bureau,
/// qui s'affichent par-dessus tout, y compris quand on montre son écran.
pub fn mask_amounts(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"[-+−]?\d(?:[\d\u{a0}\u{202f} .,]*\d)?[\s\u{a0}\u{202f}]?(?:k|M|Md|Mds)?[\s\u{a0}\u{202f}]?€").expect("motif valide")
    });
    re.replace_all(text, MASK).into_owned()
}

/// Agenda en clair, lisible coffre verrouillé : seulement des dates.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Agenda {
    /// Jours où au moins un rappel tombe (prochains `HORIZON_DAYS` jours).
    pub dates: BTreeSet<NaiveDate>,
    /// Jours déjà signalés coffre verrouillé (pour ne pas répéter).
    #[serde(default)]
    pub notified: BTreeSet<NaiveDate>,
}

impl Agenda {
    /// Jour à signaler coffre verrouillé : le plus récent jour passé de l'agenda
    /// qui n'a pas encore été signalé.
    pub fn locked_due(&self, today: NaiveDate) -> Option<NaiveDate> {
        self.dates
            .range(..=today)
            .next_back()
            .copied()
            .filter(|d| !self.notified.contains(d))
    }
}

/// Calcule l'agenda en rejouant le rapport chaque jour des `HORIZON_DAYS`
/// prochains : un jour y figure dès qu'un point notifiable apparaît, ou qu'un
/// point déjà rappelé est à rappeler de nouveau. Mêmes règles que `due`, donc
/// aucun seuil dupliqué. Chaque jour porte les familles qui y tombent : le
/// calcul d'un point ne dépend pas des autres, on filtre donc après coup.
pub fn agenda_by_family(
    report_at: impl Fn(NaiveDate) -> Report,
    sent: &Sent,
    today: NaiveDate,
) -> BTreeMap<NaiveDate, BTreeSet<Family>> {
    let mut sent = sent.clone();
    let mut days = BTreeMap::new();
    for i in 1..=HORIZON_DAYS {
        let day = today + Duration::days(i);
        let report = report_at(day);
        let items = due(&report, &sent, day, &[]);
        let families: BTreeSet<Family> = items.iter().filter_map(|g| family(g)).collect();
        if !families.is_empty() {
            days.insert(day, families);
        }
        let ids: Vec<Gap> = items.into_iter().cloned().collect();
        let refs: Vec<&Gap> = ids.iter().collect();
        mark_sent(&mut sent, &report, &refs, day);
    }
    days
}

/// Jours de l'agenda pour les familles non coupées.
pub fn agenda_dates(
    days: &BTreeMap<NaiveDate, BTreeSet<Family>>,
    muted: &[Family],
) -> BTreeSet<NaiveDate> {
    days.iter()
        .filter(|(_, f)| f.iter().any(|f| !muted.contains(f)))
        .map(|(d, _)| *d)
        .collect()
}

/// Prochain jour de rappel de chaque famille.
pub fn next_by_family(days: &BTreeMap<NaiveDate, BTreeSet<Family>>) -> BTreeMap<Family, NaiveDate> {
    let mut out = BTreeMap::new();
    for (d, fams) in days {
        for f in fams {
            out.entry(*f).or_insert(*d);
        }
    }
    out
}

pub fn agenda(
    report_at: impl Fn(NaiveDate) -> Report,
    sent: &Sent,
    today: NaiveDate,
    muted: &[Family],
) -> BTreeSet<NaiveDate> {
    agenda_dates(&agenda_by_family(report_at, sent, today), muted)
}

#[cfg(test)]
mod tests {
    #[test]
    fn mode_discret_masque_les_montants() {
        use super::mask_amounts;
        assert_eq!(
            mask_amounts("Il te reste 4\u{202f}312\u{a0}€ de plafond PER"),
            "Il te reste •••• € de plafond PER"
        );
        assert_eq!(
            mask_amounts("Versement de 250 €/mois, -1 234,56 € et 3,5 k€"),
            "Versement de •••• €/mois, •••• € et •••• €"
        );
        assert_eq!(
            mask_amounts("Déclaration avant le 22 mai 2026, taux 3 %"),
            "Déclaration avant le 22 mai 2026, taux 3 %"
        );
    }

    use super::*;
    use crate::gaps::{Area, Weight};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn g(id: &str) -> Gap {
        Gap {
            id: id.into(),
            area: Area::Echeances,
            weight: Weight::Utile,
            title: format!("titre {id}"),
            why: "pourquoi".into(),
            fix: None,
            account_id: None,
            due: None,
        }
    }

    fn report(ids: &[&str]) -> Report {
        Report {
            score: 50,
            checks: 3,
            gaps: ids.iter().map(|i| g(i)).collect(),
            dismissed: vec![],
        }
    }

    #[test]
    fn seuls_certains_points_sont_rappeles() {
        let r = report(&[
            "backup",
            "per:2026",
            "fee:3",
            "consent:2",
            "birth:me",
            "anniversary:4:2027",
        ]);
        let ids: Vec<&str> = due(&r, &Sent::new(), d("2026-12-05"), &[])
            .iter()
            .map(|g| g.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["backup", "per:2026", "consent:2", "anniversary:4:2027"]
        );
    }

    #[test]
    fn un_point_est_rappele_tous_les_quatorze_jours() {
        let r = report(&["backup"]);
        let mut sent = Sent::new();
        let today = d("2026-12-05");
        let items = due(&r, &sent, today, &[]);
        mark_sent(&mut sent, &r, &items, today);
        assert!(due(&r, &sent, d("2026-12-18"), &[]).is_empty());
        assert_eq!(due(&r, &sent, d("2026-12-19"), &[]).len(), 1);
    }

    #[test]
    fn un_point_resolu_est_oublie() {
        let mut sent = Sent::from([("backup".to_string(), d("2026-12-01"))]);
        mark_sent(&mut sent, &report(&[]), &[], d("2026-12-05"));
        assert!(sent.is_empty());
    }

    #[test]
    fn message_regroupe() {
        let (a, b) = (g("backup"), g("per:2026"));
        assert_eq!(message(&[&a]).unwrap().0, "titre backup");
        let (title, body) = message(&[&a, &b]).unwrap();
        assert_eq!(title, "Thunes : 2 rappels");
        assert!(body.contains("titre per:2026"));
        assert!(message(&[]).is_none());
    }

    #[test]
    fn agenda_rejoue_le_rapport() {
        // La sauvegarde devient ancienne le 10, le PER s'ouvre le 20.
        let at = |day: NaiveDate| {
            let mut ids = vec![];
            if day >= d("2026-10-10") {
                ids.push("backup");
            }
            if day >= d("2026-10-20") {
                ids.push("per:2026");
            }
            report(&ids)
        };
        let dates = agenda(at, &Sent::new(), d("2026-10-01"), &[]);
        let first: Vec<NaiveDate> = dates.iter().take(3).copied().collect();
        // le 10, le 20, puis la sauvegarde de nouveau 14 jours après le 10
        assert_eq!(first, [d("2026-10-10"), d("2026-10-20"), d("2026-10-24")]);
    }

    #[test]
    fn familles_coupees() {
        let r = report(&[
            "backup",
            "per:2026",
            "overdraft:3:2026-12-20",
            "drafts",
            "invoicequeue",
        ]);
        let ids = |muted: &[Family]| {
            due(&r, &Sent::new(), d("2026-12-05"), muted)
                .iter()
                .map(|g| g.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&[]).len(), 5);
        assert_eq!(
            ids(&[Family::Travaux, Family::Sauvegarde]),
            ["per:2026", "overdraft:3:2026-12-20"]
        );
        assert_eq!(
            ids(&[Family::Echeances]),
            ["backup", "overdraft:3:2026-12-20", "drafts", "invoicequeue"]
        );
    }

    #[test]
    fn agenda_par_famille() {
        let at = |day: NaiveDate| {
            report(if day >= d("2026-10-10") {
                &["backup"]
            } else {
                &[]
            })
        };
        let days = agenda_by_family(at, &Sent::new(), d("2026-10-01"));
        assert_eq!(
            next_by_family(&days).get(&Family::Sauvegarde),
            Some(&d("2026-10-10"))
        );
        assert!(agenda_dates(&days, &[Family::Sauvegarde]).is_empty());
        assert_eq!(agenda_dates(&days, &[]).first(), Some(&d("2026-10-10")));
    }

    #[test]
    fn agenda_verrouille() {
        let mut a = Agenda {
            dates: [d("2026-12-01"), d("2026-12-10")].into(),
            notified: BTreeSet::new(),
        };
        assert_eq!(a.locked_due(d("2026-11-30")), None);
        assert_eq!(a.locked_due(d("2026-12-05")), Some(d("2026-12-01")));
        a.notified.insert(d("2026-12-01"));
        assert_eq!(a.locked_due(d("2026-12-05")), None);
        assert_eq!(a.locked_due(d("2026-12-10")), Some(d("2026-12-10")));
    }
}
