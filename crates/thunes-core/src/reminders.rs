//! Reminders: the "Ce qu'il manque" (what's missing) items that deserve a
//! notification (deadlines, backup, bank consent, statements…). No second engine:
//! we pick from the `crate::gaps` report, and dismissing an item there
//! ("don't remind me again") also stops its notifications.
//!
//! The vault is encrypted: when it is locked, nothing is readable. So while it
//! is open, we compute the **agenda** of days on which a new reminder will
//! fall, by replaying the report on upcoming dates. This agenda contains only
//! dates, with no subject or amount: it can be kept in plain text, and a locked
//! Thunes only says "a reminder is waiting for you".

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::gaps::{Gap, Report};

/// The same item is reminded only once every 14 days while it stays open.
pub const REPEAT_DAYS: i64 = 14;
/// Horizon of the agenda kept for the locked vault.
pub const HORIZON_DAYS: i64 = 62;

/// Reminder families, configurable one by one (Réglages › Préférences › Rappels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// PER before 31 December, tax returns, URSSAF, VAT, 5- and 8-year anniversaries.
    #[serde(rename = "echeances")]
    Deadlines,
    /// Forecast overdraft, connections, bank consent, statements to import.
    #[serde(rename = "comptes")]
    Accounts,
    /// Missing or old backup.
    #[serde(rename = "sauvegarde")]
    Backup,
    /// Work in progress, imported payslips and invoices to check.
    #[serde(rename = "travaux")]
    Work,
    /// Summary of the past month, at the start of each month.
    #[serde(rename = "bilan")]
    Summary,
}

impl Family {
    pub const ALL: [Family; 5] = [
        Family::Deadlines,
        Family::Accounts,
        Family::Backup,
        Family::Work,
        Family::Summary,
    ];
}

/// "À faire" (to-do) items that trigger a notification (identifier
/// prefix), with their family.
const NOTIFY: [(&str, Family); 23] = [
    ("backup", Family::Backup),             // missing or old backup
    ("link:", Family::Accounts),            // expired or failing connection
    ("linksync:", Family::Accounts),        // connection not synced for 10 days
    ("consent:", Family::Accounts),         // bank consent expiring within 15 days
    ("recent:", Family::Accounts),          // recent statements to import
    ("overdraft:", Family::Accounts),       // overdraft forecast within 30 days
    ("per:", Family::Deadlines),            // PER contribution before 31 December
    ("crypto_decl:", Family::Deadlines),    // crypto tax return
    ("impots_decl:", Family::Deadlines),    // income tax return
    ("anniversary:", Family::Deadlines), // 8 years of an assurance vie (life insurance), 5 years of a PEA
    ("tax_notice_old:", Family::Deadlines), // new avis d'impôt (tax notice) available
    ("urssaf:", Family::Deadlines),      // URSSAF return of a micro-entreprise within 10 days
    ("vat:", Family::Deadlines),         // VAT now due (VAT exemption threshold exceeded)
    ("cfe:", Family::Deadlines),         // initial CFE return of a new activity before 31 December
    ("acre:", Family::Deadlines),        // ACRE request within 60 days of the start
    ("vfl:", Family::Deadlines),         // versement libératoire option at creation
    ("drafts", Family::Work),            // work in progress to resume
    ("slipqueue", Family::Work),         // imported payslips to check
    ("invoicequeue", Family::Work),      // imported invoices to check
    ("recap:", Family::Summary),         // summary of the past month
    ("rappro:", Family::Accounts),       // finished month to reconcile with the statement
    ("rapprorev:", Family::Accounts),    // reconciled month that changed
    ("rules:", Family::Deadlines),       // official rate, ceiling or tax scale changed
];

/// Family of an item, if it triggers a notification.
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

/// Last reminders sent (identifier → day), kept in the vault.
pub type Sent = BTreeMap<String, NaiveDate>;

/// Items to notify today: open, notifiable, of a non-muted family, not
/// reminded within `REPEAT_DAYS`.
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

/// Records the reminders sent and forgets those no longer open (an item
/// that comes back later will be reminded right away).
pub fn mark_sent(sent: &mut Sent, report: &Report, notified: &[&Gap], today: NaiveDate) {
    let open: HashSet<&str> = report.gaps.iter().map(|g| g.id.as_str()).collect();
    sent.retain(|id, _| open.contains(id.as_str()));
    for g in notified {
        sent.insert(g.id.clone(), today);
    }
}

/// Text of a notification: a single item, or a group.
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

/// What replaces an amount in discreet mode (same mask as the UI).
pub const MASK: &str = "•••• €";

/// Discreet mode: replaces every euro amount in a text ("1 234,56 €",
/// "3,5 k€", "250 €/mois") with [`MASK`]. Used for desktop notifications,
/// which show on top of everything, including when sharing one's screen.
pub fn mask_amounts(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"[-+−]?\d(?:[\d\u{a0}\u{202f} .,]*\d)?[\s\u{a0}\u{202f}]?(?:k|M|Md|Mds)?[\s\u{a0}\u{202f}]?€").expect("valid pattern")
    });
    re.replace_all(text, MASK).into_owned()
}

/// Plain-text agenda, readable with the vault locked: dates only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Agenda {
    /// Days on which at least one reminder falls (next `HORIZON_DAYS` days).
    pub dates: BTreeSet<NaiveDate>,
    /// Days already signalled with the vault locked (to avoid repeating).
    #[serde(default)]
    pub notified: BTreeSet<NaiveDate>,
}

impl Agenda {
    /// Day to signal with the vault locked: the most recent past agenda day
    /// that has not been signalled yet.
    pub fn locked_due(&self, today: NaiveDate) -> Option<NaiveDate> {
        self.dates
            .range(..=today)
            .next_back()
            .copied()
            .filter(|d| !self.notified.contains(d))
    }
}

/// Computes the agenda by replaying the report on each of the next
/// `HORIZON_DAYS` days: a day is included as soon as a notifiable item appears,
/// or an already-reminded item is due again. Same rules as `due`, so no
/// duplicated threshold. Each day carries the families falling on it: an item's
/// computation does not depend on the others, so we filter afterwards.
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

/// Agenda days for the non-muted families.
pub fn agenda_dates(
    days: &BTreeMap<NaiveDate, BTreeSet<Family>>,
    muted: &[Family],
) -> BTreeSet<NaiveDate> {
    days.iter()
        .filter(|(_, f)| f.iter().any(|f| !muted.contains(f)))
        .map(|(d, _)| *d)
        .collect()
}

/// Next reminder day of each family.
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
    fn discreet_mode_masks_amounts() {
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
            area: Area::Deadlines,
            weight: Weight::Useful,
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
    fn only_some_items_are_reminded() {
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
    fn an_item_is_reminded_every_fourteen_days() {
        let r = report(&["backup"]);
        let mut sent = Sent::new();
        let today = d("2026-12-05");
        let items = due(&r, &sent, today, &[]);
        mark_sent(&mut sent, &r, &items, today);
        assert!(due(&r, &sent, d("2026-12-18"), &[]).is_empty());
        assert_eq!(due(&r, &sent, d("2026-12-19"), &[]).len(), 1);
    }

    #[test]
    fn a_resolved_item_is_forgotten() {
        let mut sent = Sent::from([("backup".to_string(), d("2026-12-01"))]);
        mark_sent(&mut sent, &report(&[]), &[], d("2026-12-05"));
        assert!(sent.is_empty());
    }

    #[test]
    fn message_groups_items() {
        let (a, b) = (g("backup"), g("per:2026"));
        assert_eq!(message(&[&a]).unwrap().0, "titre backup");
        let (title, body) = message(&[&a, &b]).unwrap();
        assert_eq!(title, "Thunes : 2 rappels");
        assert!(body.contains("titre per:2026"));
        assert!(message(&[]).is_none());
    }

    #[test]
    fn agenda_replays_the_report() {
        // The backup becomes old on the 10th, the PER opens on the 20th.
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
        // the 10th, the 20th, then the backup again 14 days after the 10th
        assert_eq!(first, [d("2026-10-10"), d("2026-10-20"), d("2026-10-24")]);
    }

    #[test]
    fn muted_families() {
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
            ids(&[Family::Work, Family::Backup]),
            ["per:2026", "overdraft:3:2026-12-20"]
        );
        assert_eq!(
            ids(&[Family::Deadlines]),
            ["backup", "overdraft:3:2026-12-20", "drafts", "invoicequeue"]
        );
    }

    #[test]
    fn agenda_by_family_dates() {
        let at = |day: NaiveDate| {
            report(if day >= d("2026-10-10") {
                &["backup"]
            } else {
                &[]
            })
        };
        let days = agenda_by_family(at, &Sent::new(), d("2026-10-01"));
        assert_eq!(
            next_by_family(&days).get(&Family::Backup),
            Some(&d("2026-10-10"))
        );
        assert!(agenda_dates(&days, &[Family::Backup]).is_empty());
        assert_eq!(agenda_dates(&days, &[]).first(), Some(&d("2026-10-10")));
    }

    #[test]
    fn locked_agenda() {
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
