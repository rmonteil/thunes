//! Lecture des exports CSV des plateformes :
//! - Coinbase : « Relevés › Générer un rapport › Historique des transactions » ;
//! - Binance : « Historique des transactions » (Orders › Transaction History ›
//!   Generate all statements), et l'ancien export « Trade History ».

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Leg, NewTx, TxKind, is_fiat, kind_from_legs, normalize_asset};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct ParsedFile {
    pub platform: String,
    /// Format reconnu, en clair.
    pub format: String,
    pub txs: Vec<NewTx>,
    /// Lignes laissées de côté, par type (mouvements internes, monnaie…).
    pub skipped: Vec<(String, usize)>,
}

/// Reconnaît le format et lit le fichier.
pub fn parse(bytes: &[u8]) -> Result<ParsedFile> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().collect();
    let header_at = |pred: &dyn Fn(&str) -> bool| lines.iter().position(|l| pred(&l.to_lowercase()));
    if let Some(i) = header_at(&|l| l.contains("transaction type") && l.contains("timestamp")) {
        return coinbase(&lines[i..].join("\n"));
    }
    if let Some(i) = header_at(&|l| l.contains("utc_time") && l.contains("operation") && l.contains("change")) {
        return binance_statement(&lines[i..].join("\n"));
    }
    if let Some(i) = header_at(&|l| l.contains("date(utc)") && l.contains("pair") && l.contains("executed")) {
        return binance_trades(&lines[i..].join("\n"));
    }
    Err(Error::Invalid(
        "Format non reconnu. Exporte l'historique des transactions depuis Coinbase (Relevés › Générer un rapport) ou Binance (Commandes › Historique des transactions › Générer tous les relevés), au format CSV.".into(),
    ))
}

fn reader(text: &str) -> ::csv::Reader<&[u8]> {
    ::csv::ReaderBuilder::new().flexible(true).trim(::csv::Trim::All).from_reader(text.as_bytes())
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim().trim_end_matches(" UTC").trim_end_matches(" +0000");
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    for f in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M", "%d/%m/%Y %H:%M:%S", "%y-%m-%d %H:%M:%S"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, f) {
            return Some(d.and_utc());
        }
    }
    None
}

/// « €1,234.56 », « -€12.00 », « 1234,56 », « 1.2E-5 » → nombre (signe conservé).
pub fn number(s: &str) -> Option<f64> {
    let neg = s.trim_start().starts_with('-') || s.contains("-€") || s.contains("-$");
    let mut t: String = s.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | 'e' | 'E' | '-' | '+')).collect();
    t = t.trim_start_matches(['-', '+']).to_string();
    if t.is_empty() {
        return None;
    }
    if t.contains(',') && t.contains('.') {
        t = t.replace(',', "");
    } else if t.contains(',') {
        // « 1,234 » (milliers) ou « 12,5 » (décimale) : 3 chiffres après la virgule = milliers.
        let after = t.rsplit(',').next().unwrap_or("");
        t = if after.len() == 3 && t.matches(',').count() >= 1 && !t.starts_with("0,") { t.replace(',', "") } else { t.replace(',', ".") };
    }
    let v: f64 = t.parse().ok()?;
    Some(if neg { -v.abs() } else { v })
}

fn short_hash(s: &str) -> String {
    hex::encode(&Sha256::digest(s.as_bytes())[..8])
}

fn bump(skipped: &mut BTreeMap<String, usize>, what: &str) {
    *skipped.entry(what.to_string()).or_default() += 1;
}

// ------------------------------------------------------------------- Coinbase

fn coinbase(text: &str) -> Result<ParsedFile> {
    let mut rdr = reader(text);
    let head: Vec<String> = rdr.headers().map_err(|e| Error::Invalid(e.to_string()))?.iter().map(|h| h.to_lowercase()).collect();
    let col = |pred: &dyn Fn(&str) -> bool| head.iter().position(|h| pred(h));
    let i_id = col(&|h| h == "id");
    let i_ts = col(&|h| h == "timestamp").ok_or_else(|| Error::Invalid("colonne Timestamp absente".into()))?;
    let i_type = col(&|h| h == "transaction type").ok_or_else(|| Error::Invalid("colonne Transaction Type absente".into()))?;
    let i_asset = col(&|h| h == "asset").ok_or_else(|| Error::Invalid("colonne Asset absente".into()))?;
    let i_qty = col(&|h| h.starts_with("quantity")).ok_or_else(|| Error::Invalid("colonne Quantity Transacted absente".into()))?;
    let i_cur = col(&|h| h.contains("price currency"));
    let i_price = col(&|h| h.contains("price at transaction"));
    let i_sub = col(&|h| h == "subtotal");
    let i_total = col(&|h| h.starts_with("total"));
    let i_fees = col(&|h| h.starts_with("fees"));
    let i_notes = col(&|h| h == "notes");

    let notes_re = regex::Regex::new(r"(?i)(bought|sold)\s+([\d.,]+)\s+([A-Za-z0-9]+)\s+for\s+([\d.,€$]+)\s+([A-Za-z0-9]+)").unwrap();
    let convert_re = regex::Regex::new(r"(?i)converted\s+([\d.,]+)\s+([A-Za-z0-9]+)\s+to\s+([\d.,]+)\s+([A-Za-z0-9]+)").unwrap();

    let mut txs = Vec::new();
    let mut skipped = BTreeMap::new();
    for (n, rec) in rdr.records().enumerate() {
        let Ok(r) = rec else { continue };
        let get = |i: Option<usize>| i.and_then(|i| r.get(i)).unwrap_or("").to_string();
        let Some(ts) = parse_ts(&get(Some(i_ts))) else { continue };
        let ty = get(Some(i_type)).to_lowercase();
        let asset = normalize_asset(&get(Some(i_asset)));
        let qty = number(&get(Some(i_qty))).unwrap_or(0.0).abs();
        let cur = i_cur.map(|_| normalize_asset(&get(i_cur))).filter(|c| !c.is_empty()).unwrap_or_else(|| "EUR".into());
        let sub = number(&get(i_sub)).map(f64::abs);
        let total = number(&get(i_total)).map(f64::abs);
        let fees = number(&get(i_fees)).map(f64::abs).unwrap_or(0.0);
        let price = number(&get(i_price)).map(f64::abs);
        let notes = get(i_notes);
        let id = i_id.map(|_| get(i_id)).filter(|s| !s.is_empty()).unwrap_or_else(|| format!("l{n}-{}", short_hash(&r.iter().collect::<Vec<_>>().join(","))));
        let eur = |v: Option<f64>| if cur == "EUR" { v.map(|x| (x * 100.0).round() as i64) } else { None };

        let is_buy = ty.contains("buy");
        let is_sell = ty.contains("sell");
        let (kind, legs, eur_cents): (TxKind, Vec<Leg>, Option<i64>) = if ty.contains("convert") {
            let Some(c) = convert_re.captures(&notes) else {
                bump(&mut skipped, "Conversion illisible");
                continue;
            };
            let (q1, a1, q2, a2) = (number(&c[1]).unwrap_or(0.0), &c[2], number(&c[3]).unwrap_or(0.0), &c[4]);
            let legs = vec![Leg::new(a1, -q1.abs()), Leg::new(a2, q2.abs())];
            (kind_from_legs(&legs).unwrap_or(TxKind::Trade), legs, eur(sub))
        } else if is_buy || is_sell {
            let (base, bq, quote, qq) = match notes_re.captures(&notes) {
                Some(c) if !is_fiat(&normalize_asset(&c[5])) => {
                    (normalize_asset(&c[3]), number(&c[2]).unwrap_or(qty).abs(), normalize_asset(&c[5]), number(&c[4]).unwrap_or(0.0).abs())
                }
                _ => (asset.clone(), qty, cur.clone(), sub.or(total.map(|t| if is_buy { t - fees } else { t + fees })).unwrap_or(0.0)),
            };
            let sign = if is_buy { 1.0 } else { -1.0 };
            let mut legs = vec![Leg::new(&base, sign * bq), Leg::new(&quote, -sign * qq)];
            if fees > 0.0 {
                legs.push(Leg::fee(&cur, fees));
            }
            let kind = kind_from_legs(&legs).unwrap_or(if is_buy { TxKind::Buy } else { TxKind::Sell });
            (kind, legs, eur(sub.or(total)))
        } else if ty == "send" || ty.contains("withdrawal") && !is_fiat(&asset) && !ty.contains("pro ") && !ty.contains("exchange") {
            if is_fiat(&asset) {
                bump(&mut skipped, "Retrait d'euros");
                continue;
            }
            (TxKind::Withdrawal, vec![Leg::new(&asset, -qty)], eur(sub.or(total)))
        } else if ty == "receive" || ty == "deposit" && !is_fiat(&asset) {
            (TxKind::Deposit, vec![Leg::new(&asset, qty)], eur(sub.or(total)))
        } else if ["reward", "income", "earn", "inflation", "airdrop", "incentive", "rebate", "learning"].iter().any(|k| ty.contains(k)) {
            (TxKind::Reward, vec![Leg::new(&asset, qty)], eur(sub.or(total)))
        } else {
            let what = if is_fiat(&asset) { "Mouvement d'euros".to_string() } else { format!("Interne : {}", get(Some(i_type))) };
            bump(&mut skipped, &what);
            continue;
        };
        if qty == 0.0 && legs.iter().all(|l| l.qty == 0.0) {
            continue;
        }
        let _ = price;
        txs.push(NewTx {
            platform: "coinbase".into(),
            external_id: id,
            ts,
            kind,
            legs,
            eur_cents,
            label: if notes.is_empty() { get(Some(i_type)) } else { notes.clone() },
        });
    }
    Ok(ParsedFile {
        platform: "coinbase".into(),
        format: "Historique des transactions Coinbase".into(),
        txs,
        skipped: skipped.into_iter().collect(),
    })
}

/// Cours en euros contenus dans un export (colonne « Price at Transaction » de Coinbase,
/// achats et ventes contre des euros).
pub fn embedded_prices(txs: &[NewTx]) -> Vec<(String, chrono::NaiveDate, f64)> {
    let mut out = Vec::new();
    for t in txs {
        if !matches!(t.kind, TxKind::Buy | TxKind::Sell) {
            continue;
        }
        let main: Vec<&Leg> = t.legs.iter().filter(|l| !l.fee).collect();
        let eur = main.iter().find(|l| l.asset == "EUR").map(|l| l.qty.abs());
        let crypto: Vec<&&Leg> = main.iter().filter(|l| !is_fiat(&l.asset)).collect();
        if let (Some(eur), [c]) = (eur, crypto.as_slice())
            && c.qty.abs() > 0.0
        {
            out.push((c.asset.clone(), t.ts.date_naive(), eur / c.qty.abs()));
        }
    }
    out
}

// -------------------------------------------------------------------- Binance

/// Opérations internes à Binance (entre portefeuilles, épargne) : sans effet.
const BINANCE_INTERNAL: &[&str] = &[
    "transfer between",
    "subscription",
    "redemption",
    "savings purchase",
    "savings principal",
    "staking purchase",
    "pos savings purchase",
    "transfer_in",
    "transfer_out",
    "main and funding",
    "funding account",
    "to spot",
    "from spot",
    "margin",
    "isolated",
    "futures",
    "launchpool subscription",
];

const BINANCE_REWARD: &[&str] = &[
    "interest", "reward", "distribution", "airdrop", "commission", "cashback", "rebate", "kickback", "bonus", "mining", "crypto box", "launchpool", "megadrop", "voucher",
];

fn binance_statement(text: &str) -> Result<ParsedFile> {
    let mut rdr = reader(text);
    let head: Vec<String> = rdr.headers().map_err(|e| Error::Invalid(e.to_string()))?.iter().map(|h| h.to_lowercase()).collect();
    let col = |name: &str| head.iter().position(|h| h == name).ok_or_else(|| Error::Invalid(format!("colonne {name} absente")));
    let (i_ts, i_acc, i_op, i_coin, i_change) = (col("utc_time")?, col("account")?, col("operation")?, col("coin")?, col("change")?);
    let i_remark = head.iter().position(|h| h == "remark");

    let mut txs = Vec::new();
    let mut skipped = BTreeMap::new();
    // Lignes d'échange regroupées par seconde.
    let mut groups: BTreeMap<DateTime<Utc>, Vec<(Leg, String)>> = BTreeMap::new();
    for (n, rec) in rdr.records().enumerate() {
        let Ok(r) = rec else { continue };
        let Some(ts) = parse_ts(r.get(i_ts).unwrap_or("")) else { continue };
        let op_raw = r.get(i_op).unwrap_or("").to_string();
        let op = op_raw.to_lowercase();
        let account = r.get(i_acc).unwrap_or("").to_lowercase();
        let coin = normalize_asset(r.get(i_coin).unwrap_or(""));
        let Some(change) = number(r.get(i_change).unwrap_or("")) else { continue };
        if change == 0.0 || coin.is_empty() {
            continue;
        }
        if account.contains("futures") || account.contains("margin") || account.contains("option") {
            bump(&mut skipped, "Futures / marge (non pris en charge)");
            continue;
        }
        let id = format!("st-{}-{n}-{}", ts.timestamp(), short_hash(&format!("{op}|{coin}|{change}")));
        let remark = i_remark.and_then(|i| r.get(i)).unwrap_or("").to_string();
        let label = if remark.is_empty() { op_raw.clone() } else { format!("{op_raw} · {remark}") };
        if BINANCE_INTERNAL.iter().any(|k| op.contains(k)) {
            bump(&mut skipped, &format!("Interne : {op_raw}"));
            continue;
        }
        if op.contains("fiat") || (is_fiat(&coin) && (op == "deposit" || op == "withdraw")) {
            bump(&mut skipped, "Dépôt ou retrait d'euros");
            continue;
        }
        let single = |kind, legs| NewTx { platform: "binance".into(), external_id: id.clone(), ts, kind, legs, eur_cents: None, label: label.clone() };
        if op == "deposit" || op.contains("crypto deposit") {
            txs.push(single(TxKind::Deposit, vec![Leg::new(&coin, change.abs())]));
        } else if op == "withdraw" || op.contains("crypto withdraw") {
            txs.push(single(TxKind::Withdrawal, vec![Leg::new(&coin, -change.abs())]));
        } else if op.contains("card spending") || op.contains("card payment") {
            if is_fiat(&coin) {
                continue;
            }
            txs.push(single(TxKind::Spend, vec![Leg::new(&coin, change)]));
        } else if BINANCE_REWARD.iter().any(|k| op.contains(k)) && change > 0.0 && !op.contains("transaction") {
            txs.push(single(TxKind::Reward, vec![Leg::new(&coin, change)]));
        } else {
            let leg = if op.contains("fee") { Leg::fee(&coin, change) } else { Leg::new(&coin, change) };
            groups.entry(ts).or_default().push((leg, op_raw.clone()));
        }
    }
    for (ts, lines) in groups {
        let legs: Vec<Leg> = lines.iter().map(|(l, _)| l.clone()).collect();
        let Some(kind) = kind_from_legs(&legs) else {
            bump(&mut skipped, "Mouvement d'euros seul");
            continue;
        };
        let mut ops: Vec<&str> = lines.iter().map(|(_, o)| o.as_str()).collect();
        ops.dedup();
        let legs_desc = super::fingerprint("binance", ts, &legs);
        txs.push(NewTx {
            platform: "binance".into(),
            external_id: format!("st-{}-{}", ts.timestamp(), short_hash(&legs_desc)),
            ts,
            kind,
            eur_cents: legs.iter().find(|l| l.asset == "EUR" && !l.fee).map(|l| (l.qty.abs() * 100.0).round() as i64),
            legs,
            label: ops.join(" + "),
        });
    }
    txs.sort_by_key(|t| t.ts);
    Ok(ParsedFile {
        platform: "binance".into(),
        format: "Historique des transactions Binance".into(),
        txs,
        skipped: skipped.into_iter().collect(),
    })
}

/// « 0.0123BTC » → (0.0123, « BTC »).
fn qty_asset(s: &str) -> Option<(f64, String)> {
    let s = s.trim().replace(',', "");
    let split = s.find(|c: char| c.is_ascii_alphabetic())?;
    let (q, a) = s.split_at(split);
    Some((q.parse().ok()?, normalize_asset(a)))
}

fn binance_trades(text: &str) -> Result<ParsedFile> {
    let mut rdr = reader(text);
    let head: Vec<String> = rdr.headers().map_err(|e| Error::Invalid(e.to_string()))?.iter().map(|h| h.to_lowercase()).collect();
    let col = |name: &str| head.iter().position(|h| h.starts_with(name)).ok_or_else(|| Error::Invalid(format!("colonne {name} absente")));
    let (i_ts, i_side, i_exec, i_amount, i_fee) = (col("date")?, col("side")?, col("executed")?, col("amount")?, col("fee")?);
    let mut txs = Vec::new();
    for (n, rec) in rdr.records().enumerate() {
        let Ok(r) = rec else { continue };
        let Some(ts) = parse_ts(r.get(i_ts).unwrap_or("")) else { continue };
        let buy = r.get(i_side).unwrap_or("").eq_ignore_ascii_case("buy");
        let (Some((eq, ea)), Some((aq, aa))) = (qty_asset(r.get(i_exec).unwrap_or("")), qty_asset(r.get(i_amount).unwrap_or(""))) else { continue };
        let sign = if buy { 1.0 } else { -1.0 };
        let mut legs = vec![Leg::new(&ea, sign * eq), Leg::new(&aa, -sign * aq)];
        if let Some((fq, fa)) = qty_asset(r.get(i_fee).unwrap_or("")) && fq > 0.0 {
            legs.push(Leg::fee(&fa, fq));
        }
        let Some(kind) = kind_from_legs(&legs) else { continue };
        txs.push(NewTx {
            platform: "binance".into(),
            external_id: format!("tr-{}-{n}-{}", ts.timestamp(), short_hash(&r.iter().collect::<Vec<_>>().join(","))),
            ts,
            kind,
            eur_cents: legs.iter().find(|l| l.asset == "EUR" && !l.fee).map(|l| (l.qty.abs() * 100.0).round() as i64),
            legs,
            label: format!("{} {}", if buy { "Achat" } else { "Vente" }, r.get(col("pair")?).unwrap_or("")),
        });
    }
    Ok(ParsedFile { platform: "binance".into(), format: "Historique des ordres Binance (Trade History)".into(), txs, skipped: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers() {
        assert_eq!(number("€1,234.56"), Some(1234.56));
        assert_eq!(number("-€12.00"), Some(-12.0));
        assert_eq!(number("12,5"), Some(12.5));
        assert_eq!(number("0.00012345"), Some(0.00012345));
        assert_eq!(number("-0.5"), Some(-0.5));
        assert_eq!(number("1.2E-5"), Some(1.2e-5));
    }

    const COINBASE: &str = "Transactions\nUser,Robin,abc\n\nID,Timestamp,Transaction Type,Asset,Quantity Transacted,Price Currency,Price at Transaction,Subtotal,Total (inclusive of fees and/or spread),Fees and/or Spread,Notes\n\
1a,2021-03-01 10:00:00 UTC,Buy,BTC,0.01,EUR,€40000.00,€400.00,€405.99,€5.99,Bought 0.01 BTC for €405.99 EUR\n\
1b,2021-04-01 10:00:00 UTC,Convert,BTC,-0.002,EUR,€45000.00,€90.00,€91.00,€1.00,Converted 0.002 BTC to 0.05 ETH\n\
1c,2021-05-01 10:00:00 UTC,Send,ETH,-0.05,EUR,€2000.00,€100.00,€100.00,€0.00,\n\
1d,2021-06-01 10:00:00 UTC,Sell,BTC,-0.004,EUR,€30000.00,€120.00,€118.21,€1.79,Sold 0.004 BTC for €118.21 EUR\n\
1e,2021-06-02 10:00:00 UTC,Staking Income,ETH,0.0001,EUR,€2000.00,€0.20,€0.20,€0.00,\n\
1f,2021-06-03 10:00:00 UTC,Deposit,EUR,100,EUR,€1.00,€100.00,€100.00,€0.00,\n\
1g,2021-06-04 10:00:00 UTC,Advanced Trade Buy,BTC,0.001,USDC,30000,30,30.1,0.1,Bought 0.001 BTC for 30.1 USDC on BTC-USDC at 30000 USDC/BTC\n";

    #[test]
    fn parses_coinbase() {
        let f = parse(COINBASE.as_bytes()).unwrap();
        assert_eq!(f.platform, "coinbase");
        let kinds: Vec<TxKind> = f.txs.iter().map(|t| t.kind).collect();
        assert_eq!(kinds, vec![TxKind::Buy, TxKind::Trade, TxKind::Withdrawal, TxKind::Sell, TxKind::Reward, TxKind::Trade]);
        let buy = &f.txs[0];
        assert_eq!(buy.legs, vec![Leg::new("BTC", 0.01), Leg::new("EUR", -400.0), Leg::fee("EUR", 5.99)]);
        let sell = &f.txs[3];
        assert_eq!(sell.legs, vec![Leg::new("BTC", -0.004), Leg::new("EUR", 120.0), Leg::fee("EUR", 1.79)]);
        assert_eq!(f.txs[1].legs, vec![Leg::new("BTC", -0.002), Leg::new("ETH", 0.05)]);
        assert_eq!(f.skipped, vec![("Mouvement d'euros".to_string(), 1)]);
        let prices = embedded_prices(&f.txs);
        assert_eq!(prices[0].2, 40_000.0);
    }

    const BINANCE: &str = "User_ID,UTC_Time,Account,Operation,Coin,Change,Remark\n\
1,2020-01-05 10:00:00,Spot,Deposit,EUR,500,\n\
1,2020-01-05 10:05:00,Spot,Buy,BTC,0.06,\n\
1,2020-01-05 10:05:00,Spot,Buy,EUR,-450,\n\
1,2020-01-05 10:05:00,Spot,Fee,BTC,-0.00006,\n\
1,2020-02-01 10:00:00,Spot,Transaction Spend,BTC,-0.01,\n\
1,2020-02-01 10:00:00,Spot,Transaction Buy,ETH,0.5,\n\
1,2020-02-01 10:00:00,Spot,Transaction Fee,BNB,-0.001,\n\
1,2020-03-01 10:00:00,Spot,Simple Earn Flexible Subscription,ETH,-0.5,\n\
1,2020-03-02 10:00:00,Earn,Simple Earn Flexible Interest,LDETH,0.001,\n\
1,2020-04-01 10:00:00,Spot,Withdraw,BTC,-0.05,Withdraw fee is included\n";

    #[test]
    fn parses_binance_statement() {
        let f = parse(BINANCE.as_bytes()).unwrap();
        assert_eq!(f.platform, "binance");
        let kinds: Vec<TxKind> = f.txs.iter().map(|t| t.kind).collect();
        assert_eq!(kinds, vec![TxKind::Buy, TxKind::Trade, TxKind::Reward, TxKind::Withdrawal]);
        assert_eq!(f.txs[0].eur_cents, Some(450_00));
        assert!(f.txs[0].legs.iter().any(|l| l.fee && l.asset == "BTC"));
        assert_eq!(f.txs[2].legs[0].asset, "ETH");
        assert!(f.skipped.iter().any(|(w, _)| w.contains("Subscription")));
    }

    #[test]
    fn parses_binance_trade_history() {
        let t = "Date(UTC),Pair,Side,Price,Executed,Amount,Fee\n2019-06-01 10:00:00,BTCEUR,BUY,8000,0.01BTC,80EUR,0.00001BTC\n";
        let f = parse(t.as_bytes()).unwrap();
        assert_eq!(f.txs[0].kind, TxKind::Buy);
        assert_eq!(f.txs[0].legs[1], Leg::new("EUR", -80.0));
    }
}
