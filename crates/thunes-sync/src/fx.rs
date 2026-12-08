//! European Central Bank reference exchange rates (official source).
//!
//! ECB data portal API, no key needed:
//! `https://data-api.ecb.europa.eu/service/data/EXR/D.USD+GBP.EUR.SP00.A?format=csvdata`
//! (EXR series: D = daily, currency, EUR = against the euro, SP00 = reference
//! rate, A = average). A rate reads "€1 = $1.0801". Rates are
//! published around 4 pm (Frankfurt time) on every TARGET business day: neither on
//! weekends nor on TARGET holidays.

use std::collections::BTreeMap;

use chrono::NaiveDate;

use crate::error::{Result, SyncError};

pub const ECB_DATA: &str = "https://data-api.ecb.europa.eu";
const SERVICE: &str = "BCE (taux de change)";

/// Rates read, per currency: currency units per €1, per day.
pub type Rates = BTreeMap<String, BTreeMap<NaiveDate, f64>>;

/// Downloads the rates of `currencies` since `from` (inclusive). A currency
/// with no rate over the period (weekend, unknown currency) returns nothing.
pub async fn fetch(origin: &str, currencies: &[String], from: NaiveDate) -> Result<Rates> {
    let wanted: Vec<String> = currencies
        .iter()
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| c.len() == 3 && c.chars().all(|ch| ch.is_ascii_alphabetic()) && c != "EUR")
        .collect();
    if wanted.is_empty() {
        return Ok(Rates::new());
    }
    let url = format!(
        "{}/service/data/EXR/D.{}.EUR.SP00.A",
        origin.trim_end_matches('/'),
        wanted.join("+")
    );
    let resp = crate::http_client()
        .get(url)
        .query(&[
            ("format", "csvdata"),
            ("detail", "dataonly"),
            ("startPeriod", &from.to_string()),
        ])
        .send()
        .await
        .map_err(|e| SyncError::Network {
            service: SERVICE,
            detail: e.to_string(),
        })?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| SyncError::Network {
        service: SERVICE,
        detail: e.to_string(),
    })?;
    // The ECB answers 404 when no data matches (nothing new since `from`).
    if status == 404 {
        return Ok(Rates::new());
    }
    if !(200..300).contains(&status) {
        return Err(SyncError::Http {
            service: SERVICE,
            status,
            detail: body.chars().take(300).collect(),
        });
    }
    parse_csv(&body)
}

/// Reads the `csvdata` response: columns named in the header (CURRENCY, TIME_PERIOD, OBS_VALUE).
pub fn parse_csv(body: &str) -> Result<Rates> {
    let mut lines = body.lines().filter(|l| !l.trim().is_empty());
    let Some(header) = lines.next() else {
        return Ok(Rates::new());
    };
    let cols: Vec<&str> = header
        .trim_start_matches('\u{feff}')
        .split(',')
        .map(str::trim)
        .collect();
    let idx = |name: &str| {
        cols.iter()
            .position(|c| *c == name)
            .ok_or_else(|| SyncError::Parse {
                service: SERVICE,
                detail: format!("colonne {name} absente"),
            })
    };
    let (ic, id, iv) = (idx("CURRENCY")?, idx("TIME_PERIOD")?, idx("OBS_VALUE")?);
    let mut out = Rates::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        let (Some(c), Some(d), Some(v)) = (f.get(ic), f.get(id), f.get(iv)) else {
            continue;
        };
        let (Ok(d), Ok(v)) = (d.parse::<NaiveDate>(), v.parse::<f64>()) else {
            continue;
        };
        if v > 0.0 && v.is_finite() {
            out.entry((*c).to_owned()).or_default().insert(d, v);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// Real excerpt of the ECB's response (06/12/2026).
    const SAMPLE: &str = "KEY,FREQ,CURRENCY,CURRENCY_DENOM,EXR_TYPE,EXR_SUFFIX,TIME_PERIOD,OBS_VALUE\n\
EXR.D.CHF.EUR.SP00.A,D,CHF,EUR,SP00,A,2026-12-04,0.9223\n\
EXR.D.GBP.EUR.SP00.A,D,GBP,EUR,SP00,A,2026-12-04,0.83413\n\
EXR.D.USD.EUR.SP00.A,D,USD,EUR,SP00,A,2026-12-03,1.0957\n\
EXR.D.USD.EUR.SP00.A,D,USD,EUR,SP00,A,2026-12-04,1.0801\n";

    #[test]
    fn parses_ecb_csv() {
        let r = parse_csv(SAMPLE).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r["USD"][&d("2026-12-04")], 1.0801);
        assert_eq!(r["USD"].len(), 2);
        assert_eq!(r["GBP"][&d("2026-12-04")], 0.83413);
    }

    #[tokio::test]
    async fn fetches_and_treats_404_as_nothing_new() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/service/data/EXR/D.USD+CHF.EUR.SP00.A")
            .match_query(mockito::Matcher::UrlEncoded(
                "startPeriod".into(),
                "2026-12-01".into(),
            ))
            .with_body(SAMPLE)
            .create_async()
            .await;
        server
            .mock("GET", "/service/data/EXR/D.JPY.EUR.SP00.A")
            .match_query(mockito::Matcher::Any)
            .with_status(404)
            .with_body("No results found.")
            .create_async()
            .await;
        let r = fetch(
            &server.url(),
            &["usd".into(), "CHF".into(), "EUR".into()],
            d("2026-12-01"),
        )
        .await
        .unwrap();
        assert_eq!(r["CHF"][&d("2026-12-04")], 0.9223);
        let none = fetch(&server.url(), &["JPY".into()], d("2026-12-05"))
            .await
            .unwrap();
        assert!(none.is_empty());
        assert!(
            fetch(&server.url(), &["EUR".into()], d("2026-12-05"))
                .await
                .unwrap()
                .is_empty()
        );
    }
}
