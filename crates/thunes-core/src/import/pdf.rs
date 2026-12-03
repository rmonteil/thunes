//! Relevés PDF : on extrait le texte puis on cherche les soldes et valeurs
//! (« Nouveau solde au… », « Valeur de votre contrat au… », « Total des versements »).
//! La mise en page des PDF varie trop pour en tirer les opérations de façon
//! fiable : on ne retient que des montants, chacun avec la phrase qui le justifie.

use chrono::NaiveDate;

use super::text::{find_amounts, find_dates, normalize};
use super::{BalanceKind, Parsed, StatedBalance, StatedInvested, guess_institution};
use crate::error::{Error, Result};

pub fn parse(bytes: &[u8]) -> Result<Parsed> {
    // La lecture de certains PDF exotiques peut faire paniquer la bibliothèque :
    // on l'isole pour renvoyer une erreur plutôt que de fermer l'application.
    let text = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(bytes))
        .map_err(|_| Error::Invalid("PDF illisible : mise en page non prise en charge".into()))?
        .map_err(|e| Error::Invalid(format!("PDF illisible : {e}")))?;
    if text.trim().is_empty() {
        return Err(Error::Invalid(
            "ce PDF ne contient pas de texte (document scanné ?) : il ne peut pas être lu automatiquement".into(),
        ));
    }
    Ok(parse_text(&text))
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
    if has(&["total des operations", "total des mouvements", "totaux des operations", "total operations"]) {
        return Some(Kind::Totals);
    }
    if has(&["ancien solde", "solde precedent", "solde initial", "solde au debut", "solde d'ouverture", "solde de debut"]) {
        return Some(Kind::Opening);
    }
    if has(&["total des versements", "versements nets", "versements cumules", "cumul des versements", "montant verse",
        "montant total verse", "capital investi", "total investi", "sommes versees", "versements bruts"])
    {
        return Some(Kind::Invested);
    }
    if has(&["nouveau solde", "solde final", "solde au", "solde crediteur", "solde debiteur", "solde de fin", "solde a la date"]) {
        return Some(Kind::Closing);
    }
    if has(&["valeur de rachat", "valeur de votre", "valeur du contrat", "valeur totale", "valeur du portefeuille",
        "valorisation", "epargne atteinte", "epargne totale", "montant de votre epargne", "encours", "total du portefeuille",
        "montant total de votre"])
    {
        return Some(Kind::Value);
    }
    None
}

/// Date du document : « au 31/10/2026 » en priorité, sinon la plus récente trouvée.
fn document_date(lines: &[&str]) -> Option<NaiveDate> {
    for l in lines {
        let n = normalize(l);
        if let Some(pos) = n.find(" au ")
            && let Some((_, d)) = find_dates(&n[pos..]).first() {
                return Some(*d);
            }
    }
    lines.iter().flat_map(|l| find_dates(l)).map(|(_, d)| d).max()
}

pub fn parse_text(text: &str) -> Parsed {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let all = normalize(text);
    let mut p = Parsed { format: "PDF".into(), institution: guess_institution(&all), ..Default::default() };
    let doc_date = document_date(&lines);

    for (i, line) in lines.iter().enumerate() {
        let n = normalize(line);
        let Some(kind) = classify(&n) else { continue };
        // Le montant est parfois sur la ligne suivante.
        let mut amounts = find_amounts(line);
        let mut evidence = (*line).to_owned();
        if amounts.is_empty()
            && let Some(next) = lines.get(i + 1) {
                amounts = find_amounts(next);
                evidence = format!("{line} {next}");
            }
        let Some(&(_, last)) = amounts.last() else { continue };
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
            Kind::Invested => p.invested.push(StatedInvested { date, cents: value, evidence }),
            Kind::Opening | Kind::Closing | Kind::Value => {
                let kind = if matches!(kind, Kind::Opening) { BalanceKind::Opening } else { BalanceKind::Closing };
                let dup = p.balances.iter().any(|b| b.date == date && b.value_cents == value && b.kind == kind);
                if !dup {
                    p.balances.push(StatedBalance { date, value_cents: value, kind, evidence, date_guessed: guessed });
                }
            }
        }
    }
    if p.balances.is_empty() && p.invested.is_empty() {
        p.notes.push("Aucun solde ni valeur reconnus dans ce PDF.".into());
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
