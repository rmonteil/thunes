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

/// Points de « Ce qu'il manque » qui donnent lieu à une notification (préfixe d'identifiant).
const NOTIFY: [&str; 15] = [
    "backup",       // sauvegarde absente ou ancienne
    "link:",        // connexion expirée ou en erreur
    "linksync:",    // connexion non synchronisée depuis 10 jours
    "consent:",     // accord bancaire qui expire sous 15 jours
    "recent:",      // relevés récents à importer
    "per:",         // versement PER avant le 31 décembre
    "crypto_decl:", // déclaration des cryptos
    "impots_decl:", // déclaration de revenus
    "anniversary:", // 8 ans d'une assurance vie, 5 ans d'un PEA
    "drafts",       // travaux commencés à reprendre
    "slipqueue",    // bulletins importés à vérifier
    "tax_notice_old:", // nouvel avis d'impôt disponible
    "urssaf:",      // déclaration URSSAF d'une micro-entreprise sous 10 jours
    "vat:",         // TVA devenue due (franchise perdue)
    "overdraft:",   // découvert prévu sous 30 jours
];

pub fn notifiable(g: &Gap) -> bool {
    NOTIFY.iter().any(|p| if p.ends_with(':') { g.id.starts_with(p) } else { g.id == *p })
}

/// Derniers rappels envoyés (identifiant → jour), gardés dans le coffre.
pub type Sent = BTreeMap<String, NaiveDate>;

/// Points à notifier aujourd'hui : ouverts, notifiables, pas rappelés depuis `REPEAT_DAYS`.
pub fn due<'a>(report: &'a Report, sent: &Sent, today: NaiveDate) -> Vec<&'a Gap> {
    report
        .gaps
        .iter()
        .filter(|g| notifiable(g))
        .filter(|g| sent.get(&g.id).is_none_or(|d| (today - *d).num_days() >= REPEAT_DAYS))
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
            let tail = if more > 0 { format!("\n… et {more} autre{}", if more > 1 { "s" } else { "" }) } else { String::new() };
            Some((format!("Thunes : {} rappels", many.len()), format!("{}{tail}", titles.join("\n"))))
        }
    }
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
        self.dates.range(..=today).next_back().copied().filter(|d| !self.notified.contains(d))
    }
}

/// Calcule l'agenda en rejouant le rapport chaque jour des `HORIZON_DAYS`
/// prochains : un jour y figure dès qu'un point notifiable apparaît, ou qu'un
/// point déjà rappelé est à rappeler de nouveau. Mêmes règles que `due`, donc
/// aucun seuil dupliqué.
pub fn agenda(report_at: impl Fn(NaiveDate) -> Report, sent: &Sent, today: NaiveDate) -> BTreeSet<NaiveDate> {
    let mut sent = sent.clone();
    let mut dates = BTreeSet::new();
    for i in 1..=HORIZON_DAYS {
        let day = today + Duration::days(i);
        let report = report_at(day);
        let items = due(&report, &sent, day);
        if !items.is_empty() {
            dates.insert(day);
        }
        let ids: Vec<Gap> = items.into_iter().cloned().collect();
        let refs: Vec<&Gap> = ids.iter().collect();
        mark_sent(&mut sent, &report, &refs, day);
    }
    dates
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gaps::{Area, Weight};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn g(id: &str) -> Gap {
        Gap { id: id.into(), area: Area::Echeances, weight: Weight::Utile, title: format!("titre {id}"), why: "pourquoi".into(), fix: None, account_id: None }
    }

    fn report(ids: &[&str]) -> Report {
        Report { score: 50, checks: 3, gaps: ids.iter().map(|i| g(i)).collect(), dismissed: vec![] }
    }

    #[test]
    fn seuls_certains_points_sont_rappeles() {
        let r = report(&["backup", "per:2026", "fee:3", "consent:2", "birth:me", "anniversary:4:2027"]);
        let ids: Vec<&str> = due(&r, &Sent::new(), d("2026-12-05")).iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["backup", "per:2026", "consent:2", "anniversary:4:2027"]);
    }

    #[test]
    fn un_point_est_rappele_tous_les_quatorze_jours() {
        let r = report(&["backup"]);
        let mut sent = Sent::new();
        let today = d("2026-12-05");
        let items = due(&r, &sent, today);
        mark_sent(&mut sent, &r, &items, today);
        assert!(due(&r, &sent, d("2026-12-18")).is_empty());
        assert_eq!(due(&r, &sent, d("2026-12-19")).len(), 1);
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
        let dates = agenda(at, &Sent::new(), d("2026-10-01"));
        let first: Vec<NaiveDate> = dates.iter().take(3).copied().collect();
        // le 10, le 20, puis la sauvegarde de nouveau 14 jours après le 10
        assert_eq!(first, [d("2026-10-10"), d("2026-10-20"), d("2026-10-24")]);
    }

    #[test]
    fn agenda_verrouille() {
        let mut a = Agenda { dates: [d("2026-12-01"), d("2026-12-10")].into(), notified: BTreeSet::new() };
        assert_eq!(a.locked_due(d("2026-11-30")), None);
        assert_eq!(a.locked_due(d("2026-12-05")), Some(d("2026-12-01")));
        a.notified.insert(d("2026-12-01"));
        assert_eq!(a.locked_due(d("2026-12-05")), None);
        assert_eq!(a.locked_due(d("2026-12-10")), Some(d("2026-12-10")));
    }
}
