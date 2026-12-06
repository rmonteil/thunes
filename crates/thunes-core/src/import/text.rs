//! Petits outils de lecture : encodage, montants et dates « à la française ».

use chrono::NaiveDate;

use crate::model::Cents;

/// Décode un fichier texte : UTF-8 si possible, sinon Windows-1252 (encodage
/// habituel des exports bancaires français). Retire l'éventuel BOM.
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

/// Minuscules sans accents ni espaces superflus, pour comparer des intitulés.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            '\u{a0}' | '\u{202f}' | '\t' | '_' => ' ',
            c => c,
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(c);
    }
    out.trim_end().to_owned()
}

/// Lit un montant : « 1 234,56 », « -12.5 », « 1.234,56 € », « (45,00) », « 12,00- »…
/// Ne passe jamais par un flottant.
pub fn parse_amount(raw: &str) -> Option<Cents> {
    let mut s: String = raw
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '€' | '\'' | '"'))
        .collect();
    for suffix in ["EUR", "eur", "EUROS", "euros"] {
        if let Some(t) = s.strip_suffix(suffix) {
            s = t.to_owned();
        }
    }
    if s.is_empty() {
        return None;
    }
    let mut negative = false;
    if s.starts_with('(') && s.ends_with(')') {
        negative = true;
        s = s[1..s.len() - 1].to_owned();
    }
    if let Some(t) = s.strip_suffix('-') {
        negative = !negative;
        s = t.to_owned();
    }
    if let Some(t) = s.strip_prefix('-').or_else(|| s.strip_prefix('−')) {
        negative = !negative;
        s = t.to_owned();
    } else if let Some(t) = s.strip_prefix('+') {
        s = t.to_owned();
    }
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
    {
        return None;
    }
    // Séparateur décimal : le dernier des deux s'ils sont présents, sinon
    // « , » ou « . » suivi d'au plus 2 chiffres (1.234 = mille deux cent trente-quatre).
    let last_comma = s.rfind(',');
    let last_dot = s.rfind('.');
    let decimal = match (last_comma, last_dot) {
        (Some(c), Some(d)) => Some(c.max(d)),
        (Some(p), None) | (None, Some(p)) => {
            let after = s.len() - p - 1;
            let count = s.matches(s.as_bytes()[p] as char).count();
            if count == 1 && after != 3 {
                Some(p)
            } else {
                None
            }
        }
        (None, None) => None,
    };
    let (int_part, frac_part) = match decimal {
        Some(p) => (&s[..p], &s[p + 1..]),
        None => (&s[..], ""),
    };
    let int_digits: String = int_part.chars().filter(char::is_ascii_digit).collect();
    if frac_part.contains([',', '.']) || (int_digits.is_empty() && frac_part.is_empty()) {
        return None;
    }
    let int: i64 = if int_digits.is_empty() {
        0
    } else {
        int_digits.parse().ok()?
    };
    let mut frac: String = frac_part.chars().take(3).collect();
    while frac.len() < 3 {
        frac.push('0');
    }
    let milli: i64 = frac.parse().ok()?;
    let cents = int.checked_mul(100)? + (milli + 5) / 10;
    Some(if negative { -cents } else { cents })
}

const MONTHS: [&str; 12] = [
    "janvier",
    "fevrier",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "aout",
    "septembre",
    "octobre",
    "novembre",
    "decembre",
];

/// Lit une date isolée : 31/12/2026, 31/12/26, 2026-12-31, 31-12-2026, 31.12.2026,
/// 20261231 (OFX, éventuellement suivi de l'heure), « 31 décembre 2026 ».
pub fn parse_date(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim().trim_matches('"');
    // année sur 2 chiffres : à traiter avant %Y, qui accepterait « 26 » comme l'an 26
    if s.len() == 8
        && s.as_bytes()[5] == b'/'
        && let Ok(d) = NaiveDate::parse_from_str(s, "%d/%m/%y")
    {
        return Some(d);
    }
    for fmt in ["%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y", "%d.%m.%Y", "%Y/%m/%d"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, fmt) {
            return Some(d);
        }
    }
    // Date ISO suivie d'une heure (2026-12-31T00:00:00)
    if s.len() > 10
        && s.as_bytes()[4] == b'-'
        && let Ok(d) = NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d")
    {
        return Some(d);
    }
    if s.len() >= 8 && s[..8].chars().all(|c| c.is_ascii_digit()) {
        return NaiveDate::parse_from_str(&s[..8], "%Y%m%d").ok();
    }
    let n = normalize(s);
    let parts: Vec<&str> = n.split(' ').collect();
    if parts.len() == 3 {
        let day: u32 = parts[0].trim_end_matches("er").parse().ok()?;
        let month = MONTHS.iter().position(|m| {
            parts[1].trim_end_matches('.').len() >= 3
                && m.starts_with(parts[1].trim_end_matches('.'))
        })? as u32
            + 1;
        let year: i32 = parts[2].parse().ok()?;
        return NaiveDate::from_ymd_opt(year, month, day);
    }
    None
}

/// Toutes les dates trouvées dans une ligne de texte libre, avec leur position.
pub fn find_dates(line: &str) -> Vec<(usize, NaiveDate)> {
    let re = date_regex();
    re.find_iter(line)
        .filter_map(|m| parse_date(m.as_str()).map(|d| (m.start(), d)))
        .collect()
}

/// Tous les montants « avec centimes » trouvés dans une ligne de texte libre.
pub fn find_amounts(line: &str) -> Vec<(usize, Cents)> {
    let re = amount_regex();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(m) = re.find_at(line, at) {
        // Un montant ne commence pas au milieu d'un nombre (« 2026 123,45 » ≠ « 026 123,45 »).
        let glued = m.as_str().starts_with(|c: char| c.is_ascii_digit())
            && line[..m.start()].ends_with(|c: char| c.is_ascii_digit() || c == ',' || c == '.');
        if glued {
            at = m.start() + line[m.start()..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if let Some(c) = parse_amount(m.as_str()) {
            out.push((m.start(), c));
        }
        at = m.end();
    }
    out
}

fn date_regex() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(
            r"(?i)\b(\d{1,2}/\d{1,2}/\d{4}|\d{4}-\d{2}-\d{2}|\d{1,2}(?:er)?\s+(?:janv|f[ée]vr|mars|avr|mai|juin|juil|ao[uû]t|sept|oct|nov|d[ée]c)[a-zéû]*\.?\s+\d{4})\b",
        )
        .expect("regex date")
    })
}

fn amount_regex() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        // 1 234,56 / 1.234,56 / 1234,56 / -12,00 — on exige les centimes pour ne
        // pas confondre un montant avec un numéro de compte ou une année.
        regex::Regex::new(r"[-+−]?\s?\d{1,3}(?:[ \u{a0}\u{202f}.]\d{3})*,\d{2}\b|[-+−]?\d+,\d{2}\b")
            .expect("regex montant")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn amounts() {
        assert_eq!(parse_amount("1 234,56"), Some(123456));
        assert_eq!(parse_amount("1\u{a0}234,56 €"), Some(123456));
        assert_eq!(parse_amount("-12.5"), Some(-1250));
        assert_eq!(parse_amount("1.234,56"), Some(123456));
        assert_eq!(parse_amount("1,234.56"), Some(123456));
        assert_eq!(parse_amount("1.234"), Some(123400));
        assert_eq!(parse_amount("(45,00)"), Some(-4500));
        assert_eq!(parse_amount("12,00-"), Some(-1200));
        assert_eq!(parse_amount("+3"), Some(300));
        assert_eq!(parse_amount("abc"), None);
        assert_eq!(parse_amount(""), None);
        assert_eq!(parse_amount("12/10/2026"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("31/12/2026"), Some(d("2026-12-31")));
        assert_eq!(parse_date("31/12/26"), Some(d("2026-12-31")));
        assert_eq!(parse_date("2026-12-31"), Some(d("2026-12-31")));
        assert_eq!(parse_date("20261231120000[+1:CET]"), Some(d("2026-12-31")));
        assert_eq!(parse_date("1er décembre 2026"), Some(d("2026-12-01")));
        assert_eq!(parse_date("15 févr. 2026"), Some(d("2026-02-15")));
        assert_eq!(parse_date("hier"), None);
    }

    #[test]
    fn free_text() {
        let line = "SOLDE CREDITEUR AU 31/10/2026 1 234,56";
        assert_eq!(find_dates(line)[0].1, d("2026-10-31"));
        assert_eq!(find_amounts(line).last().unwrap().1, 123456);
        assert_eq!(find_amounts("Compte n° 12345678 année 2026"), vec![]);
        let v: Vec<i64> = find_amounts("au 30/09/2026 123 456,78")
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(v, vec![12345678]);
        let v: Vec<i64> = find_amounts("Total 545,00 300,00")
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(v, vec![54500, 30000]);
    }

    #[test]
    fn decoding() {
        assert_eq!(decode(b"Libell\xe9"), "Libellé");
        assert_eq!(decode("\u{feff}Libellé".as_bytes()), "Libellé");
        assert_eq!(normalize("  Date  d'Opération "), "date d'operation");
    }
}
