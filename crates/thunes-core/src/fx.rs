//! Comptes en devises : conversion en euros avec les taux de référence de la BCE.
//!
//! Règle unique : un compte en devise garde ses montants dans sa devise
//! (valeurs, versements, opérations : ce que disent la banque et les relevés).
//! Tous les calculs du foyer (patrimoine, budget, projections…) les reçoivent
//! convertis en euros par le magasin (`Store::all_valuations`,
//! `Store::operations_since`, `Store::all_operation_rows`) :
//! - un montant daté est converti au taux BCE de sa date (dernier taux publié
//!   à cette date : pas de taux le week-end ni les jours fériés TARGET) ;
//! - la dernière valeur connue d'un compte est convertie au dernier taux
//!   publié, pour que le patrimoine du jour suive le cours de la devise.
//!
//! Source : <https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html>
//! (taux publiés vers 16 h, heure de Francfort, « à titre d'information »).

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use serde::Serialize;

use crate::model::{Account, AccountKind, Cents};

/// Page officielle des taux de référence de la BCE (citée dans les aides).
pub const SOURCE_URL: &str = "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html";

/// Devises publiées par la BCE (29 au 06/12/2026, liste lue sur
/// <https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml>) : code, nom, symbole.
pub const CURRENCIES: &[(&str, &str, &str)] = &[
    ("USD", "dollar américain", "$"),
    ("GBP", "livre sterling", "£"),
    ("CHF", "franc suisse", "CHF"),
    ("CAD", "dollar canadien", "CA$"),
    ("JPY", "yen japonais", "¥"),
    ("AUD", "dollar australien", "A$"),
    ("NZD", "dollar néo-zélandais", "NZ$"),
    ("SEK", "couronne suédoise", "kr SE"),
    ("NOK", "couronne norvégienne", "kr NO"),
    ("DKK", "couronne danoise", "kr DK"),
    ("ISK", "couronne islandaise", "kr IS"),
    ("PLN", "zloty polonais", "zł"),
    ("CZK", "couronne tchèque", "Kč"),
    ("HUF", "forint hongrois", "Ft"),
    ("RON", "leu roumain", "lei"),
    ("TRY", "livre turque", "₺"),
    ("CNY", "yuan chinois", "CN¥"),
    ("HKD", "dollar de Hong Kong", "HK$"),
    ("SGD", "dollar de Singapour", "S$"),
    ("KRW", "won sud-coréen", "₩"),
    ("INR", "roupie indienne", "₹"),
    ("IDR", "roupie indonésienne", "Rp"),
    ("MYR", "ringgit malaisien", "RM"),
    ("PHP", "peso philippin", "₱"),
    ("THB", "baht thaïlandais", "฿"),
    ("ILS", "shekel israélien", "₪"),
    ("BRL", "réal brésilien", "R$"),
    ("MXN", "peso mexicain", "MX$"),
    ("ZAR", "rand sud-africain", "R"),
];

pub fn is_known(code: &str) -> bool {
    code == "EUR" || CURRENCIES.iter().any(|(c, _, _)| *c == code)
}

pub fn is_foreign(code: &str) -> bool {
    !code.is_empty() && code != "EUR"
}

/// Types de comptes qui peuvent être tenus dans une autre devise que l'euro :
/// compte courant ou d'épargne à l'étranger (Wise, Revolut, banque suisse…),
/// compte-titres chez un courtier étranger, autre placement. Les livrets
/// réglementés, PEA, assurances vie, PER, crédits et biens restent en euros ;
/// les cryptos ont leur propre suivi en euros.
pub fn allows_currency(kind: AccountKind) -> bool {
    matches!(
        kind,
        AccountKind::CompteCourant
            | AccountKind::AutreLivret
            | AccountKind::Cto
            | AccountKind::Autre
    )
}

/// Taux BCE : unités de devise pour 1 €, par devise et par jour.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FxTable {
    pub rates: BTreeMap<String, BTreeMap<NaiveDate, f64>>,
}

impl FxTable {
    pub fn insert(&mut self, currency: &str, date: NaiveDate, rate: f64) {
        if rate > 0.0 && rate.is_finite() {
            self.rates
                .entry(currency.to_owned())
                .or_default()
                .insert(date, rate);
        }
    }

    /// Taux applicable à une date : le dernier publié ce jour-là ou avant,
    /// sinon (date antérieure à tous les taux connus) le premier connu.
    pub fn rate(&self, currency: &str, date: NaiveDate) -> Option<(NaiveDate, f64)> {
        if !is_foreign(currency) {
            return Some((date, 1.0));
        }
        let s = self.rates.get(currency)?;
        s.range(..=date)
            .next_back()
            .or_else(|| s.iter().next())
            .map(|(d, r)| (*d, *r))
    }

    /// Dernier taux connu.
    pub fn latest(&self, currency: &str) -> Option<(NaiveDate, f64)> {
        self.rates
            .get(currency)?
            .iter()
            .next_back()
            .map(|(d, r)| (*d, *r))
    }

    /// Montant en devise → centimes d'euro, au taux de la date.
    pub fn to_eur(&self, cents: Cents, currency: &str, date: NaiveDate) -> Option<Cents> {
        self.rate(currency, date)
            .map(|(_, r)| (cents as f64 / r).round() as Cents)
    }

    /// Centimes d'euro → montant en devise, au taux de la date.
    pub fn from_eur(&self, eur_cents: Cents, currency: &str, date: NaiveDate) -> Option<Cents> {
        self.rate(currency, date)
            .map(|(_, r)| (eur_cents as f64 * r).round() as Cents)
    }

    /// Euros pour 1 unité de devise à une date.
    pub fn eur_per_unit(&self, currency: &str, date: NaiveDate) -> Option<f64> {
        self.rate(currency, date).map(|(_, r)| 1.0 / r)
    }
}

/// Effet de change sur une période : ce que la variation du cours de la devise
/// a fait gagner ou perdre en euros, à montant en devise inchangé.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FxEffect {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Gain (+) ou perte (−) en centimes d'euro dû au change.
    pub cents: Cents,
    /// Taux (unités pour 1 €) au début et à la fin.
    pub rate_from: f64,
    pub rate_to: f64,
    /// Variation de la devise face à l'euro (+ : la devise s'est appréciée).
    pub currency_change: f64,
}

/// Effet de change entre `from` et `to` d'un avoir en devise décrit par ses
/// valeurs successives (`points`, montants en devise, dans n'importe quel ordre).
/// À chaque nouveau taux, le montant détenu la veille (dernière valeur connue)
/// gagne ou perd la variation : effet = Σ montant détenu × (variation des euros pour 1 unité).
pub fn effect(
    points: &[(NaiveDate, Cents)],
    fx: &FxTable,
    currency: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Option<FxEffect> {
    if !is_foreign(currency) || from >= to {
        return None;
    }
    let mut pts: Vec<(NaiveDate, Cents)> = points.to_vec();
    pts.sort_by_key(|p| p.0);
    let first_point = pts.first()?.0;
    let from = from.max(first_point);
    if from >= to {
        return None;
    }
    let series = fx.rates.get(currency)?;
    let (_, rate_from) = fx.rate(currency, from)?;
    let (_, rate_to) = fx.rate(currency, to)?;
    let held = |d: NaiveDate| {
        pts.iter()
            .take_while(|p| p.0 <= d)
            .last()
            .map_or(0, |p| p.1)
    };
    let mut total = 0.0;
    let mut prev_e = 1.0 / rate_from;
    for (d, r) in series.range((from + Days::new(1))..=to) {
        let e = 1.0 / r;
        // Montant détenu juste avant la publication du nouveau taux.
        total += held(*d - Days::new(1)) as f64 * (e - prev_e);
        prev_e = e;
    }
    Some(FxEffect {
        from,
        to,
        cents: total.round() as Cents,
        rate_from,
        rate_to,
        currency_change: rate_from / rate_to - 1.0,
    })
}

/// Un compte en devise, pour la fiche et le résumé du patrimoine.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ForeignAccount {
    pub account_id: i64,
    pub name: String,
    pub currency: String,
    /// Dernière valeur connue, en devise, et sa date.
    pub native_cents: Option<Cents>,
    pub value_date: Option<NaiveDate>,
    /// Même valeur au dernier taux BCE connu (None : aucun taux).
    pub eur_cents: Option<Cents>,
    /// Effet de change sur les 12 derniers mois (ou depuis la première valeur).
    pub effect_12m: Option<FxEffect>,
}

/// Exposition à une devise : total de tous les comptes tenus dans cette devise.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CurrencyExposure {
    pub currency: String,
    pub name: String,
    pub native_cents: Cents,
    pub eur_cents: Option<Cents>,
    pub effect_12m_cents: Option<Cents>,
    /// Dernier taux (unités pour 1 €) et sa date.
    pub rate: Option<f64>,
    pub rate_date: Option<NaiveDate>,
    /// Variation de la devise face à l'euro sur 12 mois.
    pub change_12m: Option<f64>,
    pub accounts: Vec<ForeignAccount>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct FxSummary {
    pub exposures: Vec<CurrencyExposure>,
    /// Devises sans aucun taux : leurs comptes sont comptés à 0 € dans le patrimoine.
    pub missing_rates: Vec<String>,
    /// Date du dernier taux enregistré, toutes devises confondues.
    pub latest_rate_date: Option<NaiveDate>,
    pub source_url: &'static str,
}

pub fn name(code: &str) -> &'static str {
    if code == "EUR" {
        return "euro";
    }
    CURRENCIES
        .iter()
        .find(|(c, _, _)| *c == code)
        .map_or("devise", |(_, n, _)| n)
}

/// Résumé des comptes en devise. `native` : valeurs en devise de chaque compte (date, montant).
pub fn summarize(
    accounts: &[Account],
    native: &BTreeMap<i64, Vec<(NaiveDate, Cents)>>,
    fx: &FxTable,
    today: NaiveDate,
) -> FxSummary {
    let mut by_cur: BTreeMap<String, Vec<ForeignAccount>> = BTreeMap::new();
    for a in accounts
        .iter()
        .filter(|a| !a.archived && is_foreign(&a.currency))
    {
        let pts = native.get(&a.id).cloned().unwrap_or_default();
        let last = pts.iter().max_by_key(|p| p.0).copied();
        let year_ago = today.checked_sub_days(Days::new(365)).unwrap_or(today);
        by_cur
            .entry(a.currency.clone())
            .or_default()
            .push(ForeignAccount {
                account_id: a.id,
                name: a.name.clone(),
                currency: a.currency.clone(),
                native_cents: last.map(|p| p.1),
                value_date: last.map(|p| p.0),
                eur_cents: last.and_then(|p| {
                    fx.latest(&a.currency)
                        .map(|(_, r)| (p.1 as f64 / r).round() as Cents)
                }),
                effect_12m: effect(&pts, fx, &a.currency, year_ago, today),
            });
    }
    let mut missing = vec![];
    let exposures = by_cur
        .into_iter()
        .map(|(cur, accounts)| {
            let latest = fx.latest(&cur);
            if latest.is_none() {
                missing.push(cur.clone());
            }
            let year_ago = today.checked_sub_days(Days::new(365)).unwrap_or(today);
            let change =
                latest.and_then(|(_, r)| fx.rate(&cur, year_ago).map(|(_, r0)| r0 / r - 1.0));
            let effects: Vec<Cents> = accounts
                .iter()
                .filter_map(|a| a.effect_12m.as_ref().map(|e| e.cents))
                .collect();
            CurrencyExposure {
                name: name(&cur).to_owned(),
                native_cents: accounts.iter().filter_map(|a| a.native_cents).sum(),
                eur_cents: latest.map(|_| accounts.iter().filter_map(|a| a.eur_cents).sum()),
                effect_12m_cents: (!effects.is_empty()).then(|| effects.iter().sum()),
                rate: latest.map(|l| l.1),
                rate_date: latest.map(|l| l.0),
                change_12m: change,
                currency: cur,
                accounts,
            }
        })
        .collect();
    FxSummary {
        exposures,
        missing_rates: missing,
        latest_rate_date: fx
            .rates
            .values()
            .filter_map(|s| s.keys().next_back().copied())
            .max(),
        source_url: SOURCE_URL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn table() -> FxTable {
        let mut t = FxTable::default();
        // Taux réels BCE (USD pour 1 €).
        t.insert("USD", d("2026-12-03"), 1.0957);
        t.insert("USD", d("2026-12-04"), 1.0801);
        t
    }

    #[test]
    fn converts_with_the_last_published_rate() {
        let t = table();
        // Samedi : taux du vendredi.
        assert_eq!(
            t.rate("USD", d("2026-12-05")),
            Some((d("2026-12-04"), 1.0801))
        );
        assert_eq!(t.to_eur(1_080_10, "USD", d("2026-12-05")), Some(1_000_00));
        // Avant le premier taux : le premier connu.
        assert_eq!(t.rate("USD", d("2020-01-01")).unwrap().1, 1.0957);
        assert_eq!(t.to_eur(500, "EUR", d("2020-01-01")), Some(500));
        assert_eq!(t.to_eur(500, "GBP", d("2020-01-01")), None);
        assert_eq!(t.from_eur(1_000_00, "USD", d("2026-12-04")), Some(1_080_10));
    }

    #[test]
    fn fx_effect_of_a_constant_holding() {
        let mut t = FxTable::default();
        t.insert("USD", d("2026-01-02"), 1.25); // 1 $ = 0,80 €
        t.insert("USD", d("2026-06-01"), 1.00); // 1 $ = 1,00 €
        let pts = [(d("2026-01-01"), 10_000_00)];
        let e = effect(&pts, &t, "USD", d("2026-01-01"), d("2026-12-01")).unwrap();
        // 10 000 $ : de 8 000 € à 10 000 € sans rien faire.
        assert_eq!(e.cents, 2_000_00);
        assert!((e.currency_change - 0.25).abs() < 1e-9);
        assert!(effect(&pts, &t, "EUR", d("2026-01-01"), d("2026-12-01")).is_none());
    }

    #[test]
    fn fx_effect_follows_the_amount_held() {
        let mut t = FxTable::default();
        t.insert("USD", d("2026-01-01"), 1.25);
        t.insert("USD", d("2026-03-01"), 1.00);
        t.insert("USD", d("2026-05-01"), 1.25);
        // 1 000 $ jusqu'en avril, puis 3 000 $.
        let pts = [(d("2026-01-01"), 1_000_00), (d("2026-04-01"), 3_000_00)];
        let e = effect(&pts, &t, "USD", d("2026-01-01"), d("2026-06-01")).unwrap();
        // +200 € (1 000 $ de 0,80 à 1,00) puis −600 € (3 000 $ de 1,00 à 0,80).
        assert_eq!(e.cents, -400_00);
    }

    #[test]
    fn summary_groups_by_currency() {
        let t = table();
        let acc = |id, cur: &str| Account {
            id,
            name: format!("c{id}"),
            institution: String::new(),
            kind: AccountKind::CompteCourant,
            currency: cur.into(),
            archived: false,
            created_at: String::new(),
            link_id: None,
        };
        let accounts = vec![acc(1, "USD"), acc(2, "USD"), acc(3, "EUR"), acc(4, "CHF")];
        let mut native = BTreeMap::new();
        native.insert(1, vec![(d("2026-12-01"), 1_080_10)]);
        native.insert(2, vec![(d("2026-12-01"), 1_080_10)]);
        native.insert(4, vec![(d("2026-12-01"), 100_00)]);
        let s = summarize(&accounts, &native, &t, d("2026-12-06"));
        assert_eq!(s.exposures.len(), 2);
        let usd = s.exposures.iter().find(|e| e.currency == "USD").unwrap();
        assert_eq!(usd.native_cents, 2_160_20);
        assert_eq!(usd.eur_cents, Some(2_000_00));
        assert_eq!(s.missing_rates, vec!["CHF".to_owned()]);
    }
}
