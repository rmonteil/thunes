//! Fichiers OFX / QFX (proposés par BoursoBank et La Banque Postale).
//! Format SGML (OFX 1.x, balises souvent non fermées) ou XML (OFX 2.x).

use super::text::{normalize, parse_amount, parse_date};
use super::{BalanceKind, Parsed, ParsedOp, StatedBalance, guess_institution};
use crate::error::{Error, Result};

/// Valeur de la première balise `<tag>` du bloc : le texte jusqu'au prochain `<`.
fn tag<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = block.find(&open)? + open.len();
    let rest = &block[start..];
    let end = rest.find('<').unwrap_or(rest.len());
    let v = rest[..end].trim();
    (!v.is_empty()).then_some(v)
}

/// Blocs `<name>…` (fermés ou non : on s'arrête à la balise ouvrante suivante).
fn blocks<'a>(content: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut rest = content;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        let end = [
            after.find(&close),
            after.find(&open),
            after.find("</BANKTRANLIST>"),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(after.len());
        out.push(&after[..end]);
        rest = &after[end..];
    }
    out
}

pub fn parse(content: &str) -> Result<Parsed> {
    // Les balises OFX sont insensibles à la casse dans la pratique : on uniformise.
    let upper_tags = uppercase_tags(content);
    let c = upper_tags.as_str();
    if !c.contains("<OFX>") {
        return Err(Error::Invalid(
            "fichier OFX invalide : balise <OFX> absente".into(),
        ));
    }
    let mut p = Parsed {
        format: "OFX".into(),
        ..Default::default()
    };
    p.institution = tag(c, "ORG")
        .and_then(|o| guess_institution(&normalize(o)))
        .or_else(|| guess_institution(&normalize(c)));
    p.account_hint = tag(c, "ACCTID").map(str::to_owned);

    let mut skipped = 0;
    for b in blocks(c, "STMTTRN") {
        let date = tag(b, "DTPOSTED").and_then(parse_date);
        let amount = tag(b, "TRNAMT").and_then(parse_amount);
        let (Some(date), Some(amount)) = (date, amount) else {
            skipped += 1;
            continue;
        };
        let label = [tag(b, "NAME"), tag(b, "MEMO")]
            .into_iter()
            .flatten()
            .map(decode_entities)
            .collect::<Vec<_>>()
            .join(" · ");
        p.operations.push(ParsedOp {
            date,
            label,
            amount_cents: amount,
        });
    }
    if skipped > 0 {
        p.notes.push(format!(
            "{skipped} opération(s) ignorée(s) : date ou montant illisible."
        ));
    }
    if let Some(bal) = blocks(c, "LEDGERBAL").first() {
        let value = tag(bal, "BALAMT").and_then(parse_amount);
        let date = tag(bal, "DTASOF").and_then(parse_date);
        if let (Some(value), Some(date)) = (value, date) {
            p.balances.push(StatedBalance {
                date,
                value_cents: value,
                kind: BalanceKind::Closing,
                evidence: format!(
                    "LEDGERBAL {} au {}",
                    tag(bal, "BALAMT").unwrap_or(""),
                    date.format("%d/%m/%Y")
                ),
                date_guessed: false,
            });
        }
    }
    Ok(p)
}

fn uppercase_tags(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut in_tag = false;
    for ch in content.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ => {}
        }
        out.push(if in_tag { ch.to_ascii_uppercase() } else { ch });
    }
    out
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgml_ofx() {
        let ofx = "OFXHEADER:100\nDATA:OFXSGML\n\n<OFX><SIGNONMSGSRSV1><SONRS><FI><ORG>BoursoBank</FI></SONRS></SIGNONMSGSRSV1>\n\
            <BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKACCTFROM><BANKID>40618<ACCTID>00040123456</BANKACCTFROM>\n\
            <BANKTRANLIST><DTSTART>20261101<DTEND>20261130\n\
            <STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261105<TRNAMT>-12.30<FITID>1<NAME>CB BOULANGERIE &amp; CO</STMTTRN>\n\
            <stmttrn><trntype>CREDIT<dtposted>20261110120000<trnamt>100.00<fitid>2<name>VIR<memo>Remboursement\n\
            </BANKTRANLIST><LEDGERBAL><BALAMT>1087.70<DTASOF>20261130</LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";
        let p = parse(ofx).unwrap();
        assert_eq!(p.institution.as_deref(), Some("BoursoBank"));
        assert_eq!(p.account_hint.as_deref(), Some("00040123456"));
        assert_eq!(p.operations.len(), 2);
        assert_eq!(p.operations[0].label, "CB BOULANGERIE & CO");
        assert_eq!(p.operations[1].amount_cents, 10000);
        assert_eq!(p.operations[1].label, "VIR · Remboursement");
        assert_eq!(p.balances[0].value_cents, 108770);
    }
}
