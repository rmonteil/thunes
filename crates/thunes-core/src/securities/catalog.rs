//! Catalogue intégré : titres courants des PEA et comptes-titres (ETF et actions),
//! indices suivis par les fonds et leur répartition par pays et secteur.
//!
//! Les répartitions sont des ordres de grandeur (fin 2025) : elles servent à voir
//! d'un coup d'œil où l'argent est placé, pas à un calcul au centième. Les frais
//! courants sont ceux publiés par les émetteurs ; l'utilisateur peut les corriger.

use super::{SecKind, Security};

/// Secteurs (classification GICS, libellés français).
pub const SECTORS: &[(&str, &str)] = &[
    ("it", "Technologie"),
    ("fin", "Finance"),
    ("hc", "Santé"),
    ("cd", "Consommation (luxe, auto, loisirs)"),
    ("cs", "Consommation courante"),
    ("ind", "Industrie"),
    ("com", "Communication et médias"),
    ("en", "Énergie"),
    ("mat", "Matériaux"),
    ("ut", "Services aux collectivités"),
    ("re", "Immobilier"),
];

pub struct Index {
    pub code: &'static str,
    pub label: &'static str,
    pub countries: &'static [(&'static str, f64)],
    pub sectors: &'static [(&'static str, f64)],
}

const WORLD_SECTORS: &[(&str, f64)] = &[
    ("it", 0.26),
    ("fin", 0.165),
    ("ind", 0.11),
    ("cd", 0.10),
    ("hc", 0.095),
    ("com", 0.085),
    ("cs", 0.055),
    ("en", 0.035),
    ("mat", 0.03),
    ("ut", 0.027),
    ("re", 0.02),
];
const US_SECTORS: &[(&str, f64)] = &[
    ("it", 0.33),
    ("fin", 0.13),
    ("cd", 0.105),
    ("com", 0.10),
    ("hc", 0.09),
    ("ind", 0.085),
    ("cs", 0.05),
    ("en", 0.03),
    ("ut", 0.025),
    ("re", 0.02),
    ("mat", 0.02),
];
const EUROPE_SECTORS: &[(&str, f64)] = &[
    ("fin", 0.23),
    ("ind", 0.18),
    ("hc", 0.14),
    ("cs", 0.09),
    ("cd", 0.08),
    ("it", 0.075),
    ("mat", 0.055),
    ("en", 0.045),
    ("ut", 0.045),
    ("com", 0.04),
    ("re", 0.01),
];
const EM_SECTORS: &[(&str, f64)] = &[
    ("it", 0.26),
    ("fin", 0.23),
    ("cd", 0.12),
    ("com", 0.10),
    ("ind", 0.07),
    ("mat", 0.06),
    ("en", 0.045),
    ("cs", 0.04),
    ("hc", 0.035),
    ("ut", 0.025),
    ("re", 0.015),
];

pub const INDICES: &[Index] = &[
    Index {
        code: "msci_world",
        label: "MSCI World (pays développés)",
        countries: &[
            ("US", 0.72),
            ("JP", 0.055),
            ("GB", 0.035),
            ("CA", 0.03),
            ("FR", 0.027),
            ("DE", 0.023),
            ("CH", 0.023),
            ("AU", 0.017),
            ("NL", 0.012),
            ("OTHER_DEV", 0.058),
        ],
        sectors: WORLD_SECTORS,
    },
    Index {
        code: "all_world",
        label: "Monde entier (MSCI ACWI, FTSE All-World)",
        countries: &[
            ("US", 0.63),
            ("JP", 0.055),
            ("GB", 0.033),
            ("CN", 0.028),
            ("CA", 0.027),
            ("FR", 0.024),
            ("TW", 0.02),
            ("IN", 0.02),
            ("DE", 0.02),
            ("CH", 0.02),
            ("OTHER_DEV", 0.073),
            ("OTHER_EM", 0.05),
        ],
        sectors: WORLD_SECTORS,
    },
    Index {
        code: "sp500",
        label: "S&P 500 (États-Unis)",
        countries: &[("US", 1.0)],
        sectors: US_SECTORS,
    },
    Index {
        code: "nasdaq100",
        label: "Nasdaq-100 (technologie américaine)",
        countries: &[("US", 0.97), ("OTHER_DEV", 0.03)],
        sectors: &[
            ("it", 0.52),
            ("com", 0.16),
            ("cd", 0.13),
            ("hc", 0.05),
            ("cs", 0.05),
            ("ind", 0.045),
            ("ut", 0.015),
            ("fin", 0.01),
            ("mat", 0.01),
            ("en", 0.005),
        ],
    },
    Index {
        code: "msci_em",
        label: "MSCI Emerging Markets (pays émergents)",
        countries: &[
            ("CN", 0.27),
            ("TW", 0.19),
            ("IN", 0.17),
            ("KR", 0.11),
            ("BR", 0.04),
            ("SA", 0.035),
            ("ZA", 0.03),
            ("MX", 0.02),
            ("OTHER_EM", 0.135),
        ],
        sectors: EM_SECTORS,
    },
    Index {
        code: "europe",
        label: "Europe (STOXX Europe 600, MSCI Europe)",
        countries: &[
            ("GB", 0.22),
            ("FR", 0.15),
            ("CH", 0.14),
            ("DE", 0.14),
            ("NL", 0.07),
            ("SE", 0.055),
            ("IT", 0.045),
            ("ES", 0.045),
            ("DK", 0.04),
            ("OTHER_EU", 0.095),
        ],
        sectors: EUROPE_SECTORS,
    },
    Index {
        code: "emu",
        label: "Zone euro (MSCI EMU, Euro Stoxx)",
        countries: &[
            ("FR", 0.30),
            ("DE", 0.27),
            ("NL", 0.15),
            ("ES", 0.09),
            ("IT", 0.085),
            ("OTHER_EU", 0.105),
        ],
        sectors: EUROPE_SECTORS,
    },
    Index {
        code: "cac40",
        label: "CAC 40 (France)",
        countries: &[("FR", 1.0)],
        sectors: &[
            ("cd", 0.22),
            ("ind", 0.21),
            ("cs", 0.10),
            ("fin", 0.10),
            ("hc", 0.08),
            ("mat", 0.07),
            ("it", 0.07),
            ("en", 0.06),
            ("ut", 0.04),
            ("com", 0.03),
            ("re", 0.02),
        ],
    },
    Index {
        code: "japan",
        label: "Japon (MSCI Japan, Topix)",
        countries: &[("JP", 1.0)],
        sectors: WORLD_SECTORS,
    },
];

pub fn index(code: &str) -> Option<&'static Index> {
    INDICES.iter().find(|i| i.code == code)
}

/// Titre du catalogue.
pub struct Entry {
    pub isin: &'static str,
    pub name: &'static str,
    pub symbol: &'static str,
    pub kind: SecKind,
    /// Indice (fonds) ou secteur (action).
    pub index_or_sector: &'static str,
    pub ter: Option<f64>,
    pub pea: bool,
    /// Autres mots pour le retrouver (« monde », « cac »…).
    pub aliases: &'static str,
}

const fn etf(
    isin: &'static str,
    name: &'static str,
    symbol: &'static str,
    index: &'static str,
    ter: f64,
    pea: bool,
    aliases: &'static str,
) -> Entry {
    Entry {
        isin,
        name,
        symbol,
        kind: SecKind::Etf,
        index_or_sector: index,
        ter: Some(ter),
        pea,
        aliases,
    }
}
const fn stock(
    isin: &'static str,
    name: &'static str,
    symbol: &'static str,
    sector: &'static str,
    pea: bool,
) -> Entry {
    Entry {
        isin,
        name,
        symbol,
        kind: SecKind::Action,
        index_or_sector: sector,
        ter: None,
        pea,
        aliases: "",
    }
}

pub const ENTRIES: &[Entry] = &[
    // ETF éligibles au PEA
    etf(
        "FR001400U5Q4",
        "Amundi PEA Monde (MSCI World) UCITS ETF",
        "DCAM.PA",
        "msci_world",
        0.0020,
        true,
        "dcam monde world",
    ),
    etf(
        "IE0002XZSHO1",
        "iShares MSCI World Swap PEA UCITS ETF",
        "WPEA.PA",
        "msci_world",
        0.0025,
        true,
        "wpea monde world",
    ),
    etf(
        "LU1681043599",
        "Amundi MSCI World UCITS ETF EUR (C)",
        "CW8.PA",
        "msci_world",
        0.0038,
        true,
        "cw8 monde world",
    ),
    etf(
        "FR0011871128",
        "Amundi PEA S&P 500 UCITS ETF",
        "PSP5.PA",
        "sp500",
        0.0012,
        true,
        "psp5 sp500 s&p usa etats-unis",
    ),
    etf(
        "FR0011550185",
        "BNP Paribas Easy S&P 500 UCITS ETF EUR (C)",
        "ESE.PA",
        "sp500",
        0.0015,
        true,
        "ese sp500 s&p usa etats-unis",
    ),
    etf(
        "FR0011871110",
        "Amundi PEA Nasdaq-100 UCITS ETF",
        "PUST.PA",
        "nasdaq100",
        0.0030,
        true,
        "pust nasdaq tech",
    ),
    etf(
        "FR0013412020",
        "Amundi PEA MSCI Emerging Markets UCITS ETF",
        "PAEEM.PA",
        "msci_em",
        0.0030,
        true,
        "paeem emergents emerging",
    ),
    etf(
        "FR0007052782",
        "Amundi CAC 40 UCITS ETF Dist",
        "C40.PA",
        "cac40",
        0.0025,
        true,
        "c40 cac france",
    ),
    // ETF de compte-titres (non éligibles au PEA)
    etf(
        "IE00B4L5Y983",
        "iShares Core MSCI World UCITS ETF (Acc)",
        "IWDA.AS",
        "msci_world",
        0.0020,
        false,
        "iwda swda monde world",
    ),
    etf(
        "IE00BK5BQT80",
        "Vanguard FTSE All-World UCITS ETF (Acc)",
        "VWCE.DE",
        "all_world",
        0.0019,
        false,
        "vwce monde all world",
    ),
    etf(
        "IE00B3RBWM25",
        "Vanguard FTSE All-World UCITS ETF (Dist)",
        "VWRL.AS",
        "all_world",
        0.0019,
        false,
        "vwrl monde all world",
    ),
    etf(
        "IE00B5BMR087",
        "iShares Core S&P 500 UCITS ETF (Acc)",
        "CSPX.AS",
        "sp500",
        0.0007,
        false,
        "cspx sxr8 sp500 s&p usa",
    ),
    etf(
        "IE00BKM4GZ66",
        "iShares Core MSCI EM IMI UCITS ETF (Acc)",
        "EMIM.AS",
        "msci_em",
        0.0018,
        false,
        "emim emergents emerging",
    ),
    // Actions du CAC 40
    stock("FR0000120271", "TotalEnergies", "TTE.PA", "en", true),
    stock("FR0000121014", "LVMH", "MC.PA", "cd", true),
    stock("FR0000120073", "Air Liquide", "AI.PA", "mat", true),
    stock("FR0000120321", "L'Oréal", "OR.PA", "cs", true),
    stock("FR0000120578", "Sanofi", "SAN.PA", "hc", true),
    stock("FR0000121972", "Schneider Electric", "SU.PA", "ind", true),
    stock("FR0000131104", "BNP Paribas", "BNP.PA", "fin", true),
    stock("FR0000120628", "AXA", "CS.PA", "fin", true),
    stock("NL0000235190", "Airbus", "AIR.PA", "ind", true),
    stock("FR0000052292", "Hermès International", "RMS.PA", "cd", true),
    stock("FR0000073272", "Safran", "SAF.PA", "ind", true),
    stock("FR0000125486", "Vinci", "DG.PA", "ind", true),
    stock("FR0000120644", "Danone", "BN.PA", "cs", true),
    stock("FR0000121485", "Kering", "KER.PA", "cd", true),
    stock("FR0000121667", "EssilorLuxottica", "EL.PA", "hc", true),
    stock("FR0000045072", "Crédit Agricole", "ACA.PA", "fin", true),
    stock("FR0000133308", "Orange", "ORA.PA", "com", true),
    stock("FR0000130809", "Société Générale", "GLE.PA", "fin", true),
    stock("FR0010208488", "Engie", "ENGI.PA", "ut", true),
    stock("FR0000125338", "Capgemini", "CAP.PA", "it", true),
    stock("FR001400AJ45", "Michelin", "ML.PA", "cd", true),
    stock("NL00150001Q9", "Stellantis", "STLAP.PA", "cd", true),
    stock("FR0000125007", "Saint-Gobain", "SGO.PA", "ind", true),
    stock("FR0000120693", "Pernod Ricard", "RI.PA", "cs", true),
    stock("FR0014003TT8", "Dassault Systèmes", "DSY.PA", "it", true),
    stock("FR0010307819", "Legrand", "LR.PA", "ind", true),
    stock("FR0000121329", "Thales", "HO.PA", "ind", true),
    stock("NL0000226223", "STMicroelectronics", "STMPA.PA", "it", true),
    stock("FR0000130577", "Publicis Groupe", "PUB.PA", "com", true),
    stock("FR0000124141", "Veolia Environnement", "VIE.PA", "ut", true),
    stock("FR0000131906", "Renault", "RNO.PA", "cd", true),
    stock("FR0000120172", "Carrefour", "CA.PA", "cs", true),
    stock("FR0000120503", "Bouygues", "EN.PA", "ind", true),
    stock("FR0000120404", "Accor", "AC.PA", "cd", true),
    stock(
        "FR0013326246",
        "Unibail-Rodamco-Westfield",
        "URW.PA",
        "re",
        true,
    ),
    stock("FR0014000MR3", "Eurofins Scientific", "ERF.PA", "hc", true),
    stock("FR0000051807", "Teleperformance", "TEP.PA", "ind", true),
    stock("FR0010220475", "Alstom", "ALO.PA", "ind", true),
    // Grandes valeurs américaines (compte-titres)
    stock("US0378331005", "Apple", "AAPL", "it", false),
    stock("US5949181045", "Microsoft", "MSFT", "it", false),
    stock("US67066G1040", "Nvidia", "NVDA", "it", false),
    stock("US0231351067", "Amazon", "AMZN", "cd", false),
    stock("US02079K3059", "Alphabet (Google) A", "GOOGL", "com", false),
    stock("US30303M1027", "Meta Platforms", "META", "com", false),
    stock("US88160R1014", "Tesla", "TSLA", "cd", false),
];

pub fn entry(isin: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.isin == isin)
}

impl Entry {
    pub fn security(&self) -> Security {
        let fund = self.kind.is_fund();
        Security {
            isin: self.isin.into(),
            name: self.name.into(),
            symbol: Some(self.symbol.into()),
            currency: if self.symbol.contains('.') {
                "EUR".into()
            } else {
                "USD".into()
            },
            kind: self.kind,
            index_code: fund.then(|| self.index_or_sector.into()),
            country: (!fund).then(|| country_of_isin(self.isin).into()),
            sector: (!fund).then(|| self.index_or_sector.into()),
            ter: self.ter,
            pea: Some(self.pea),
        }
    }
}

fn fold(s: &str) -> String {
    crate::import::text::normalize(s)
}

/// Titres du catalogue qui correspondent à une recherche (nom, ISIN, mnémonique, mots clés).
pub fn search(query: &str, limit: usize) -> Vec<&'static Entry> {
    let q = fold(query);
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(usize, &Entry)> = ENTRIES
        .iter()
        .filter_map(|e| {
            let hay = fold(&format!(
                "{} {} {} {}",
                e.name,
                e.isin,
                e.symbol.split('.').next().unwrap_or(""),
                e.aliases
            ));
            if !words.iter().all(|w| hay.contains(w)) {
                return None;
            }
            // ISIN ou mnémonique exacts d'abord, puis début du nom.
            let rank = if fold(e.isin) == q || fold(e.symbol.split('.').next().unwrap_or("")) == q {
                0
            } else if fold(e.name).starts_with(&q) {
                1
            } else {
                2
            };
            Some((rank, e))
        })
        .collect();
    hits.sort_by_key(|(r, e)| (*r, e.name));
    hits.into_iter().take(limit).map(|(_, e)| e).collect()
}

/// Pays d'émission d'après le préfixe de l'ISIN (fiable pour une action, pas pour un fonds).
pub fn country_of_isin(isin: &str) -> &str {
    match isin.get(..2) {
        Some("XS") | Some("EU") | None => "?",
        Some(p) => p,
    }
}

/// Répartition (pays, secteurs) d'un titre, et si elle est connue.
pub fn breakdown(s: &Security) -> (Vec<(String, f64)>, Vec<(String, f64)>, bool) {
    let norm = |v: &[(&str, f64)]| -> Vec<(String, f64)> {
        let sum: f64 = v.iter().map(|x| x.1).sum();
        v.iter().map(|(c, w)| ((*c).to_owned(), w / sum)).collect()
    };
    let unknown = || vec![("?".to_owned(), 1.0)];
    if let Some(i) = s.index_code.as_deref().and_then(index) {
        return (norm(i.countries), norm(i.sectors), true);
    }
    if s.kind == SecKind::Action {
        let country = s
            .country
            .clone()
            .unwrap_or_else(|| country_of_isin(&s.isin).to_owned());
        let sector = s
            .sector
            .clone()
            .filter(|x| SECTORS.iter().any(|(c, _)| c == x));
        let known = sector.is_some() && country != "?";
        return (
            vec![(country, 1.0)],
            vec![(sector.unwrap_or_else(|| "?".into()), 1.0)],
            known,
        );
    }
    (unknown(), unknown(), false)
}

pub fn sector_label(code: &str) -> String {
    SECTORS
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("Non renseigné", |(_, l)| l)
        .to_owned()
}

pub fn kind_label(code: &str) -> &'static str {
    match code {
        "etf" => "ETF (fonds indiciels)",
        "action" => "Actions",
        "fonds" => "Fonds (OPCVM)",
        "obligation" => "Obligations",
        _ => "Autres titres",
    }
}

const COUNTRIES: &[(&str, &str)] = &[
    ("US", "États-Unis"),
    ("FR", "France"),
    ("JP", "Japon"),
    ("GB", "Royaume-Uni"),
    ("CA", "Canada"),
    ("DE", "Allemagne"),
    ("CH", "Suisse"),
    ("AU", "Australie"),
    ("NL", "Pays-Bas"),
    ("CN", "Chine"),
    ("TW", "Taïwan"),
    ("IN", "Inde"),
    ("KR", "Corée du Sud"),
    ("BR", "Brésil"),
    ("SA", "Arabie saoudite"),
    ("ZA", "Afrique du Sud"),
    ("MX", "Mexique"),
    ("SE", "Suède"),
    ("DK", "Danemark"),
    ("IT", "Italie"),
    ("ES", "Espagne"),
    ("BE", "Belgique"),
    ("IE", "Irlande"),
    ("LU", "Luxembourg"),
    ("FI", "Finlande"),
    ("NO", "Norvège"),
    ("AT", "Autriche"),
    ("PT", "Portugal"),
    ("HK", "Hong Kong"),
    ("SG", "Singapour"),
    ("NZ", "Nouvelle-Zélande"),
    ("IL", "Israël"),
    ("OTHER_DEV", "Autres pays développés"),
    ("OTHER_EM", "Autres pays émergents"),
    ("OTHER_EU", "Autres pays d'Europe"),
];

pub fn country_label(code: &str) -> String {
    COUNTRIES.iter().find(|(c, _)| *c == code).map_or_else(
        || {
            if code == "?" {
                "Non renseigné".into()
            } else {
                code.to_owned()
            }
        },
        |(_, l)| (*l).to_owned(),
    )
}

pub fn region_of(code: &str) -> &'static str {
    match code {
        "US" | "CA" => "na",
        "JP" => "jp",
        "AU" | "HK" | "SG" | "NZ" | "IL" | "OTHER_DEV" => "dev",
        "CN" | "TW" | "IN" | "KR" | "BR" | "SA" | "ZA" | "MX" | "OTHER_EM" => "em",
        "?" => "?",
        _ => "eu",
    }
}

pub fn region_label(code: &str) -> String {
    match code {
        "na" => "Amérique du Nord",
        "eu" => "Europe",
        "jp" => "Japon",
        "dev" => "Autres pays développés",
        "em" => "Pays émergents",
        _ => "Non renseigné",
    }
    .into()
}

/// Secteur d'après le libellé anglais de la recherche de cours (Yahoo).
pub fn sector_from_english(s: &str) -> Option<&'static str> {
    Some(match s.to_ascii_lowercase().as_str() {
        "technology" | "information technology" => "it",
        "financial services" | "financials" | "financial" => "fin",
        "healthcare" | "health care" => "hc",
        "consumer cyclical" | "consumer discretionary" => "cd",
        "consumer defensive" | "consumer staples" => "cs",
        "industrials" => "ind",
        "communication services" => "com",
        "energy" => "en",
        "basic materials" | "materials" => "mat",
        "utilities" => "ut",
        "real estate" => "re",
        _ => return None,
    })
}
