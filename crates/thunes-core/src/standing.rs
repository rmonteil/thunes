//! Opérations permanentes : ce qui revient à date fixe sur un compte (loyer
//! le 5 du mois, assurance auto chaque trimestre, taxe foncière chaque
//! octobre), déclaré ou confirmé par l'utilisateur.
//!
//! - Rangées dans le coffre (table `settings`, clé `standing_orders`), sans table dédiée.
//! - Les **suggestions** viennent du détecteur unique des opérations
//!   mensuelles (`finance::forecast::recurring_series`) : une série déjà
//!   couverte par une opération permanente (même suspendue) n'est plus proposée.
//! - La **prévision de solde** lit ces opérations en priorité : elles
//!   remplacent la série détectée qu'elles couvrent, et ajoutent les échéances
//!   trimestrielles, semestrielles et annuelles que le détecteur ne voit pas.
//!
//! API pour les autres modules (provisions des projets) : `StandingOrder::next_due`,
//! `occurrences`, `monthly_cents`, `is_active`, et `Store::list_standing_orders`.

use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::finance::categorize::{OpCategory, Operation, label_stem, normalize};
use crate::finance::forecast::{Series, on_day};
use crate::model::Cents;

/// Rythme d'une opération permanente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    #[default]
    Mensuelle,
    Bimestrielle,
    Trimestrielle,
    Semestrielle,
    Annuelle,
}

impl Frequency {
    pub const ALL: [Frequency; 5] = [
        Self::Mensuelle,
        Self::Bimestrielle,
        Self::Trimestrielle,
        Self::Semestrielle,
        Self::Annuelle,
    ];

    /// Nombre de mois entre deux échéances.
    pub fn months(self) -> u32 {
        match self {
            Self::Mensuelle => 1,
            Self::Bimestrielle => 2,
            Self::Trimestrielle => 3,
            Self::Semestrielle => 6,
            Self::Annuelle => 12,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mensuelle => "Chaque mois",
            Self::Bimestrielle => "Tous les 2 mois",
            Self::Trimestrielle => "Chaque trimestre",
            Self::Semestrielle => "Tous les 6 mois",
            Self::Annuelle => "Chaque année",
        }
    }
}

/// Une opération permanente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StandingOrder {
    /// 0 = nouvelle.
    pub id: i64,
    pub account_id: i64,
    /// Nom choisi par l'utilisateur (« Loyer », « Taxe foncière »).
    pub label: String,
    /// Montant signé : négatif = sortie, positif = entrée.
    pub amount_cents: Cents,
    /// Catégorie du budget ; absente = celle des règles, d'après le libellé.
    pub category: Option<OpCategory>,
    pub frequency: Frequency,
    /// Première échéance : fixe le jour du mois et, pour un rythme de plus
    /// d'un mois, les mois concernés (15 octobre en annuel = chaque 15 octobre).
    pub first_date: NaiveDate,
    /// Dernière échéance possible (fin du bail, du crédit…).
    pub end_date: Option<NaiveDate>,
    /// Suspendue : plus prévue, gardée pour la reprendre.
    pub paused: bool,
    pub note: String,
    /// Mot du libellé bancaire qui reconnaît l'opération réelle (sans les
    /// numéros) ; vide = le nom.
    pub match_label: String,
    pub created_on: Option<NaiveDate>,
}

impl Default for StandingOrder {
    fn default() -> Self {
        Self {
            id: 0,
            account_id: 0,
            label: String::new(),
            amount_cents: 0,
            category: None,
            frequency: Frequency::Mensuelle,
            first_date: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or_default(),
            end_date: None,
            paused: false,
            note: String::new(),
            match_label: String::new(),
            created_on: None,
        }
    }
}

/// Une opération réelle passée à ±`MATCH_DAYS` jours de l'échéance la règle.
pub const MATCH_DAYS: i64 = 10;

impl StandingOrder {
    /// k-ième échéance (0 = la première), sans tenir compte de la fin ni de la suspension.
    fn nth(&self, k: u32) -> Option<NaiveDate> {
        let first = self.first_date.with_day(1)?;
        let month =
            first.checked_add_months(Months::new(k.checked_mul(self.frequency.months())?))?;
        Some(on_day(month, self.first_date.day()))
    }

    /// Échéances de `from` à `to` inclus, entre la première et la date de fin.
    /// Ne regarde pas la suspension (le calendrier reste le même).
    pub fn occurrences(&self, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
        let to = self.end_date.map_or(to, |e| e.min(to));
        let mut out = vec![];
        if to < self.first_date {
            return out;
        }
        let step = self.frequency.months() as i32;
        let gap = (from.year() - self.first_date.year()) * 12 + from.month0() as i32
            - self.first_date.month0() as i32;
        let mut k = (gap / step - 1).max(0) as u32;
        while let Some(d) = self.nth(k) {
            if d > to {
                break;
            }
            if d >= from {
                out.push(d);
            }
            k += 1;
        }
        out
    }

    /// Prochaine échéance à partir de `on_or_after` (incluse). Aucune si
    /// l'opération est suspendue ou terminée.
    pub fn next_due(&self, on_or_after: NaiveDate) -> Option<NaiveDate> {
        if self.paused {
            return None;
        }
        let horizon = on_or_after.checked_add_months(Months::new(self.frequency.months() + 1))?;
        self.occurrences(on_or_after, horizon).into_iter().next()
    }

    /// Encore prévue à `today` : pas suspendue, pas terminée.
    pub fn is_active(&self, today: NaiveDate) -> bool {
        !self.paused && self.end_date.is_none_or(|e| e >= today)
    }

    /// Montant signé ramené au mois (−1 200 € par an → −100 €).
    pub fn monthly_cents(&self) -> Cents {
        let n = self.frequency.months() as f64;
        (self.amount_cents as f64 / n).round() as Cents
    }

    /// Montant signé sur un an.
    pub fn yearly_cents(&self) -> Cents {
        self.amount_cents * (12 / self.frequency.months()) as Cents
    }

    /// Ce que l'on cherche dans le libellé bancaire.
    fn needle(&self) -> String {
        let m = normalize(&self.match_label);
        if m.is_empty() {
            normalize(&self.label)
        } else {
            m
        }
    }

    /// L'opération réelle `o` est-elle une échéance de cette opération permanente ?
    /// Même compte, même sens, et le libellé correspond (voir `label_matches`)
    /// à ±30 % du montant, ou bien le montant est exactement le même.
    pub fn matches(&self, o: &Operation) -> bool {
        if o.account_id != self.account_id || (o.amount_cents > 0) != (self.amount_cents > 0) {
            return false;
        }
        let amount = o.split.map_or(o.amount_cents, |s| s.total_cents);
        let close =
            (amount - self.amount_cents).abs() as f64 <= self.amount_cents.abs() as f64 * 0.3;
        (close && label_matches(&self.needle(), &o.full_label())) || amount == self.amount_cents
    }

    /// Couvre la série mensuelle détectée `s` : la série n'est alors plus
    /// proposée, ni prévue en double. Même compte et même sens, puis le même
    /// libellé, ou (pour une opération mensuelle) le mot cherché dans le
    /// libellé, ou le même montant à ±10 % vers le même jour.
    pub fn covers(&self, s: &Series) -> bool {
        if s.account_id != self.account_id || (s.amount_cents > 0) != (self.amount_cents > 0) {
            return false;
        }
        let needle = self.needle();
        if s.label == needle {
            return true;
        }
        if self.frequency != Frequency::Mensuelle {
            return false;
        }
        let close = (s.amount_cents - self.amount_cents).abs() as f64
            <= self.amount_cents.abs() as f64 * 0.1;
        let day_gap = (s.day as i64 - self.first_date.day() as i64).abs();
        // Un mot distinctif commun (« EXEMPLE » dans « VIR SEPA EXEMPLE SAS »).
        let shared = needle.split(' ').any(|w| {
            w.chars().count() >= 4 && !GENERIC.contains(&w) && s.label.split(' ').any(|x| x == w)
        });
        (!needle.is_empty() && s.label.contains(&needle))
            || (close && (shared || day_gap.min(31 - day_gap) <= 3))
    }

    /// Dernière opération réelle reconnue, d'après `ops`.
    pub fn last_seen(&self, ops: &[Operation]) -> Option<NaiveDate> {
        ops.iter()
            .filter(|o| o.split.is_none_or(|s| s.index == 0) && self.matches(o))
            .map(|o| o.date)
            .max()
    }

    /// Échéance déjà passée sur le compte : une opération reconnue à
    /// ±`MATCH_DAYS` jours, au plus tard `today`. Un montant qui varie un peu
    /// (crédit, électricité) sous un libellé que la banque écrit autrement
    /// compte aussi : à ±`CLOSE_PCT` % du montant et ±`CLOSE_DAYS` jours.
    pub fn paid(&self, due: NaiveDate, ops: &[Operation], today: NaiveDate) -> bool {
        ops.iter().any(|o| {
            let gap = (o.date - due).num_days().abs();
            o.date <= today
                && gap <= MATCH_DAYS
                && o.split.is_none_or(|s| s.index == 0)
                && (self.matches(o) || (gap <= CLOSE_DAYS && self.close_amount(o)))
        })
    }

    /// Même compte, même sens, montant à ±`CLOSE_PCT` %.
    fn close_amount(&self, o: &Operation) -> bool {
        let amount = o.split.map_or(o.amount_cents, |s| s.total_cents);
        o.account_id == self.account_id
            && (amount > 0) == (self.amount_cents > 0)
            && (amount - self.amount_cents).abs() * 100 <= self.amount_cents.abs() * CLOSE_PCT
    }
}

/// Montant proche (en %) et écart de jours pour reconnaître une échéance sans son libellé.
const CLOSE_PCT: i64 = 3;
const CLOSE_DAYS: i64 = 5;

/// Mots des libellés bancaires qui ne disent pas qui paie ou qui reçoit.
const GENERIC: [&str; 12] = [
    "SEPA",
    "PRLV",
    "CARTE",
    "VERS",
    "VIREMENT",
    "PRELEVEMENT",
    "INST",
    "PERMANENT",
    "ECHEANCE",
    "PAIEMENT",
    "FACTURE",
    "MENSUEL",
];
const SMALL_WORDS: [&str; 12] = [
    "DE", "DU", "DES", "LA", "LE", "LES", "ET", "AU", "AUX", "POUR", "PAR", "SUR",
];

/// Le libellé bancaire `label` correspond-il au mot cherché `needle` (déjà
/// normalisé) ? Oui s'il le contient tel quel, ou s'il contient chacun de ses
/// mots distinctifs, dans n'importe quel ordre (« PRELEVEMENT DE LBP CREDIT
/// IMMO » reconnaît « PRLV SEPA LBP CREDIT IMMO 0712 »). Un mot peut être
/// abrégé dans le libellé (IMMO pour IMMOBILIER) ou l'inverse.
pub fn label_matches(needle: &str, label: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let label = normalize(label);
    if label.contains(needle) {
        return true;
    }
    let words: Vec<&str> = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let distinctive: Vec<&str> = needle
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !GENERIC.contains(w) && !SMALL_WORDS.contains(w))
        .collect();
    !distinctive.is_empty()
        && distinctive.iter().all(|n| {
            words.iter().any(|w| {
                w == n
                    || (n.chars().count() >= 4
                        && w.chars().count() >= 4
                        && (w.starts_with(n) || n.starts_with(w)))
            })
        })
}

/// Une série détectée qui n'est pas encore une opération permanente.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Suggestion {
    /// Clé pour l'écarter (« compte|libellé|sens »).
    pub key: String,
    /// Opération permanente préremplie (id 0), à confirmer.
    pub order: StandingOrder,
    /// Mois distincts où elle est apparue.
    pub months: u32,
    pub last_date: NaiveDate,
}

pub fn suggestion_key(s: &Series) -> String {
    format!(
        "{}|{}|{}",
        s.account_id,
        s.label,
        if s.amount_cents > 0 { "+" } else { "-" }
    )
}

/// Nom lisible tiré d'un libellé bancaire (« PRLV SEPA NETFLIX » → « Netflix »,
/// « VIR INST VERS COMPTE JOINT » → « Virement vers compte joint »).
pub fn pretty_label(stem: &str) -> String {
    // Paiements : le nom du marchand suit le préfixe.
    const DROP: [&str; 9] = [
        "PRLV SEPA ",
        "PRLV ",
        "PRELEVEMENT SEPA ",
        "PRELEVEMENT ",
        "CB ",
        "CARTE ",
        "ECH ",
        "PAIEMENT CB ",
        "PAIEMENT ",
    ];
    // Virements : on garde « Virement », sans le jargon bancaire.
    const TRANSFER: [&str; 7] = [
        "VIR SEPA ",
        "VIR INST ",
        "VIR PERMANENT ",
        "VIREMENT SEPA ",
        "VIREMENT PERMANENT ",
        "VIREMENT ",
        "VIR ",
    ];
    let s = stem.trim();
    let (prefix, rest) = if let Some(r) = DROP.iter().find_map(|p| s.strip_prefix(p)) {
        ("", r)
    } else if let Some(r) = TRANSFER.iter().find_map(|p| s.strip_prefix(p)) {
        let r = r.strip_prefix("PERMANENT ").unwrap_or(r);
        ("Virement ", r)
    } else {
        ("", s)
    };
    let lower = rest.trim().to_lowercase();
    if lower.is_empty() {
        return stem.to_string();
    }
    let lower = with_accents(&lower);
    if !prefix.is_empty() {
        return format!("{prefix}{lower}");
    }
    let mut c = lower.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => stem.to_string(),
    }
}

/// Les relevés écrivent sans accents : on rend ceux des mots les plus courants
/// des libellés (« Echeance pret » → « Échéance prêt »).
fn with_accents(s: &str) -> String {
    const WORDS: [(&str, &str); 12] = [
        ("echeance", "échéance"),
        ("pret", "prêt"),
        ("credit", "crédit"),
        ("electricite", "électricité"),
        ("telephone", "téléphone"),
        ("impots", "impôts"),
        ("impot", "impôt"),
        ("tresor", "trésor"),
        ("societe", "société"),
        ("generale", "générale"),
        ("epargne", "épargne"),
        ("regie", "régie"),
    ];
    s.split(' ')
        .map(|w| {
            WORDS
                .iter()
                .find(|(from, _)| *from == w)
                .map_or(w.to_string(), |(_, to)| to.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Met la majuscule aux prénoms connus du foyer (« Virement de robin » →
/// « Virement de Robin »). Comparaison sans accents ni casse.
pub fn with_names(label: &str, names: &[String]) -> String {
    let norm = |w: &str| crate::finance::categorize::normalize(w);
    label
        .split(' ')
        .map(|w| {
            names
                .iter()
                .find(|n| !n.is_empty() && norm(n) == norm(w))
                .cloned()
                .unwrap_or_else(|| w.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Séries détectées qui ne sont couvertes par aucune opération permanente,
/// ni écartées, sous forme d'opérations préremplies.
pub fn suggestions(
    series: &[Series],
    orders: &[StandingOrder],
    dismissed: &[String],
) -> Vec<Suggestion> {
    series
        .iter()
        .filter(|s| !orders.iter().any(|o| o.covers(s)))
        .filter(|s| !dismissed.contains(&suggestion_key(s)))
        .map(|s| {
            // Prochaine échéance au jour habituel, après la dernière vue.
            let next = s
                .last_date
                .with_day(1)
                .and_then(|d| d.checked_add_months(Months::new(1)))
                .map_or(s.last_date, |d| on_day(d, s.day));
            Suggestion {
                key: suggestion_key(s),
                order: StandingOrder {
                    account_id: s.account_id,
                    label: pretty_label(&s.label),
                    amount_cents: s.amount_cents,
                    category: Some(s.category).filter(|c| *c != OpCategory::Inconnu),
                    frequency: Frequency::Mensuelle,
                    first_date: next,
                    match_label: s.label.clone(),
                    ..Default::default()
                },
                months: s.months,
                last_date: s.last_date,
            }
        })
        .collect()
}

/// Contrôles d'une opération en cours de saisie : des avertissements, jamais bloquants.
pub fn checks(o: &StandingOrder, today: NaiveDate) -> Vec<String> {
    let mut out = vec![];
    let n = normalize(&o.label);
    let income_words = [
        "SALAIRE",
        "PAIE",
        "PENSION",
        "RETRAITE",
        "CAF",
        "ALLOCATION",
        "LOYER RECU",
    ];
    if o.amount_cents < 0 && income_words.iter().any(|w| n.contains(w)) {
        out.push(
            "C'est une entrée d'argent ? Choisis « Je reçois » plutôt que « Je paie ».".into(),
        );
    }
    if o.amount_cents.abs() >= 1_000_000 {
        out.push("Plus de 10 000 € à chaque échéance : vérifie le montant.".into());
    }
    if o.end_date.is_some_and(|e| e < today) {
        out.push("La date de fin est passée : l'opération ne sera plus prévue.".into());
    }
    if o.frequency != Frequency::Mensuelle && o.amount_cents.abs() < 2_000 {
        out.push(format!(
            "Moins de 20 € {} : c'est peut-être une opération mensuelle.",
            match o.frequency {
                Frequency::Annuelle => "par an",
                _ => "par échéance",
            }
        ));
    }
    out
}

/// Libellé sans numéros, comme le détecteur le compare.
pub fn stem_of(o: &Operation) -> String {
    label_stem(&o.full_label())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn taxe() -> StandingOrder {
        StandingOrder {
            id: 1,
            account_id: 1,
            label: "Taxe foncière".into(),
            amount_cents: -120_000,
            frequency: Frequency::Annuelle,
            first_date: d("2025-10-15"),
            match_label: "DGFIP".into(),
            ..Default::default()
        }
    }

    #[test]
    fn calendar_quarterly_annual_and_month_ends() {
        let t = taxe();
        assert_eq!(t.next_due(d("2026-12-07")), Some(d("2027-10-15")));
        assert_eq!(t.next_due(d("2026-10-15")), Some(d("2026-10-15")));
        assert_eq!(t.monthly_cents(), -10_000);
        assert_eq!(t.yearly_cents(), -120_000);
        let q = StandingOrder {
            frequency: Frequency::Trimestrielle,
            first_date: d("2026-01-31"),
            amount_cents: -9_000,
            ..Default::default()
        };
        // Le 31 tombe au dernier jour des mois plus courts, sans dériver.
        assert_eq!(
            q.occurrences(d("2026-01-01"), d("2026-12-31")),
            vec![
                d("2026-01-31"),
                d("2026-04-30"),
                d("2026-07-31"),
                d("2026-10-31")
            ]
        );
        assert_eq!(q.monthly_cents(), -3_000);
        // Date de fin, suspension.
        let mut m = StandingOrder {
            first_date: d("2026-01-05"),
            end_date: Some(d("2026-03-31")),
            amount_cents: -90_000,
            ..Default::default()
        };
        assert_eq!(m.occurrences(d("2025-01-01"), d("2027-01-01")).len(), 3);
        assert_eq!(m.next_due(d("2026-04-01")), None);
        assert!(!m.is_active(d("2026-04-01")));
        m.end_date = None;
        m.paused = true;
        assert_eq!(m.next_due(d("2026-04-01")), None);
        assert!(!m.is_active(d("2026-04-01")));
        // Avant la première échéance : rien avant elle.
        assert!(
            taxe()
                .occurrences(d("2020-01-01"), d("2025-10-14"))
                .is_empty()
        );
    }

    #[test]
    fn matching_and_suggestions() {
        let op = Operation {
            account_id: 1,
            date: d("2026-10-14"),
            label: "PRLV SEPA DGFIP IMPOT FONCIER 123".into(),
            counterparty: None,
            amount_cents: -118_000,
            category: None,
            splits: vec![],
            split: None,
        };
        let t = taxe();
        assert!(t.matches(&op));
        assert!(t.paid(d("2026-10-15"), std::slice::from_ref(&op), d("2026-12-01")));
        assert!(!t.paid(d("2027-10-15"), std::slice::from_ref(&op), d("2026-12-01")));
        assert_eq!(
            t.last_seen(std::slice::from_ref(&op)),
            Some(d("2026-10-14"))
        );
        let series = vec![
            Series {
                account_id: 1,
                label: "PRLV SEPA NETFLIX".into(),
                amount_cents: -1_399,
                day: 12,
                months: 6,
                last_date: d("2026-11-12"),
                category: OpCategory::Inconnu,
            },
            Series {
                account_id: 1,
                label: "PRLV DGFIP MENSUALISATION".into(),
                amount_cents: -30_000,
                day: 15,
                months: 6,
                last_date: d("2026-11-15"),
                category: OpCategory::Inconnu,
            },
        ];
        let s = suggestions(&series, &[t], &[]);
        // Une taxe annuelle ne couvre pas une mensualisation au même libellé.
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].order.label, "Netflix");
        let monthly = StandingOrder {
            account_id: 1,
            label: "Impôt".into(),
            amount_cents: -30_000,
            first_date: d("2026-01-15"),
            ..Default::default()
        };
        assert_eq!(suggestions(&series, &[monthly], &[]).len(), 1);
        // Même montant à 2 %, autre jour, un mot commun : couverte.
        let netflix = StandingOrder {
            account_id: 1,
            label: "Abonnement".into(),
            match_label: "NETFLIX ABONNEMENT".into(),
            amount_cents: -1_400,
            first_date: d("2026-01-25"),
            ..Default::default()
        };
        assert!(netflix.covers(&series[0]));
        assert_eq!(s[0].order.first_date, d("2026-12-12"));
        assert_eq!(s[0].order.category, None);
        assert!(suggestions(&series[..1], &[], &[s[0].key.clone()]).is_empty());
        assert_eq!(
            pretty_label("VIR INST VERS COMPTE JOINT"),
            "Virement vers compte joint"
        );
        assert_eq!(
            pretty_label("VIR PERMANENT VERS LIVRET"),
            "Virement vers livret"
        );
        assert_eq!(pretty_label("PRELEVEMENT ECHEANCE PRET"), "Échéance prêt");
        assert_eq!(pretty_label("VIREMENT DE LEA"), "Virement de lea");
        assert_eq!(
            with_names("Virement de lea", &["Léa".to_string(), "Robin".to_string()]),
            "Virement de Léa"
        );
    }

    #[test]
    fn label_matches_words_in_any_order() {
        let n = normalize("PRELEVEMENT DE LBP CREDIT IMMO");
        assert!(label_matches(
            &n,
            "PRLV SEPA LBP CREDIT IMMO ECH/071226 ID FR12ZZZ"
        ));
        assert!(label_matches(
            &n,
            "PRELEVEMENT DE LBP CREDIT IMMOBILIER 0042"
        ));
        assert!(!label_matches(&n, "PRLV SEPA LBP ASSURANCE"));
        // Un mot coupé par un numéro (« PRLV SEPA 123 SPOTIFY ») ne gêne plus.
        assert!(label_matches(
            "PRLV SEPA SPOTIFY AB",
            "PRLV SEPA 1234567 SPOTIFY AB"
        ));
        assert!(label_matches("ORANGE", "PRLV SEPA ORANGE SA"));
        assert!(!label_matches("", "ORANGE"));
        // Que des mots génériques, dans un autre ordre : rien de distinctif.
        assert!(!label_matches("SEPA PRLV", "PRLV SEPA NETFLIX"));
    }
}
