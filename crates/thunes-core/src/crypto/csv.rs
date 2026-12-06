//! Lecture des exports CSV des plateformes :
//! - Coinbase : « Relevés › Générer un rapport › Historique des transactions » ;
//! - Binance : « Historique des transactions » (Orders › Transaction History ›
//!   Generate all statements), et l'ancien export « Trade History ».

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{Leg, NewTx, TxKind, is_fiat, kind_from_legs, net_legs, normalize_asset};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct ParsedFile {
    pub platform: String,
    /// Format reconnu, en clair.
    pub format: String,
    pub txs: Vec<NewTx>,
    /// Lignes laissées de côté, par type (mouvements internes, monnaie…).
    pub skipped: Vec<(String, usize)>,
    /// Export qui couvre toute l'activité de la plateforme sur sa période
    /// (il remplace alors ce que l'API avait lu sur cette période).
    pub complete: bool,
    /// Ce que l'export ne couvre pas, à dire à l'utilisateur.
    pub note: Option<String>,
}

/// Reconnaît le format et lit le fichier.
pub fn parse(bytes: &[u8]) -> Result<ParsedFile> {
    parse_named(bytes, None)
}

/// Comme [`parse`], avec le nom du fichier : il dit si un export Binance
/// « dépôts » ou « retraits » est l'un ou l'autre quand l'en-tête ne suffit pas.
pub fn parse_named(bytes: &[u8], name: Option<&str>) -> Result<ParsedFile> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().collect();
    let header_at =
        |pred: &dyn Fn(&str) -> bool| lines.iter().position(|l| pred(&l.to_lowercase()));
    if let Some(i) = header_at(&|l| l.contains("transaction type") && l.contains("timestamp")) {
        return coinbase(&lines[i..].join("\n"));
    }
    let name = name.map(fold).unwrap_or_default();
    // Binance : en-têtes en anglais ou traduits selon la langue du site.
    for (i, line) in lines.iter().enumerate().take(20) {
        let head = Head::new(line);
        let Some(format) = BinanceFormat::detect(&head, &name) else {
            continue;
        };
        let body = lines[i..].join("\n");
        return binance(format, &head, &body);
    }
    Err(Error::Invalid(
        "Format non reconnu. Exporte l'historique des transactions depuis Coinbase (Relevés › Générer un rapport) ou Binance (Commandes › Historique des transactions › Générer tous les relevés), au format CSV.".into(),
    ))
}

fn reader(text: &str) -> ::csv::Reader<&[u8]> {
    ::csv::ReaderBuilder::new()
        .flexible(true)
        .trim(::csv::Trim::All)
        .from_reader(text.as_bytes())
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim().trim_end_matches(" UTC").trim_end_matches(" +0000");
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    for f in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%d/%m/%Y %H:%M:%S",
        "%y-%m-%d %H:%M:%S",
    ] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, f) {
            return Some(d.and_utc());
        }
    }
    None
}

/// « €1,234.56 », « -€12.00 », « 1234,56 », « 1.2E-5 » → nombre (signe conservé).
pub fn number(s: &str) -> Option<f64> {
    let neg = s.trim_start().starts_with('-') || s.contains("-€") || s.contains("-$");
    let mut t: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | 'e' | 'E' | '-' | '+'))
        .collect();
    t = t.trim_start_matches(['-', '+']).to_string();
    if t.is_empty() {
        return None;
    }
    if t.contains(',') && t.contains('.') {
        t = t.replace(',', "");
    } else if t.contains(',') {
        // « 1,234 » (milliers) ou « 12,5 » (décimale) : 3 chiffres après la virgule = milliers.
        let after = t.rsplit(',').next().unwrap_or("");
        t = if after.len() == 3 && t.matches(',').count() >= 1 && !t.starts_with("0,") {
            t.replace(',', "")
        } else {
            t.replace(',', ".")
        };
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
    let head: Vec<String> = rdr
        .headers()
        .map_err(|e| Error::Invalid(e.to_string()))?
        .iter()
        .map(|h| h.to_lowercase())
        .collect();
    let col = |pred: &dyn Fn(&str) -> bool| head.iter().position(|h| pred(h));
    let i_id = col(&|h| h == "id");
    let i_ts = col(&|h| h == "timestamp")
        .ok_or_else(|| Error::Invalid("colonne Timestamp absente".into()))?;
    let i_type = col(&|h| h == "transaction type")
        .ok_or_else(|| Error::Invalid("colonne Transaction Type absente".into()))?;
    let i_asset =
        col(&|h| h == "asset").ok_or_else(|| Error::Invalid("colonne Asset absente".into()))?;
    let i_qty = col(&|h| h.starts_with("quantity"))
        .ok_or_else(|| Error::Invalid("colonne Quantity Transacted absente".into()))?;
    let i_cur = col(&|h| h.contains("price currency"));
    let i_price = col(&|h| h.contains("price at transaction"));
    let i_sub = col(&|h| h == "subtotal");
    let i_total = col(&|h| h.starts_with("total"));
    let i_fees = col(&|h| h.starts_with("fees"));
    let i_notes = col(&|h| h == "notes");

    let notes_re = regex::Regex::new(
        r"(?i)(bought|sold)\s+([\d.,]+)\s+([A-Za-z0-9]+)\s+for\s+([\d.,€$]+)\s+([A-Za-z0-9]+)",
    )
    .unwrap();
    let convert_re = regex::Regex::new(
        r"(?i)converted\s+([\d.,]+)\s+([A-Za-z0-9]+)\s+to\s+([\d.,]+)\s+([A-Za-z0-9]+)",
    )
    .unwrap();

    let mut txs = Vec::new();
    let mut skipped = BTreeMap::new();
    // Les exports récents écrivent une conversion sur deux lignes (une par jeton).
    // (texte de la note → heure) : la seconde ligne arrive parfois une ou deux secondes après.
    let mut converts: BTreeMap<String, DateTime<Utc>> = BTreeMap::new();
    for (n, rec) in rdr.records().enumerate() {
        let Ok(r) = rec else { continue };
        let get = |i: Option<usize>| i.and_then(|i| r.get(i)).unwrap_or("").to_string();
        let Some(ts) = parse_ts(&get(Some(i_ts))) else {
            continue;
        };
        let ty = get(Some(i_type)).to_lowercase();
        let asset = normalize_asset(&get(Some(i_asset)));
        let qty = number(&get(Some(i_qty))).unwrap_or(0.0).abs();
        let cur = i_cur
            .map(|_| normalize_asset(&get(i_cur)))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "EUR".into());
        let sub = number(&get(i_sub)).map(f64::abs);
        let total = number(&get(i_total)).map(f64::abs);
        let fees = number(&get(i_fees)).map(f64::abs).unwrap_or(0.0);
        let price = number(&get(i_price)).map(f64::abs);
        let notes = get(i_notes);
        let id = i_id
            .map(|_| get(i_id))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "l{n}-{}",
                    short_hash(&r.iter().collect::<Vec<_>>().join(","))
                )
            });
        let eur = |v: Option<f64>| {
            if cur == "EUR" {
                v.map(|x| (x * 100.0).round() as i64)
            } else {
                None
            }
        };

        let is_buy = ty.contains("buy");
        let is_sell = ty.contains("sell");
        let (kind, legs, eur_cents): (TxKind, Vec<Leg>, Option<i64>) = if ty.contains("convert") {
            let Some(c) = convert_re.captures(&notes) else {
                bump(&mut skipped, "Conversion illisible");
                continue;
            };
            if converts
                .get(&notes)
                .is_some_and(|prev| (ts - *prev).num_seconds().abs() <= 120)
            {
                continue;
            }
            converts.insert(notes.clone(), ts);
            let (q1, a1, q2, a2) = (
                number(&c[1]).unwrap_or(0.0),
                &c[2],
                number(&c[3]).unwrap_or(0.0),
                &c[4],
            );
            let legs = vec![Leg::new(a1, -q1.abs()), Leg::new(a2, q2.abs())];
            (
                kind_from_legs(&legs).unwrap_or(TxKind::Trade),
                legs,
                eur(sub),
            )
        } else if is_buy || is_sell {
            let (base, bq, quote, qq) = match notes_re.captures(&notes) {
                Some(c) if !is_fiat(&normalize_asset(&c[5])) => (
                    normalize_asset(&c[3]),
                    number(&c[2]).unwrap_or(qty).abs(),
                    normalize_asset(&c[5]),
                    number(&c[4]).unwrap_or(0.0).abs(),
                ),
                _ => (
                    asset.clone(),
                    qty,
                    cur.clone(),
                    sub.or(total.map(|t| if is_buy { t - fees } else { t + fees }))
                        .unwrap_or(0.0),
                ),
            };
            let sign = if is_buy { 1.0 } else { -1.0 };
            let mut fees = fees;
            // Vente : la note dit ce qui a vraiment été crédité (« Sold … for 400.94 EUR »).
            // L'écart avec Subtotal − Fees est un spread non affiché : c'est aussi un frais.
            if is_sell
                && is_fiat(&quote)
                && let Some(c) = notes_re.captures(&notes)
                && normalize_asset(&c[5]) == quote
                && let Some(net) = number(&c[4]).map(f64::abs)
                && qq - fees - net > 0.005
            {
                fees = qq - net;
            }
            let mut legs = vec![Leg::new(&base, sign * bq), Leg::new(&quote, -sign * qq)];
            if fees > 0.0 {
                legs.push(Leg::fee(&cur, fees));
            }
            let kind =
                kind_from_legs(&legs).unwrap_or(if is_buy { TxKind::Buy } else { TxKind::Sell });
            (kind, legs, eur(sub.or(total)))
        } else if ty == "send"
            || ty.contains("withdrawal")
                && !is_fiat(&asset)
                && !ty.contains("pro ")
                && !ty.contains("exchange")
        {
            if is_fiat(&asset) {
                bump(&mut skipped, "Retrait d'euros");
                continue;
            }
            (
                TxKind::Withdrawal,
                vec![Leg::new(&asset, -qty)],
                eur(sub.or(total)),
            )
        } else if ty == "receive" && notes.to_lowercase().contains("coinbase earn") {
            // « Received … from Coinbase Earn » : récompense d'apprentissage, acquise à 0 €.
            (
                TxKind::Reward,
                vec![Leg::new(&asset, qty)],
                eur(sub.or(total)),
            )
        } else if ty == "receive" || ty == "deposit" && !is_fiat(&asset) {
            (
                TxKind::Deposit,
                vec![Leg::new(&asset, qty)],
                eur(sub.or(total)),
            )
        } else if [
            "reward",
            "income",
            "earn",
            "inflation",
            "airdrop",
            "incentive",
            "rebate",
            "learning",
        ]
        .iter()
        .any(|k| ty.contains(k))
        {
            (
                TxKind::Reward,
                vec![Leg::new(&asset, qty)],
                eur(sub.or(total)),
            )
        } else {
            let what = if is_fiat(&asset) {
                "Mouvement d'euros".to_string()
            } else {
                format!("Interne : {}", get(Some(i_type)))
            };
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
            label: if notes.is_empty() {
                get(Some(i_type))
            } else {
                notes.clone()
            },
        });
    }
    Ok(ParsedFile {
        platform: "coinbase".into(),
        format: "Historique des transactions Coinbase".into(),
        complete: true,
        note: None,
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

/// Minuscules, sans accents ni espaces superflus : « Durée » → « duree ».
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s
        .trim()
        .trim_start_matches('\u{feff}')
        .to_lowercase()
        .chars()
    {
        out.push(match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '_' => ' ',
            c => c,
        });
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ligne d'en-tête lue, colonnes normalisées.
struct Head {
    cols: Vec<String>,
}

impl Head {
    fn new(line: &str) -> Self {
        let mut rdr = ::csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(line.as_bytes());
        let cols = rdr
            .records()
            .next()
            .and_then(|r| r.ok())
            .map(|r| r.iter().map(fold).collect())
            .unwrap_or_default();
        Self { cols }
    }
    /// Première colonne dont le nom (sans le fuseau entre parenthèses) vaut l'un des noms.
    fn find(&self, names: &[&str]) -> Option<usize> {
        let bare = |c: &str| c.split('(').next().unwrap_or("").trim().to_string();
        names
            .iter()
            .find_map(|n| self.cols.iter().position(|c| c == n || bare(c) == *n))
    }
    fn has(&self, names: &[&str]) -> bool {
        self.find(names).is_some()
    }
    /// Décalage horaire annoncé dans l'en-tête de date, « Date(UTC+1) » → +1 h.
    fn offset_hours(&self, i: usize) -> i64 {
        let c = &self.cols[i];
        let Some(p) = c.find("utc") else { return 0 };
        let rest: String = c[p + 3..]
            .chars()
            .take_while(|ch| matches!(ch, '+' | '-' | '0'..='9' | ':'))
            .collect();
        let rest = rest.split(':').next().unwrap_or("");
        rest.parse::<i64>().unwrap_or(0)
    }
}

const TIME: &[&str] = &[
    "utc time",
    "date",
    "time",
    "duree",
    "heure",
    "date et heure",
    "heure utc",
    "date de creation",
    "create time",
    "temps",
];
const COIN: &[&str] = &[
    "coin",
    "jeton",
    "asset",
    "actif",
    "crypto",
    "cryptomonnaie",
    "monnaie",
    "devise",
];
const AMOUNT: &[&str] = &["amount", "montant", "quantite", "quantity"];
const STATUS: &[&str] = &["status", "statut", "etat"];
const FEE: &[&str] = &[
    "fee",
    "fees",
    "frais",
    "transaction fee",
    "frais de transaction",
    "frais de retrait",
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum BinanceFormat {
    /// Historique des transactions (relevé complet).
    Statement,
    /// Historique des trades spot ou des ordres.
    Trades,
    /// Historique des conversions.
    Convert,
    /// Achats par carte ou virement (« Acheter des cryptos »).
    CardBuy,
    Deposits,
    Withdrawals,
    /// Dépôts et retraits d'euros : rien à importer.
    Fiat,
}

impl BinanceFormat {
    fn detect(h: &Head, name: &str) -> Option<Self> {
        if h.cols.len() < 3 {
            return None;
        }
        let time = h.has(TIME) || h.has(&["utc_time"]);
        if !time {
            return None;
        }
        if h.has(&["operation"]) && h.has(&["change", "modification", "variation", "changement"]) {
            return Some(Self::Statement);
        }
        if h.has(&["sell", "vendre", "vente", "from", "de"])
            && h.has(&["buy", "acheter", "achat", "to", "vers", "a"])
        {
            return Some(Self::Convert);
        }
        if h.has(&["final amount", "montant final"]) {
            return Some(Self::CardBuy);
        }
        if h.has(&["pair", "paire", "market", "marche", "symbol", "symbole"])
            && h.has(&["side", "cote", "sens", "type", "direction"])
        {
            return Some(Self::Trades);
        }
        if h.has(&[
            "payment method",
            "moyen de paiement",
            "methode de paiement",
            "mode de paiement",
            "method",
            "methode",
        ]) {
            return Some(Self::Fiat);
        }
        if h.has(COIN)
            && h.has(AMOUNT)
            && h.has(&[
                "network",
                "reseau",
                "txid",
                "id de transaction",
                "transaction id",
                "address",
                "adresse",
            ])
        {
            let withdraw = ["retrait", "withdraw", "envoi"]
                .iter()
                .any(|k| name.contains(k));
            let deposit = ["depot", "deposit", "reception"]
                .iter()
                .any(|k| name.contains(k));
            return Some(if withdraw || (!deposit && h.has(FEE)) {
                Self::Withdrawals
            } else {
                Self::Deposits
            });
        }
        None
    }

    fn label(self) -> &'static str {
        match self {
            Self::Statement => "Historique des transactions Binance",
            Self::Trades => "Historique des trades Binance",
            Self::Convert => "Historique des conversions Binance",
            Self::CardBuy => "Achats de cryptos Binance (carte, virement)",
            Self::Deposits => "Historique des dépôts Binance",
            Self::Withdrawals => "Historique des retraits Binance",
            Self::Fiat => "Dépôts et retraits d'euros Binance",
        }
    }

    /// Ce qui manque quand l'export ne couvre qu'une partie de l'activité.
    fn note(self) -> Option<&'static str> {
        let all = "Pour un historique complet en un seul fichier, exporte plutôt l'historique des transactions : Commandes › Historique des transactions › Générer tous les relevés.";
        match self {
            Self::Statement => None,
            Self::Fiat => Some(
                "Les dépôts et retraits d'euros ne changent rien à tes plus-values : rien à importer.",
            ),
            _ => Some(all),
        }
    }
}

/// Statut d'une ligne qui n'a pas abouti (annulée, refusée, en attente).
fn not_done(status: &str) -> bool {
    let s = fold(status);
    !s.is_empty()
        && [
            "fail",
            "reject",
            "cancel",
            "annul",
            "echec",
            "echou",
            "refus",
            "expir",
            "pending",
            "attente",
            "en cours",
            "processing",
            "traitement",
        ]
        .iter()
        .any(|k| s.contains(k))
}

/// « 0.0123BTC », « 0,5 ETH », « 1.2E-5 BTC » → (0.0123, « BTC »). Sans actif : actif vide.
fn qty_asset(s: &str) -> Option<(f64, String)> {
    let s = s.trim();
    let end = s.rfind(|c: char| c.is_ascii_digit())? + 1;
    let (q, a) = s.split_at(end);
    let q = q.trim();
    let v = if q.contains(['e', 'E']) {
        q.replace(',', ".").parse().ok()?
    } else {
        number(q)?
    };
    Some((v, normalize_asset(a.trim())))
}

/// « BTCEUR », « BTC/EUR », « BTC-USDT » → (« BTC », « EUR »).
fn split_pair(pair: &str) -> Option<(String, String)> {
    let p = pair.trim().to_uppercase();
    if let Some((a, b)) = p.split_once(['/', '-', '_']) {
        return Some((normalize_asset(a), normalize_asset(b)));
    }
    const QUOTES: &[&str] = &[
        "FDUSD", "USDT", "USDC", "BUSD", "TUSD", "EURI", "EUR", "BTC", "ETH", "BNB", "DAI", "USD",
        "GBP", "TRY", "BRL",
    ];
    QUOTES.iter().find_map(|q| {
        p.strip_suffix(q)
            .filter(|b| !b.is_empty())
            .map(|b| (b.to_string(), q.to_string()))
    })
}

fn is_buy(side: &str) -> Option<bool> {
    let s = fold(side);
    if s.starts_with("buy") || s.starts_with("achat") || s.starts_with("achet") {
        Some(true)
    } else if s.starts_with("sell") || s.starts_with("vent") || s.starts_with("vend") {
        Some(false)
    } else {
        None
    }
}

/// Opérations internes à Binance (entre portefeuilles, épargne) : sans effet.
const BINANCE_INTERNAL: &[&str] = &[
    "transfer between",
    "subscription",
    "redemption",
    "savings purchase",
    "savings principal",
    "staking purchase",
    "pos savings purchase",
    "transfer in",
    "transfer out",
    "main and funding",
    "funding account",
    "to spot",
    "from spot",
    "margin",
    "isolated",
    "futures",
    "launchpool subscription",
    "transfert",
    "souscription",
    "rachat",
    "abonnement",
    "remboursement du principal",
];

const BINANCE_REWARD: &[&str] = &[
    "interest",
    "reward",
    "distribution",
    "airdrop",
    "commission",
    "cashback",
    "rebate",
    "kickback",
    "bonus",
    "mining",
    "crypto box",
    "launchpool",
    "megadrop",
    "voucher",
    "interet",
    "recompense",
    "parrainage",
    "remise",
    "minage",
];

/// Opération du relevé Binance qui est un achat de crypto avec de la monnaie
/// (« Buy Crypto With Fiat », « Buy Crypto », « Achat de crypto »…).
fn is_fiat_buy(op: &str) -> bool {
    op.contains("buy crypto") || op.contains("achat de crypto") || op.contains("acheter des crypto")
}

/// Binance écrit parfois les deux côtés d'une même opération (conversion, échange,
/// achat) à une ou deux secondes d'écart : seuls, ils passeraient pour une récompense
/// et des frais. Deux groupes voisins qui n'ont chacun qu'un sens (que des entrées,
/// ou que des sorties) et se complètent sont réunis.
fn merge_split_rows(
    groups: BTreeMap<DateTime<Utc>, Vec<(Leg, String)>>,
) -> Vec<(DateTime<Utc>, Vec<(Leg, String)>)> {
    let side = |lines: &[(Leg, String)]| -> Option<bool> {
        let main: Vec<Leg> = lines
            .iter()
            .filter(|(l, _)| !l.fee)
            .map(|(l, _)| l.clone())
            .collect();
        let net = net_legs(&main);
        let ins = net.iter().any(|(_, q)| *q > 0.0);
        let outs = net.iter().any(|(_, q)| *q < 0.0);
        match (ins, outs) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    };
    let mut out: Vec<(DateTime<Utc>, Vec<(Leg, String)>)> = Vec::new();
    let mut merged_last = false;
    for (ts, lines) in groups {
        if let Some((prev_ts, prev)) = out.last_mut()
            && !merged_last
            && ts - *prev_ts <= chrono::Duration::seconds(2)
            && let (Some(a), Some(b)) = (side(prev), side(&lines))
            && a != b
        {
            prev.extend(lines);
            merged_last = true;
            continue;
        }
        merged_last = false;
        out.push((ts, lines));
    }
    out
}

fn binance(format: BinanceFormat, h: &Head, text: &str) -> Result<ParsedFile> {
    let need = |i: Option<usize>, what: &str| {
        i.ok_or_else(|| Error::Invalid(format!("{} : colonne {what} absente", format.label())))
    };
    let i_ts = need(h.find(&["utc time"]).or_else(|| h.find(TIME)), "date")?;
    let offset = chrono::Duration::hours(h.offset_hours(i_ts));
    let i_status = h.find(STATUS);
    let mut rdr = reader(text);
    let _ = rdr.headers();
    let mut txs = Vec::new();
    let mut skipped = BTreeMap::new();
    let mut groups: BTreeMap<DateTime<Utc>, Vec<(Leg, String)>> = BTreeMap::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (n, rec) in rdr.records().enumerate() {
        let Ok(r) = rec else { continue };
        let get = |i: Option<usize>| i.and_then(|i| r.get(i)).unwrap_or("").trim().to_string();
        let Some(ts) = parse_ts(&get(Some(i_ts))).map(|t| t - offset) else {
            continue;
        };
        if not_done(&get(i_status)) {
            bump(
                &mut skipped,
                "Opération non aboutie (annulée, refusée, en attente)",
            );
            continue;
        }
        // Identifiant stable d'un export à l'autre (pas de numéro de ligne), sauf lignes identiques.
        let base = format!(
            "{}-{}-{}",
            format.prefix(),
            ts.timestamp(),
            short_hash(&r.iter().collect::<Vec<_>>().join(","))
        );
        let dup = seen.entry(base.clone()).or_insert(0usize);
        *dup += 1;
        let id = if *dup == 1 {
            base
        } else {
            format!("{base}-{dup}")
        };
        let _ = n;
        let push = |txs: &mut Vec<NewTx>, kind, legs: Vec<Leg>, label: String| {
            txs.push(NewTx {
                platform: "binance".into(),
                external_id: id.clone(),
                ts,
                kind,
                eur_cents: legs
                    .iter()
                    .find(|l| l.asset == "EUR" && !l.fee)
                    .map(|l| (l.qty.abs() * 100.0).round() as i64),
                legs,
                label,
            })
        };
        match format {
            BinanceFormat::Statement => {
                let i_op = need(h.find(&["operation"]), "Operation")?;
                let i_coin = need(h.find(COIN), "Coin")?;
                let i_change = need(
                    h.find(&["change", "modification", "variation", "changement"]),
                    "Change",
                )?;
                let op_raw = get(Some(i_op));
                let op = fold(&op_raw);
                let account = fold(&get(h.find(&["account", "compte"])));
                let coin = normalize_asset(&get(Some(i_coin)));
                let Some(change) = number(&get(Some(i_change))) else {
                    continue;
                };
                if change == 0.0 || coin.is_empty() {
                    continue;
                }
                if ["futures", "margin", "marge", "option"]
                    .iter()
                    .any(|k| account.contains(k))
                {
                    bump(&mut skipped, "Futures / marge (non pris en charge)");
                    continue;
                }
                let remark = get(h.find(&["remark", "remarque", "commentaire", "note"]));
                let label = if remark.is_empty() {
                    op_raw.clone()
                } else {
                    format!("{op_raw} · {remark}")
                };
                if BINANCE_INTERNAL.iter().any(|k| op.contains(k)) {
                    bump(&mut skipped, &format!("Interne : {op_raw}"));
                    continue;
                }
                let deposit = op == "deposit"
                    || op == "depot"
                    || op.contains("crypto deposit")
                    || op.contains("depot de crypto");
                let withdraw = op == "withdraw"
                    || op == "retrait"
                    || op.contains("crypto withdraw")
                    || op.contains("retrait de crypto");
                // « Buy Crypto With Fiat » : achat par carte ou virement. Le relevé ne donne
                // souvent que la crypto reçue ; regroupé plus bas, puis classé en achat.
                let fiat_buy = is_fiat_buy(&op);
                if !fiat_buy && (op.contains("fiat") || (is_fiat(&coin) && (deposit || withdraw))) {
                    bump(&mut skipped, "Dépôt ou retrait d'euros");
                    continue;
                }
                if deposit {
                    push(
                        &mut txs,
                        TxKind::Deposit,
                        vec![Leg::new(&coin, change.abs())],
                        label,
                    );
                } else if withdraw {
                    push(
                        &mut txs,
                        TxKind::Withdrawal,
                        vec![Leg::new(&coin, -change.abs())],
                        label,
                    );
                } else if op.contains("card spending")
                    || op.contains("card payment")
                    || op.contains("paiement par carte")
                    || op.contains("depense")
                {
                    if !is_fiat(&coin) {
                        push(
                            &mut txs,
                            TxKind::Spend,
                            vec![Leg::new(&coin, change)],
                            label,
                        );
                    }
                } else if BINANCE_REWARD.iter().any(|k| op.contains(k))
                    && change > 0.0
                    && !op.contains("transaction")
                {
                    push(
                        &mut txs,
                        TxKind::Reward,
                        vec![Leg::new(&coin, change)],
                        label,
                    );
                } else {
                    let leg = if op.contains("fee") || op.contains("frais") {
                        Leg::fee(&coin, change)
                    } else {
                        Leg::new(&coin, change)
                    };
                    groups.entry(ts).or_default().push((leg, op_raw.clone()));
                }
            }
            BinanceFormat::Trades => {
                let pair = get(h.find(&["pair", "paire", "market", "marche", "symbol", "symbole"]));
                let Some(buy) =
                    is_buy(&get(h.find(&["side", "cote", "sens", "direction", "type"])))
                else {
                    bump(&mut skipped, "Sens d'ordre illisible");
                    continue;
                };
                let i_exec = h.find(&[
                    "executed",
                    "execute",
                    "quantite executee",
                    "filled",
                    "rempli",
                ]);
                let i_amount = h.find(&["amount", "montant", "quantite", "quantity"]);
                let i_total = h.find(&[
                    "total",
                    "trading total",
                    "montant total",
                    "total des transactions",
                ]);
                // Ancien format : Executed « 0.01BTC », Amount « 80EUR ». Nouveau : Amount 0.01, Total 80.
                let (base_s, quote_s) = match i_exec {
                    Some(_) => (get(i_exec), get(i_total.or(i_amount))),
                    None => (get(i_amount), get(i_total)),
                };
                let (Some((bq, ba)), Some((qq, qa))) = (qty_asset(&base_s), qty_asset(&quote_s))
                else {
                    continue;
                };
                let split = split_pair(&pair);
                let base = if ba.is_empty() {
                    split.as_ref().map(|s| s.0.clone()).unwrap_or_default()
                } else {
                    ba
                };
                let quote = if qa.is_empty() {
                    split.as_ref().map(|s| s.1.clone()).unwrap_or_default()
                } else {
                    qa
                };
                if base.is_empty() || quote.is_empty() || bq == 0.0 {
                    bump(&mut skipped, "Paire illisible");
                    continue;
                }
                let sign = if buy { 1.0 } else { -1.0 };
                let mut legs = vec![
                    Leg::new(&base, sign * bq.abs()),
                    Leg::new(&quote, -sign * qq.abs()),
                ];
                if let Some((fq, fa)) = qty_asset(&get(h.find(FEE)))
                    && fq != 0.0
                {
                    let fa = if fa.is_empty() {
                        normalize_asset(&get(h.find(&[
                            "fee coin",
                            "fee asset",
                            "jeton de frais",
                            "devise des frais",
                            "actif des frais",
                            "frais (jeton)",
                        ])))
                    } else {
                        fa
                    };
                    if !fa.is_empty() {
                        legs.push(Leg::fee(&fa, fq));
                    }
                }
                let Some(kind) = kind_from_legs(&legs) else {
                    continue;
                };
                push(
                    &mut txs,
                    kind,
                    legs,
                    format!("{} {pair}", if buy { "Achat" } else { "Vente" }),
                );
            }
            BinanceFormat::Convert => {
                let (Some((sq, sa)), Some((bq, ba))) = (
                    qty_asset(&get(h.find(&["sell", "vendre", "vente", "from", "de"]))),
                    qty_asset(&get(h.find(&["buy", "acheter", "achat", "to", "vers", "a"]))),
                ) else {
                    continue;
                };
                if sa.is_empty() || ba.is_empty() {
                    bump(&mut skipped, "Conversion illisible");
                    continue;
                }
                let legs = vec![Leg::new(&sa, -sq.abs()), Leg::new(&ba, bq.abs())];
                let Some(kind) = kind_from_legs(&legs) else {
                    continue;
                };
                push(&mut txs, kind, legs, format!("Conversion {sa} → {ba}"));
            }
            BinanceFormat::CardBuy => {
                let (Some((paid, pa)), Some((got, ga))) = (
                    qty_asset(&get(h.find(AMOUNT))),
                    qty_asset(&get(h.find(&["final amount", "montant final"]))),
                ) else {
                    continue;
                };
                if pa.is_empty() || ga.is_empty() {
                    bump(&mut skipped, "Achat illisible");
                    continue;
                }
                let fee = qty_asset(&get(h.find(FEE)))
                    .filter(|(q, a)| *q != 0.0 && (a.is_empty() || *a == pa))
                    .map(|(q, _)| q.abs())
                    .unwrap_or(0.0);
                let mut legs = vec![Leg::new(&ga, got.abs()), Leg::new(&pa, -(paid.abs() - fee))];
                if fee > 0.0 {
                    legs.push(Leg::fee(&pa, fee));
                }
                let Some(kind) = kind_from_legs(&legs) else {
                    continue;
                };
                let method = get(h.find(&[
                    "method",
                    "methode",
                    "moyen de paiement",
                    "methode de paiement",
                ]));
                push(
                    &mut txs,
                    kind,
                    legs,
                    if method.is_empty() {
                        "Achat de crypto".into()
                    } else {
                        format!("Achat de crypto · {method}")
                    },
                );
            }
            BinanceFormat::Deposits | BinanceFormat::Withdrawals => {
                let coin = normalize_asset(&get(h.find(COIN)));
                let Some(amount) = number(&get(h.find(AMOUNT))) else {
                    continue;
                };
                if coin.is_empty() || amount == 0.0 {
                    continue;
                }
                if is_fiat(&coin) {
                    bump(&mut skipped, "Dépôt ou retrait d'euros");
                    continue;
                }
                if format == BinanceFormat::Deposits {
                    push(
                        &mut txs,
                        TxKind::Deposit,
                        vec![Leg::new(&coin, amount.abs())],
                        format!("Dépôt {coin}"),
                    );
                } else {
                    let mut legs = vec![Leg::new(&coin, -amount.abs())];
                    if let Some(fee) = number(&get(h.find(FEE))).filter(|f| *f != 0.0) {
                        legs.push(Leg::fee(&coin, fee));
                    }
                    push(
                        &mut txs,
                        TxKind::Withdrawal,
                        legs,
                        format!("Retrait {coin}"),
                    );
                }
            }
            BinanceFormat::Fiat => bump(&mut skipped, "Dépôt ou retrait d'euros"),
        }
    }
    for (ts, lines) in merge_split_rows(groups) {
        let legs: Vec<Leg> = lines.iter().map(|(l, _)| l.clone()).collect();
        let Some(mut kind) = kind_from_legs(&legs) else {
            bump(&mut skipped, "Mouvement d'euros seul");
            continue;
        };
        if kind == TxKind::Reward && lines.iter().any(|(_, o)| is_fiat_buy(&fold(o))) {
            kind = TxKind::Buy;
        }
        let mut ops: Vec<&str> = lines.iter().map(|(_, o)| o.as_str()).collect();
        ops.dedup();
        let legs_desc = super::fingerprint("binance", ts, &legs);
        txs.push(NewTx {
            platform: "binance".into(),
            external_id: format!("st-{}-{}", ts.timestamp(), short_hash(&legs_desc)),
            ts,
            kind,
            eur_cents: legs
                .iter()
                .find(|l| l.asset == "EUR" && !l.fee)
                .map(|l| (l.qty.abs() * 100.0).round() as i64),
            legs,
            label: ops.join(" + "),
        });
    }
    txs.sort_by_key(|t| t.ts);
    Ok(ParsedFile {
        platform: "binance".into(),
        format: format.label().into(),
        complete: format == BinanceFormat::Statement,
        note: format.note().map(String::from),
        txs,
        skipped: skipped.into_iter().collect(),
    })
}

impl BinanceFormat {
    /// Préfixe des identifiants ; le relevé garde ceux des versions précédentes.
    fn prefix(self) -> &'static str {
        match self {
            Self::Statement => "st",
            Self::Trades => "tr",
            Self::Convert => "cv",
            Self::CardBuy => "cb",
            Self::Deposits => "dp",
            Self::Withdrawals => "wd",
            Self::Fiat => "fi",
        }
    }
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
        assert_eq!(
            kinds,
            vec![
                TxKind::Buy,
                TxKind::Trade,
                TxKind::Withdrawal,
                TxKind::Sell,
                TxKind::Reward,
                TxKind::Trade
            ]
        );
        let buy = &f.txs[0];
        assert_eq!(
            buy.legs,
            vec![
                Leg::new("BTC", 0.01),
                Leg::new("EUR", -400.0),
                Leg::fee("EUR", 5.99)
            ]
        );
        let sell = &f.txs[3];
        assert_eq!(
            sell.legs,
            vec![
                Leg::new("BTC", -0.004),
                Leg::new("EUR", 120.0),
                Leg::fee("EUR", 1.79)
            ]
        );
        assert_eq!(
            f.txs[1].legs,
            vec![Leg::new("BTC", -0.002), Leg::new("ETH", 0.05)]
        );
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
        assert_eq!(
            kinds,
            vec![
                TxKind::Buy,
                TxKind::Trade,
                TxKind::Reward,
                TxKind::Withdrawal
            ]
        );
        assert_eq!(f.txs[0].eur_cents, Some(450_00));
        assert!(f.txs[0].legs.iter().any(|l| l.fee && l.asset == "BTC"));
        assert_eq!(f.txs[2].legs[0].asset, "ETH");
        assert!(f.skipped.iter().any(|(w, _)| w.contains("Subscription")));
    }

    #[test]
    fn binance_convert_rows_a_second_apart_stay_one_conversion() {
        // Binance écrit parfois les deux lignes d'une conversion à une seconde d'écart.
        let t = "User_ID,UTC_Time,Account,Operation,Coin,Change,Remark\n\
1,2026-09-06 12:00:00,Spot,Binance Convert,XLM,-354,\n\
1,2026-09-06 12:00:01,Spot,Binance Convert,BTC,0.00781293,\n\
1,2026-09-06 12:10:00,Spot,Binance Convert,ETH,0.1,\n\
1,2026-09-06 12:30:00,Spot,Binance Convert,ADA,-50,\n";
        let f = parse(t.as_bytes()).unwrap();
        assert_eq!(f.txs[0].kind, TxKind::Trade);
        assert_eq!(
            f.txs[0].net(),
            vec![("XLM".to_string(), -354.0), ("BTC".to_string(), 0.00781293)]
        );
        // Trop loin l'une de l'autre : pas réunies.
        assert_eq!(f.txs.len(), 3);
        assert_eq!(f.txs[1].kind, TxKind::Reward);
    }

    #[test]
    fn parses_binance_trade_history() {
        let t = "Date(UTC),Pair,Side,Price,Executed,Amount,Fee\n2019-06-01 10:00:00,BTCEUR,BUY,8000,0.01BTC,80EUR,0.00001BTC\n";
        let f = parse(t.as_bytes()).unwrap();
        assert_eq!(f.txs[0].kind, TxKind::Buy);
        assert_eq!(f.txs[0].legs[1], Leg::new("EUR", -80.0));
    }

    #[test]
    fn parses_binance_french_deposits() {
        // En-tête réel de l'export « Historique de dépôts » en français.
        let t = "\u{feff}Durée,Jeton,Réseau,Montant,Adresse,ID de transaction,Statut\n\
2021-05-03 10:51:00,BTC,BTC,0.01473475,1abc,aa11,Completed\n\
2021-04-30 23:38:03,XLM,XLM,377.0495702,GABC,bb22,Completed\n\
2021-04-29 10:00:00,ETH,ETH,1,0xabc,cc33,Failed\n";
        let f = parse_named(
            t.as_bytes(),
            Some("Binance-Historique-de-dépôts-202612041438UTC1-part1-of1.csv"),
        )
        .unwrap();
        assert_eq!(f.platform, "binance");
        assert_eq!(f.format, "Historique des dépôts Binance");
        assert!(!f.complete && f.note.is_some());
        assert_eq!(f.txs.len(), 2);
        assert!(f.txs.iter().all(|t| t.kind == TxKind::Deposit));
        assert_eq!(f.txs[0].legs, vec![Leg::new("XLM", 377.0495702)]);
        assert_eq!(f.skipped.len(), 1);
        // Sans nom de fichier, pas de colonne frais : des dépôts aussi.
        assert_eq!(
            parse(t.as_bytes()).unwrap().format,
            "Historique des dépôts Binance"
        );
    }

    #[test]
    fn parses_binance_withdrawals() {
        let t = "Durée,Jeton,Réseau,Montant,Frais,Adresse,ID de transaction,Statut\n2021-06-01 08:00:00,BTC,BTC,0.5,0.0005,bc1q,dd44,Terminé\n";
        let f = parse_named(t.as_bytes(), Some("Binance-Historique-de-retraits.csv")).unwrap();
        assert_eq!(f.txs[0].kind, TxKind::Withdrawal);
        assert_eq!(
            f.txs[0].legs,
            vec![Leg::new("BTC", -0.5), Leg::fee("BTC", 0.0005)]
        );
        let en = "Time,Coin,Network,Amount,Fee,Address,TXID,Status\n2021-06-01 08:00:00,BTC,BTC,0.5,0.0005,bc1q,dd44,Completed\n";
        assert_eq!(
            parse(en.as_bytes()).unwrap().txs[0].kind,
            TxKind::Withdrawal
        );
    }

    #[test]
    fn parses_binance_french_statement() {
        let t = "ID utilisateur,Heure UTC,Compte,Opération,Jeton,Modification,Remarque\n\
1,2020-01-05 10:05:00,Spot,Buy,BTC,\"0,06\",\n\
1,2020-01-05 10:05:00,Spot,Buy,EUR,-450,\n\
1,2020-01-05 10:05:00,Spot,Frais,BTC,\"-0,00006\",\n\
1,2020-02-01 10:00:00,Spot,Dépôt,ETH,1,\n\
1,2020-03-01 10:00:00,Spot,Transfert entre comptes,ETH,-1,\n";
        let f = parse(t.as_bytes()).unwrap();
        assert!(f.complete);
        let kinds: Vec<TxKind> = f.txs.iter().map(|t| t.kind).collect();
        assert_eq!(kinds, vec![TxKind::Buy, TxKind::Deposit]);
        assert_eq!(f.txs[0].eur_cents, Some(450_00));
    }

    #[test]
    fn parses_binance_spot_trades_new_format_with_timezone() {
        let t = "Date(UTC+1),Pair,Side,Price,Executed,Amount,Fee\n2022-01-01 11:00:00,ETHUSDT,SELL,3000,0.1ETH,300USDT,0.3USDT\n";
        let f = parse(t.as_bytes()).unwrap();
        assert_eq!(f.txs[0].ts.to_rfc3339(), "2022-01-01T10:00:00+00:00");
        assert_eq!(
            f.txs[0].legs,
            vec![
                Leg::new("ETH", -0.1),
                Leg::new("USDT", 300.0),
                Leg::fee("USDT", 0.3)
            ]
        );
        let n = "Date(UTC),Paire,Côté,Prix,Montant,Total,Frais,Jeton de frais\n2022-01-01 10:00:00,BTCEUR,Achat,40000,\"0,01\",400,\"0,00001\",BTC\n";
        let f = parse(n.as_bytes()).unwrap();
        assert_eq!(f.format, "Historique des trades Binance");
        assert_eq!(f.txs[0].kind, TxKind::Buy);
        assert_eq!(
            f.txs[0].legs,
            vec![
                Leg::new("BTC", 0.01),
                Leg::new("EUR", -400.0),
                Leg::fee("BTC", 0.00001)
            ]
        );
    }

    #[test]
    fn parses_binance_convert_and_card_buys() {
        let c = "Date,Portefeuille,Paire,Type,Vendre,Acheter,Prix,Prix inverse,Date de mise à jour,Statut\n2022-02-01 10:00:00,Spot,BTC/ETH,Market,0.01 BTC,0.15 ETH,15,0.066,2022-02-01 10:00:01,Successful\n";
        let f = parse(c.as_bytes()).unwrap();
        assert_eq!(f.format, "Historique des conversions Binance");
        assert_eq!(
            f.txs[0].legs,
            vec![Leg::new("BTC", -0.01), Leg::new("ETH", 0.15)]
        );
        let b = "Date(UTC),Method,Amount,Price,Fees,Final Amount,Status,Transaction ID\n2021-01-10 09:00:00,Card,100.00 EUR,30000 EUR/BTC,1.80 EUR,0.00327 BTC,Completed,x1\n";
        let f = parse(b.as_bytes()).unwrap();
        assert_eq!(f.txs[0].kind, TxKind::Buy);
        assert_eq!(
            f.txs[0].legs,
            vec![
                Leg::new("BTC", 0.00327),
                Leg::new("EUR", -98.2),
                Leg::fee("EUR", 1.8)
            ]
        );
        assert_eq!(f.txs[0].eur_cents, Some(98_20));
        let fiat = "Date(UTC),Coin,Amount,Status,Payment Method,Indicated Amount,Fee,Order ID\n2021-01-09 09:00:00,EUR,500,Successful,Bank Transfer,500,0,o1\n";
        let f = parse(fiat.as_bytes()).unwrap();
        assert!(f.txs.is_empty() && f.note.is_some());
    }

    #[test]
    fn coinbase_two_line_converts_earn_and_sell_spread() {
        let t = "ID,Timestamp,Transaction Type,Asset,Quantity Transacted,Price Currency,Price at Transaction,Subtotal,Total (inclusive of fees and/or spread),Fees and/or Spread,Notes,Sender Address,Recipient Address\n\
a1,2024-03-05 07:58:17 UTC,Convert,BTC,0.00207457,EUR,€61000,€127.12,€130.39,€3.31,Converted 789.4581325 DOGE to 0.00207457 BTC,,\n\
a2,2024-03-05 07:58:16 UTC,Convert,DOGE,-789.4581325,EUR,€0.16,€130.39,€130.39,€0.00,Converted 789.4581325 DOGE to 0.00207457 BTC,,\n\
a3,2021-04-30 22:22:17 UTC,Sell,ETH,-0.17876925,EUR,€2276,€407.00,€405.04,€1.96,Sold 0.17876925 ETH for 400.94 EUR,,\n\
a4,2021-02-11 23:18:00 UTC,Receive,CGLD,0.42098173,EUR,€3.9,€1.64,€1.64,€0.00,Received 0.42098173 CGLD from Coinbase Earn,,\n";
        let f = parse(t.as_bytes()).unwrap();
        assert_eq!(f.txs.len(), 3);
        assert_eq!(
            f.txs[0].legs,
            vec![Leg::new("DOGE", -789.4581325), Leg::new("BTC", 0.00207457)]
        );
        let sell = &f.txs[1];
        let net: f64 = sell
            .legs
            .iter()
            .filter(|l| l.asset == "EUR")
            .map(|l| l.qty)
            .sum();
        assert!((net - 400.94).abs() < 1e-6);
        assert_eq!(f.txs[2].kind, TxKind::Reward);
    }
}
