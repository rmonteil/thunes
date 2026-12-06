//! Relevés PDF : on extrait le texte avec sa position, puis
//! - les soldes et valeurs (« Nouveau solde au… », « Valeur de votre contrat
//!   au… », « Total des versements »), chacun avec la phrase qui le justifie ;
//! - les opérations du tableau, compte par compte (voir `pdf_ops`), contrôlées
//!   ensuite par l'aperçu : ancien solde + opérations = nouveau solde.

use chrono::NaiveDate;

use super::pdf_layout::{self, Line};
use super::pdf_ops;
use super::text::{find_amounts, find_dates, normalize};
use super::{BalanceKind, Parsed, StatedBalance, StatedInvested, guess_institution};
use crate::error::{Error, Result};

pub fn parse(bytes: &[u8]) -> Result<Parsed> {
    let mut all = parse_all(bytes)?;
    let n = all.len();
    // Relevé multi-comptes : la section qui a le plus d'opérations, les autres signalées.
    let best = (0..n)
        .max_by_key(|&i| (all[i].operations.len(), std::cmp::Reverse(i)))
        .unwrap_or(0);
    let mut p = all.swap_remove(best);
    if n > 1 {
        p.notes.push(format!(
            "Ce relevé contient {n} comptes : seul celui-ci est repris ici. L'import en masse les propose tous."
        ));
    }
    Ok(p)
}

/// Lit un relevé PDF : une analyse par compte présent dans le relevé.
pub fn parse_all(bytes: &[u8]) -> Result<Vec<Parsed>> {
    // La lecture de certains PDF exotiques peut faire paniquer la bibliothèque :
    // on l'isole pour renvoyer une erreur plutôt que de fermer l'application.
    let lines = std::panic::catch_unwind(|| pdf_layout::extract(bytes))
        .map_err(|_| Error::Invalid("PDF illisible : mise en page non prise en charge".into()))?
        .map_err(|e| Error::Invalid(format!("PDF illisible : {e}")))?;
    if lines.is_empty() {
        return Err(Error::Invalid(
            "ce PDF ne contient pas de texte (document scanné ?) : il ne peut pas être lu automatiquement".into(),
        ));
    }
    Ok(parse_lines(&lines))
}

/// Fin de la période du relevé : « du 01/10/2026 au 31/10/2026 », sinon la
/// date du document. Le booléen dit si la période est écrite explicitement.
fn period_end(texts: &[String]) -> (Option<NaiveDate>, bool) {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)\bdu\s+(\d{1,2}/\d{1,2}/\d{4})\s+au\s+(\d{1,2}/\d{1,2}/\d{4})")
            .expect("regex période")
    });
    for t in texts {
        if let Some(c) = re.captures(t)
            && let Some(d) = super::text::parse_date(&c[2])
        {
            return (Some(d), true);
        }
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    (document_date(&refs), false)
}

/// Numéro de compte ou IBAN cité dans les lignes.
fn account_number(texts: &[String]) -> Option<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)(?:\bFR\d{2}(?:\s?[0-9A-Z]{4}){5}\s?[0-9A-Z]{1,3}\b|(?:n°|no|numéro|numero|compte)\s*:?\s*([0-9][0-9A-Z ]{5,22}[0-9A-Z]))")
            .expect("regex compte")
    });
    static IBAN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let iban = IBAN.get_or_init(|| {
        regex::Regex::new(r"\bFR\d{2}(?:\s?[0-9A-Z]{4}){5}\s?[0-9A-Z]{1,3}\b").expect("regex iban")
    });
    if let Some(m) = texts.iter().find_map(|t| iban.find(t)) {
        return Some(m.as_str().split_whitespace().collect());
    }
    texts.iter().find_map(|t| {
        re.captures(t)
            .filter(|c| {
                c.get(1)
                    .is_none_or(|m| m.as_str().chars().filter(char::is_ascii_digit).count() >= 6)
            })
            .map(|c| {
                c.get(1)
                    .map_or_else(|| c[0].to_owned(), |m| m.as_str().to_owned())
                    .split_whitespace()
                    .collect::<String>()
            })
    })
}

pub(crate) fn parse_lines(lines: &[Line]) -> Vec<Parsed> {
    let texts: Vec<String> = lines.iter().map(Line::text).collect();
    let all_text = normalize(&texts.join("\n"));
    let institution = guess_institution(&all_text);
    let (end, explicit_period) = period_end(&texts);

    // Découpage par compte : une section par « ancien solde », close par le « nouveau solde » qui suit.
    let kinds: Vec<Option<Kind>> = texts.iter().map(|t| classify(&normalize(t))).collect();
    let openings: Vec<usize> = (0..lines.len())
        .filter(|&i| matches!(kinds[i], Some(Kind::Opening)))
        .collect();
    let mut sections: Vec<(usize, usize)> = Vec::new();
    if openings.len() <= 1 {
        sections.push((0, lines.len()));
    } else {
        let mut start = 0;
        for (k, &o) in openings.iter().enumerate() {
            let next = openings.get(k + 1).copied().unwrap_or(lines.len());
            let close = (o + 1..next)
                .find(|&i| matches!(kinds[i], Some(Kind::Closing)))
                .map_or(next, |c| c + 1);
            sections.push((start, close));
            start = close;
        }
    }

    let mut out = Vec::new();
    let mut cols = None;
    for (start, stop) in sections {
        let section_text = texts[start..stop].join("\n");
        let mut p = parse_text_with(&section_text, end);
        if explicit_period {
            // « Nouveau solde en EUR » sans date : c'est la fin de la période écrite en tête.
            for b in p
                .balances
                .iter_mut()
                .filter(|b| b.date_guessed && Some(b.date) == end)
            {
                b.date_guessed = false;
            }
        }
        p.institution = institution.clone();
        p.account_hint = account_number(&texts[start..stop]);
        let (mut raw, c) = pdf_ops::extract(&lines[start..stop], end, cols.clone());
        cols = c.or(cols);
        if !raw.is_empty() {
            // « SOLDE AU 30/10 » avant la première opération : c'est l'ancien solde.
            let first_op = raw.iter().map(|r| r.op.date).min().expect("non vide");
            if !p.balances.iter().any(|b| b.kind == BalanceKind::Opening) {
                for b in p
                    .balances
                    .iter_mut()
                    .filter(|b| b.kind == BalanceKind::Closing && b.date < first_op)
                {
                    b.kind = BalanceKind::Opening;
                }
            }
            let opening = p
                .balances
                .iter()
                .filter(|b| b.kind == BalanceKind::Opening)
                .min_by_key(|b| b.date);
            let closing = p
                .balances
                .iter()
                .filter(|b| b.kind == BalanceKind::Closing)
                .max_by_key(|b| b.date);
            let guessed = raw.iter().filter(|o| o.sign_guessed).count();
            if let (Some(o), Some(c)) = (opening, closing) {
                match pdf_ops::fix_guessed_signs(&mut raw, o.value_cents, c.value_cents, p.totals) {
                    Some(n) if n > 0 => p.notes.push(format!(
                        "Sens de {n} opération(s) corrigé pour retomber sur le nouveau solde."
                    )),
                    _ => {}
                }
            }
            p.notes.retain(|n| !n.starts_with("PDF : seuls"));
            p.notes.push(format!(
                "PDF : {} opération(s) lue(s) dans le tableau du relevé.",
                raw.len()
            ));
            if guessed > 0 {
                p.notes.push(format!(
                    "Colonnes Débit / Crédit non repérées pour {guessed} opération(s) : sens déduit du libellé, à vérifier."
                ));
            }
            p.operations = raw.into_iter().map(|r| r.op).collect();
        }
        if !p.operations.is_empty() || !p.balances.is_empty() || !p.invested.is_empty() {
            out.push(p);
        }
    }
    if out.is_empty() {
        out.push(Parsed {
            format: "PDF".into(),
            institution,
            notes: vec!["Aucun solde ni valeur reconnus dans ce PDF.".into()],
            ..Default::default()
        });
    }
    out
}

/// Ligne classée selon ce qu'elle annonce.
enum Kind {
    Opening,
    Closing,
    Value,
    Invested,
    Totals,
}

fn classify(n: &str) -> Option<Kind> {
    let has = |keys: &[&str]| keys.iter().any(|k| n.contains(k));
    if has(&[
        "total des operations",
        "total des mouvements",
        "totaux des operations",
        "total operations",
    ]) {
        return Some(Kind::Totals);
    }
    if has(&[
        "ancien solde",
        "solde precedent",
        "solde initial",
        "solde au debut",
        "solde d'ouverture",
        "solde de debut",
    ]) {
        return Some(Kind::Opening);
    }
    if has(&[
        "total des versements",
        "versements nets",
        "versements cumules",
        "cumul des versements",
        "montant verse",
        "montant total verse",
        "capital investi",
        "total investi",
        "sommes versees",
        "versements bruts",
    ]) {
        return Some(Kind::Invested);
    }
    if has(&[
        "nouveau solde",
        "solde final",
        "solde au",
        "solde crediteur",
        "solde debiteur",
        "solde de fin",
        "solde a la date",
    ]) {
        return Some(Kind::Closing);
    }
    if has(&[
        "valeur de rachat",
        "valeur de votre",
        "valeur du contrat",
        "valeur totale",
        "valeur du portefeuille",
        "valorisation",
        "epargne atteinte",
        "epargne totale",
        "montant de votre epargne",
        "encours",
        "total du portefeuille",
        "montant total de votre",
    ]) {
        return Some(Kind::Value);
    }
    None
}

/// Date du document : « au 31/10/2026 » en priorité, sinon la plus récente trouvée.
fn document_date(lines: &[&str]) -> Option<NaiveDate> {
    for l in lines {
        let n = normalize(l);
        if let Some(pos) = n.find(" au ")
            && let Some((_, d)) = find_dates(&n[pos..]).first()
        {
            return Some(*d);
        }
    }
    lines
        .iter()
        .flat_map(|l| find_dates(l))
        .map(|(_, d)| d)
        .max()
}

#[cfg(test)]
pub fn parse_text(text: &str) -> Parsed {
    parse_text_with(text, None)
}

/// Soldes et valeurs écrits dans un texte. `doc_date` : date du relevé déjà
/// connue (sinon cherchée dans le texte), pour les montants non datés.
pub fn parse_text_with(text: &str, doc_date: Option<NaiveDate>) -> Parsed {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let all = normalize(text);
    let mut p = Parsed {
        format: "PDF".into(),
        institution: guess_institution(&all),
        ..Default::default()
    };
    let doc_date = doc_date.or_else(|| document_date(&lines));

    for (i, line) in lines.iter().enumerate() {
        let n = normalize(line);
        let Some(kind) = classify(&n) else { continue };
        // Le montant est parfois sur la ligne suivante.
        let mut amounts = find_amounts(line);
        let mut evidence = (*line).to_owned();
        if amounts.is_empty()
            && let Some(next) = lines.get(i + 1)
        {
            amounts = find_amounts(next);
            evidence = format!("{line} {next}");
        }
        let Some(&(_, last)) = amounts.last() else {
            continue;
        };
        let line_date = find_dates(&evidence).last().map(|(_, d)| *d);
        let (date, guessed) = match (line_date, doc_date) {
            (Some(d), _) => (d, false),
            (None, Some(d)) => (d, true),
            (None, None) => continue,
        };
        let negative = n.contains("debiteur") && last > 0;
        let value = if negative { -last } else { last };
        let evidence = evidence.chars().take(160).collect::<String>();
        match kind {
            Kind::Totals if amounts.len() >= 2 => {
                p.totals = Some((amounts[amounts.len() - 2].1.abs(), last.abs()));
            }
            Kind::Totals => {}
            Kind::Invested => p.invested.push(StatedInvested {
                date,
                cents: value,
                evidence,
            }),
            Kind::Opening | Kind::Closing | Kind::Value => {
                let kind = if matches!(kind, Kind::Opening) {
                    BalanceKind::Opening
                } else {
                    BalanceKind::Closing
                };
                let dup = p
                    .balances
                    .iter()
                    .any(|b| b.date == date && b.value_cents == value && b.kind == kind);
                if !dup {
                    p.balances.push(StatedBalance {
                        date,
                        value_cents: value,
                        kind,
                        evidence,
                        date_guessed: guessed,
                    });
                }
            }
        }
    }
    if p.balances.is_empty() && p.invested.is_empty() {
        p.notes
            .push("Aucun solde ni valeur reconnus dans ce PDF.".into());
    } else {
        p.notes.push(
            "PDF : seuls les soldes et valeurs sont repris (pas le détail des opérations). \
             Vérifie chaque montant avec l'extrait affiché."
                .into(),
        );
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn bank_statement() {
        let text = "La Banque Postale\nRelevé de vos comptes au 31/10/2026\nAncien solde au 30/09/2026 1 000,00\n\
            01/10 PRLV EDF 45,00\nTotal des opérations 545,00 300,00\nNouveau solde créditeur au 31/10/2026 755,00\n";
        let p = parse_text(text);
        assert_eq!(p.institution.as_deref(), Some("La Banque Postale"));
        assert_eq!(p.balances.len(), 2);
        assert_eq!(p.balances[0].kind, BalanceKind::Opening);
        assert_eq!(p.balances[0].value_cents, 100000);
        assert_eq!(p.balances[0].date, d("2026-09-30"));
        assert_eq!(p.balances[1].value_cents, 75500);
        assert_eq!(p.totals, Some((54500, 30000)));
    }

    #[test]
    fn life_insurance_statement() {
        let text = "Yomoni Vie — contrat assuré par Suravenir\nSituation de votre contrat au 30 juin 2026\n\
            Valeur de rachat\n12 345,67 €\nTotal des versements : 10 000,00 €\n";
        let p = parse_text(text);
        assert_eq!(p.institution.as_deref(), Some("Yomoni"));
        assert_eq!(p.balances.len(), 1);
        assert_eq!(p.balances[0].value_cents, 1234567);
        assert_eq!(p.balances[0].date, d("2026-06-30"));
        assert!(p.balances[0].date_guessed);
        assert_eq!(p.invested[0].cents, 1000000);
    }

    #[test]
    fn debit_balance_is_negative() {
        let p = parse_text("Solde débiteur au 31/10/2026 120,00\n");
        assert_eq!(p.balances[0].value_cents, -12000);
    }
}
