//! Contrôle des chiffres : chaque nombre de la réponse doit se retrouver dans
//! les résultats des outils (ou dans la question). Ceux qu'on ne retrouve pas
//! sont signalés à l'utilisateur : ils viennent du modèle, pas de ses données.

use serde_json::Value;

/// Un nombre lu dans un texte, avec son écriture d'origine.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub text: String,
    /// Lectures possibles (« 1.234 » peut valoir 1,234 ou 1 234).
    pub values: Vec<f64>,
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\u{a0}' || c == '\u{202f}'
}

/// Nombres écrits dans un texte, à la française (« 12 345,67 € », « 3,5 % »,
/// « 12 k€ », « 1,2 M€ ») ou à l'anglaise (« 12345.67 »).
pub fn numbers_in(text: &str) -> Vec<Found> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit()
            || (i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_'))
        {
            i += 1;
            continue;
        }
        let start = i;
        let mut raw = String::new();
        while i < chars.len() {
            let c = chars[i];
            let separator =
                (c == '.' || c == ',') && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit());
            if c.is_ascii_digit() || separator {
                raw.push(c);
                i += 1;
            } else if is_space(c)
                && chars
                    .get(i + 1..i + 4)
                    .is_some_and(|g| g.iter().all(|d| d.is_ascii_digit()))
                && !chars.get(i + 4).is_some_and(|d| d.is_ascii_digit())
                && raw.chars().rev().take_while(|d| d.is_ascii_digit()).count() <= 3
            {
                // Espace de milliers.
                i += 1;
            } else {
                break;
            }
        }
        let mut values = readings(&raw);
        // Multiplicateurs : « 12 k€ », « 1,2 M€ », « 3 millions ».
        let mut j = i;
        while chars.get(j).is_some_and(|c| is_space(*c)) {
            j += 1;
        }
        let rest: String = chars[j..chars.len().min(j + 8)]
            .iter()
            .collect::<String>()
            .to_lowercase();
        let mult = if rest.starts_with("k€") || rest.starts_with("k ") || rest == "k" {
            1_000.0
        } else if rest.starts_with("m€") || rest.starts_with("million") {
            1_000_000.0
        } else if rest.starts_with("md€") || rest.starts_with("milliard") {
            1_000_000_000.0
        } else {
            1.0
        };
        if mult != 1.0 {
            values = values.into_iter().map(|v| v * mult).collect();
        }
        out.push(Found {
            text: chars[start..i].iter().collect::<String>().trim().to_owned(),
            values,
        });
    }
    out
}

/// Lectures possibles d'un nombre sans espaces.
fn readings(raw: &str) -> Vec<f64> {
    let has_dot = raw.contains('.');
    let has_comma = raw.contains(',');
    let parse = |s: String| s.parse::<f64>().ok();
    let mut v = Vec::new();
    if has_dot && has_comma {
        // Le dernier séparateur est la décimale.
        let (thousands, decimal) = if raw.rfind('.') > raw.rfind(',') {
            (',', '.')
        } else {
            ('.', ',')
        };
        v.extend(parse(raw.replace(thousands, "").replace(decimal, ".")));
    } else if has_dot || has_comma {
        let sep = if has_dot { '.' } else { ',' };
        let groups: Vec<&str> = raw.split(sep).collect();
        if groups.len() == 2 {
            v.extend(parse(raw.replace(sep, ".")));
        }
        // « 1.234 » ou « 1,234 » peut aussi être un séparateur de milliers.
        if groups.len() >= 2 && groups[1..].iter().all(|g| g.len() == 3) {
            v.extend(parse(raw.replace(sep, "")));
        }
    } else {
        v.extend(parse(raw.to_owned()));
    }
    v
}

/// Tous les nombres présents dans un résultat d'outil (valeurs et textes).
pub fn collect_numbers(v: &Value, out: &mut Vec<f64>) {
    match v {
        Value::Number(n) => {
            if let Some(x) = n.as_f64() {
                out.push(x);
            }
        }
        Value::String(s) => {
            for f in numbers_in(s) {
                out.extend(f.values);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_numbers(x, out)),
        Value::Object(o) => o.values().for_each(|x| collect_numbers(x, out)),
        Value::Bool(_) | Value::Null => {}
    }
}

/// Vrai si `x` correspond à un nombre connu, à l'arrondi près : 12 346 pour
/// 12 345,67 ; 3,5 % pour 0,035 ; 12 k€ pour 12 040.
fn matches(x: f64, known: &[f64]) -> bool {
    let close = |a: f64, b: f64| {
        let tol = (0.5f64).max(b.abs() * 0.01);
        (a - b).abs() <= tol || (a.abs() - b.abs()).abs() <= tol
    };
    known
        .iter()
        .any(|&k| close(x, k) || (k.abs() <= 2.0 && close(x, k * 100.0)))
}

/// Nombres de la réponse qu'on ne retrouve ni dans les résultats des outils ni
/// dans la question. Les petits nombres (moins de 13 : mois, comptes,
/// personnes…) et les années sont ignorés.
pub fn unverified(answer: &str, question: &str, known: &[f64]) -> Vec<String> {
    let mut asked = Vec::new();
    for f in numbers_in(question) {
        asked.extend(f.values);
    }
    let mut out: Vec<String> = Vec::new();
    for f in numbers_in(answer) {
        let trivial = f
            .values
            .iter()
            .all(|v| v.abs() < 13.0 || (v.fract() == 0.0 && (1900.0..=2100.0).contains(v)));
        if trivial {
            continue;
        }
        let ok = f
            .values
            .iter()
            .any(|&v| matches(v, known) || asked.iter().any(|&a| (a - v).abs() < 1e-9));
        if !ok && !out.contains(&f.text) {
            out.push(f.text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vals(s: &str) -> Vec<Vec<f64>> {
        numbers_in(s).into_iter().map(|f| f.values).collect()
    }

    #[test]
    fn lit_les_nombres_a_la_francaise() {
        assert_eq!(
            vals("Tu as 12 345,67 € et 3,5 %"),
            vec![vec![12_345.67], vec![3.5]]
        );
        assert_eq!(vals("12\u{202f}345 €"), vec![vec![12_345.0]]);
        assert_eq!(vals("environ 12 k€"), vec![vec![12_000.0]]);
        assert_eq!(vals("1,2 M€"), vec![vec![1_200_000.0]]);
        assert_eq!(vals("1.234"), vec![vec![1.234, 1234.0]]);
        assert_eq!(vals("1,234.56"), vec![vec![1234.56]]);
        // Les chiffres collés à des lettres ne sont pas des montants.
        assert_eq!(vals("PEA2 et le 2086"), vec![vec![2086.0]]);
        // Deux nombres séparés par un espace mais pas des milliers.
        assert_eq!(vals("en 2025 1500 €"), vec![vec![2025.0], vec![1500.0]]);
    }

    #[test]
    fn signale_les_chiffres_absents_des_donnees() {
        let data = json!({"total_eur": 12_345.67, "rate": 0.035, "label": "Loyer 850 €"});
        let mut known = Vec::new();
        collect_numbers(&data, &mut known);
        let answer = "Ton patrimoine vaut 12 346 €, rendement 3,5 %, loyer 850 €. Tu pourrais gagner 4 200 € en 2027 sur 3 comptes.";
        assert_eq!(unverified(answer, "", &known), vec!["4 200".to_owned()]);
        // Un nombre de la question n'est pas suspect.
        assert!(unverified("Avec 4 200 € de plus", "et si j'ajoute 4200 € ?", &known).is_empty());
    }
}
