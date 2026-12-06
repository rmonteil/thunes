//! Fichiers CSV : exports BoursoBank et La Banque Postale, et tout CSV dont
//! on reconnaît les colonnes (date, libellé, montant ou débit/crédit, solde).

use std::collections::BTreeMap;

use chrono::NaiveDate;

use super::text::{normalize, parse_amount, parse_date};
use super::{BalanceKind, Parsed, ParsedOp, StatedBalance, StatedInvested, guess_institution};
use crate::error::{Error, Result};
use crate::model::Cents;

#[derive(Default, Debug)]
struct Columns {
    date: Option<usize>,
    /// Date de valeur, quand une autre colonne donne la date d'opération.
    value_date: Option<usize>,
    label: Vec<usize>,
    amount: Option<usize>,
    debit: Option<usize>,
    credit: Option<usize>,
    balance: Option<usize>,
    /// La colonne de valeur s'appelle « solde » ou « balance » : c'est un
    /// solde courant (relevé de compte), pas une valorisation de placement.
    balance_is_running: bool,
    invested: Option<usize>,
    account_num: Option<usize>,
    account_label: Option<usize>,
}

fn detect_columns(header: &[String]) -> Columns {
    let mut c = Columns::default();
    // « Valeur » quand une colonne « Solde » existe aussi : c'est le montant.
    let mut value_col: Option<usize> = None;
    // Colonnes « Solde » : l'export BoursoBank en français en a deux, la
    // première est le montant de l'opération, la seconde le solde après.
    let mut soldes: Vec<usize> = Vec::new();
    for (i, raw) in header.iter().enumerate() {
        let h = normalize(raw).replace([' ', '\'', '.', '(', ')'], "");
        let is = |keys: &[&str]| keys.iter().any(|k| h.contains(k));
        if h.is_empty() {
            continue;
        }
        if h.starts_with("date") || h == "jour" {
            // date d'opération de préférence à la date de valeur
            let value_date = h.contains("val") && !h.contains("valor");
            if value_date {
                c.value_date = c.value_date.or(Some(i));
            }
            match c.date {
                None => c.date = Some(i),
                Some(_) if !value_date && h.contains("op") => c.date = Some(i),
                _ => {}
            }
        } else if is(&[
            "accountnum",
            "numerocompte",
            "numerodecompte",
            "numcompte",
            "n°compte",
            "n°decompte",
            "iban",
        ]) {
            c.account_num = Some(i);
        } else if is(&[
            "accountlabel",
            "intitulecompte",
            "intituleducompte",
            "nomcompte",
            "nomducompte",
            "libellecompte",
            "libelleducompte",
        ]) {
            c.account_label = Some(i);
        } else if is(&["franc"]) {
            // ancienne colonne « Montant(FRANCS) » de La Banque Postale : vide ou en double
        } else if is(&["solde", "balance"]) {
            soldes.push(i);
            if !c.balance_is_running {
                c.balance = Some(i);
                c.balance_is_running = true;
            }
        } else if is(&["verse", "versement", "investi", "invested"]) {
            c.invested = Some(i);
        } else if is(&["debit"]) && is(&["credit"]) {
            // « Débit/Crédit » : une seule colonne de montants signés
            c.amount = c.amount.or(Some(i));
        } else if is(&["debit"]) {
            c.debit = c.debit.or(Some(i));
        } else if is(&["credit"]) {
            c.credit = c.credit.or(Some(i));
        } else if is(&["montant", "amount", "somme"])
            || ["value", "eur", "euros", "mouvement", "mouvements"].contains(&h.as_str())
        {
            c.amount = c.amount.or(Some(i));
        } else if is(&["valorisation", "valeur", "encours"]) {
            value_col = value_col.or(Some(i));
        } else if is(&[
            "libelle",
            "label",
            "description",
            "intitule",
            "nature",
            "detail",
            "memo",
            "commentaire",
            "comment",
        ]) {
            // libellé principal d'abord ; les commentaires complètent
            c.label.push(i);
        }
    }
    if c.value_date == c.date {
        c.value_date = None;
    }
    if soldes.len() >= 2 && c.amount.is_none() && c.debit.is_none() && c.credit.is_none() {
        c.amount = Some(soldes[0]);
        c.balance = soldes.last().copied();
    }
    if let Some(v) = value_col {
        if c.balance.is_none() {
            c.balance = Some(v);
        } else if c.amount.is_none() && c.debit.is_none() && c.credit.is_none() {
            c.amount = Some(v);
        }
    }
    c
}

fn looks_like_header(row: &[String]) -> bool {
    let c = detect_columns(row);
    c.date.is_some()
        && (c.amount.is_some() || c.debit.is_some() || c.credit.is_some() || c.balance.is_some())
}

fn detect_delimiter(content: &str) -> u8 {
    let lines: Vec<&str> = content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(40)
        .collect();
    let mut best = (b';', 0usize);
    for d in *b";\t,|" {
        // nombre de lignes qui ont au moins 2 séparateurs
        let score = lines
            .iter()
            .filter(|l| l.bytes().filter(|&b| b == d).count() >= 2)
            .count();
        if score > best.1 {
            best = (d, score);
        }
    }
    best.0
}

/// Lit un CSV d'un seul compte. Un export qui en mélange plusieurs
/// (BoursoBank « tous mes comptes ») : le compte qui a le plus d'opérations,
/// les autres sont signalés ; l'import en masse les propose tous.
pub fn parse(content: &str) -> Result<Parsed> {
    let mut all = parse_all(content)?;
    let n = all.len();
    let best = (0..n)
        .max_by_key(|&i| (all[i].operations.len(), std::cmp::Reverse(i)))
        .unwrap_or(0);
    let mut p = all.swap_remove(best);
    if n > 1 {
        p.notes.push(format!(
            "Ce fichier contient {n} comptes : seul celui-ci est repris ici. L'import en masse les propose tous."
        ));
    }
    Ok(p)
}

/// Lit un CSV : une lecture par compte présent dans le fichier (colonne
/// « numéro de compte » avec plusieurs valeurs), sinon une seule.
pub fn parse_all(content: &str) -> Result<Vec<Parsed>> {
    let delimiter = detect_delimiter(content);
    let rows: Vec<Vec<String>> = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(content.as_bytes())
        .records()
        .filter_map(|r| r.ok())
        .map(|r| r.iter().map(|s| s.trim().to_owned()).collect())
        .collect();

    let header_at = rows
        .iter()
        .take(40)
        .position(|r| looks_like_header(r))
        .ok_or_else(|| Error::Invalid("CSV : impossible de trouver la ligne d'en-tête (colonnes date et montant ou solde)".into()))?;
    let header = &rows[header_at];
    let cols = detect_columns(header);
    let normalized_all = normalize(content.get(..content.len().min(4000)).unwrap_or(content));
    let data: Vec<&Vec<String>> = rows[header_at + 1..].iter().collect();
    // Plusieurs comptes dans le même fichier : chacun est lu à part, sinon
    // leurs opérations et leurs soldes se mélangeraient.
    let mut groups: Vec<(String, Vec<&Vec<String>>)> = Vec::new();
    if let Some(i) = cols.account_num {
        for row in &data {
            let key = row.get(i).map(|v| v.trim().to_owned()).unwrap_or_default();
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, g)) => g.push(row),
                None => groups.push((key, vec![row])),
            }
        }
        // lignes sans numéro (vides, totaux…) : rattachées au premier compte
        if groups.len() > 1
            && let Some(pos) = groups.iter().position(|(k, _)| k.is_empty())
        {
            let (_, orphans) = groups.remove(pos);
            groups[0].1.extend(orphans);
        }
    }
    if groups.len() <= 1 {
        return Ok(vec![parse_section(
            header,
            &cols,
            &rows[..header_at],
            &data,
            &normalized_all,
        )]);
    }
    Ok(groups
        .into_iter()
        .map(|(_, g)| parse_section(header, &cols, &rows[..header_at], &g, &normalized_all))
        .filter(|p| !(p.operations.is_empty() && p.balances.is_empty() && p.invested.is_empty()))
        .collect())
}

/// Lecture des lignes d'un compte.
fn parse_section(
    header: &[String],
    cols: &Columns,
    preamble: &[Vec<String>],
    data: &[&Vec<String>],
    normalized_all: &str,
) -> Parsed {
    let mut p = Parsed {
        format: "CSV".into(),
        ..Default::default()
    };
    let header_norm: Vec<String> = header.iter().map(|h| normalize(h)).collect();
    if header_norm
        .iter()
        .any(|h| h == "accountbalance" || h == "dateop" || h == "categorie parente")
    {
        p.format = "CSV BoursoBank".into();
        p.institution = Some("BoursoBank".into());
    } else if normalized_all.contains("compte tenu en") || normalized_all.contains("banque postale")
    {
        p.format = "CSV La Banque Postale".into();
        p.institution = Some("La Banque Postale".into());
    } else {
        p.institution = guess_institution(normalized_all);
    }

    // ---- préambule (La Banque Postale) : « Numéro Compte ; 0123… », « Solde (EUROS) ; 1 234,56 », « Date ; … »
    let mut preamble_balance = None;
    let mut preamble_date = None;
    for row in preamble {
        let Some(key) = row.first().map(|k| normalize(k)) else {
            continue;
        };
        let value = row
            .iter()
            .skip(1)
            .find(|v| !v.is_empty())
            .cloned()
            .unwrap_or_default();
        if key.contains("solde") && !key.contains("franc") {
            preamble_balance = parse_amount(&value).map(|c| (c, row.join(" ; ")));
            if let Some(d) = row.iter().find_map(|v| parse_date(v)) {
                preamble_date = Some(d);
            }
        } else if (key.contains("compte") && (key.contains("numero") || key.contains("n°")))
            || (key.starts_with("type") && p.account_hint.is_none())
        {
            p.account_hint = Some(value.clone());
        } else if key.starts_with("date") {
            preamble_date = preamble_date.or_else(|| parse_date(&value));
        }
    }

    // ---- lignes
    let mut skipped = 0;
    let mut row_balances: Vec<(NaiveDate, i64, String)> = Vec::new();
    // (montant, solde après) de chaque ligne qui a les deux, dans l'ordre du fichier
    let mut chain_rows: Vec<(Cents, Cents)> = Vec::new();
    // (date de valeur, montant, solde) : BoursoBank donne le solde de fin de
    // journée en date de valeur, le même sur toutes les lignes de ce jour-là.
    let mut value_rows: Vec<(NaiveDate, Cents, Cents)> = Vec::new();
    let mut account_balance_col: BTreeMap<i64, usize> = BTreeMap::new();
    fn get(row: &[String], i: Option<usize>) -> &str {
        i.and_then(|i| row.get(i)).map(String::as_str).unwrap_or("")
    }
    let valuation_series = cols.amount.is_none() && cols.debit.is_none() && cols.credit.is_none();
    let mut series: Vec<SeriesRow> = Vec::new();

    for &row in data {
        if row.iter().all(|c| c.is_empty()) {
            continue;
        }
        let Some(date) = parse_date(get(row, cols.date)) else {
            skipped += 1;
            continue;
        };
        if p.account_hint.is_none() {
            let hint = [get(row, cols.account_label), get(row, cols.account_num)]
                .iter()
                .filter(|s| !s.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            if !hint.is_empty() {
                p.account_hint = Some(hint);
            }
        }
        let balance = parse_amount(get(row, cols.balance));
        let label = join_labels(cols.label.iter().map(|&i| get(row, Some(i))));
        if valuation_series {
            let Some(value) = balance else {
                skipped += 1;
                continue;
            };
            let invested = parse_amount(get(row, cols.invested));
            series.push(SeriesRow {
                date,
                value,
                label,
                invested,
                evidence: row.join(" ; "),
            });
            continue;
        }
        let amount = match (
            cols.amount,
            parse_amount(get(row, cols.debit)),
            parse_amount(get(row, cols.credit)),
        ) {
            (Some(_), _, _) => parse_amount(get(row, cols.amount)),
            (None, d, c) if d.is_some() || c.is_some() => {
                Some(c.unwrap_or(0).abs() - d.unwrap_or(0).abs())
            }
            _ => None,
        };
        let Some(amount) = amount else {
            skipped += 1;
            continue;
        };
        p.operations.push(ParsedOp {
            date,
            label,
            amount_cents: amount,
        });
        if let Some(b) = balance {
            *account_balance_col.entry(b).or_default() += 1;
            row_balances.push((date, b, row.join(" ; ")));
            chain_rows.push((amount, b));
            value_rows.push((
                parse_date(get(row, cols.value_date)).unwrap_or(date),
                amount,
                b,
            ));
        }
    }
    if skipped > 0 {
        p.notes.push(format!(
            "{skipped} ligne(s) ignorée(s) : date ou montant illisible."
        ));
    }
    if valuation_series {
        read_series(&mut p, series, cols);
    }

    // ---- soldes
    let last_op = p.operations.iter().map(|o| o.date).max();
    // Solde de fin de chaque journée, en supposant le fichier trié par date.
    let by_day: BTreeMap<NaiveDate, (i64, String)> = {
        let chronological = row_balances.first().map(|r| r.0) <= row_balances.last().map(|r| r.0);
        let iter: Box<dyn Iterator<Item = &(NaiveDate, i64, String)>> = if chronological {
            Box::new(row_balances.iter())
        } else {
            Box::new(row_balances.iter().rev())
        };
        iter.map(|(d, v, e)| (*d, (*v, e.clone()))).collect()
    };
    // Ces soldes de fin de journée se rejoignent-ils par les opérations ?
    let days_consistent =
        by_day
            .iter()
            .zip(by_day.iter().skip(1))
            .all(|((d1, (v1, _)), (d2, (v2, _)))| {
                let between: Cents = p
                    .operations
                    .iter()
                    .filter(|o| o.date > *d1 && o.date <= *d2)
                    .map(|o| o.amount_cents)
                    .sum();
                v1 + between == *v2
            });
    if account_balance_col.len() == 1 && row_balances.len() > 1 {
        // BoursoBank : la même valeur sur chaque ligne = solde du compte au moment de l'export.
        let (date, value, evidence) = row_balances[0].clone();
        let date = last_op.unwrap_or(date);
        p.balances.push(StatedBalance {
            date,
            value_cents: value,
            kind: BalanceKind::Closing,
            evidence,
            date_guessed: true,
        });
        p.notes.push(
            "Le solde de ce fichier est celui du jour de l'export. Il est rattaché à la dernière opération : \
             si ta période s'arrête avant aujourd'hui, corrige le solde de fin ci-dessous."
                .into(),
        );
    } else if !days_consistent
        && cols.value_date.is_some()
        && row_balances.len() == p.operations.len()
        && let Some((value, evidence)) = value_day_closing(&value_rows, &row_balances)
    {
        // Soldes de fin de journée en date de valeur, qui se rejoignent tous par
        // les opérations : le fichier est complet. Les opérations sont datées
        // du jour où elles ont été faites ; seul le dernier solde, qui suit
        // toutes les opérations, sert de point de départ.
        let date = last_op.expect("au moins une opération");
        p.balances.push(StatedBalance {
            date,
            value_cents: value,
            kind: BalanceKind::Closing,
            evidence,
            date_guessed: false,
        });
        p.notes.push(format!(
            "Les soldes du fichier sont ceux de fin de journée en date de valeur. Ils se rejoignent tous au centime par les \
             {} opérations : aucune ne manque. Le dernier sert de point de départ pour reconstituer l'historique.",
            value_rows.len()
        ));
    } else if !days_consistent
        && row_balances.len() == p.operations.len()
        && let Some(last) = chain_end(&chain_rows)
    {
        // Solde après chaque opération, qui s'enchaîne au centime d'une ligne à
        // l'autre : le fichier est complet. L'ordre de cet enchaînement n'est pas
        // forcément celui des dates d'opération (BoursoBank compte une carte à
        // sa date de passage en banque) : seul le dernier solde, qui suit toutes
        // les opérations, est rattaché à une date, celle de la dernière opération.
        let (_, value, evidence) = row_balances[last].clone();
        let date = last_op.unwrap_or(row_balances[last].0);
        p.balances.push(StatedBalance {
            date,
            value_cents: value,
            kind: BalanceKind::Closing,
            evidence,
            date_guessed: false,
        });
        p.notes.push(format!(
            "Les soldes du fichier s'enchaînent au centime d'une opération à l'autre ({} opérations) : aucune ne manque. \
             Le solde après la dernière opération sert de point de départ pour reconstituer l'historique.",
            chain_rows.len()
        ));
    } else if !row_balances.is_empty() {
        if days_consistent || cols.value_date.is_none() {
            // Solde courant ligne à ligne : on garde le solde de fin de chaque journée.
            for (date, (value, evidence)) in by_day {
                p.balances.push(StatedBalance {
                    date,
                    value_cents: value,
                    kind: BalanceKind::Closing,
                    evidence,
                    date_guessed: false,
                });
            }
        } else {
            // Soldes intermédiaires qu'on ne sait pas raccorder aux opérations
            // (date de valeur, ordre du fichier…) : seul le plus récent est repris.
            let (_, (value, evidence)) = by_day.into_iter().next_back().expect("au moins un solde");
            let date = last_op.expect("au moins une opération");
            p.balances.push(StatedBalance {
                date,
                value_cents: value,
                kind: BalanceKind::Closing,
                evidence,
                date_guessed: true,
            });
            p.notes.push(
                "Les soldes intermédiaires du fichier ne se raccordent pas aux dates des opérations : seul le plus récent \
                 est repris, rattaché à la dernière opération. Vérifie-le avec le solde affiché par ta banque."
                    .into(),
            );
        }
    } else if let Some((value, evidence)) = preamble_balance {
        let (date, guessed) = match preamble_date {
            Some(d) => (d, false),
            None => (
                last_op.unwrap_or_else(|| chrono::Local::now().date_naive()),
                true,
            ),
        };
        p.balances.push(StatedBalance {
            date,
            value_cents: value,
            kind: BalanceKind::Closing,
            evidence,
            date_guessed: guessed,
        });
        if guessed {
            p.notes.push("Le solde indiqué en tête de fichier n'a pas de date : il est rattaché à la dernière opération.".into());
        }
    }
    p
}

/// Soldes de fin de journée en date de valeur : s'ils se rejoignent tous
/// par les montants des opérations, le dernier (avec sa ligne) ; sinon rien.
fn value_day_closing(
    rows: &[(NaiveDate, Cents, Cents)],
    evidence: &[(NaiveDate, i64, String)],
) -> Option<(Cents, String)> {
    let mut by_day: BTreeMap<NaiveDate, (Cents, Cents, usize)> = BTreeMap::new(); // somme, solde, ligne
    for (i, &(d, amount, balance)) in rows.iter().enumerate() {
        let e = by_day.entry(d).or_insert((0, balance, i));
        if e.1 != balance {
            return None; // un seul solde par jour de valeur
        }
        e.0 += amount;
    }
    if by_day.len() < 2 {
        return None;
    }
    let days: Vec<_> = by_day.values().collect();
    if !days.windows(2).all(|w| w[0].1 + w[1].0 == w[1].1) {
        return None;
    }
    let last = days.last()?;
    Some((last.1, evidence.get(last.2)?.2.clone()))
}

/// Lignes (montant, solde après l'opération) : si les soldes s'enchaînent
/// tous (solde après = solde avant + montant), dans l'ordre du fichier, à
/// l'envers ou dans un autre ordre, rang de la ligne qui termine la chaîne.
fn chain_end(rows: &[(Cents, Cents)]) -> Option<usize> {
    let n = rows.len();
    if n < 2 {
        return None;
    }
    // du plus récent au plus ancien
    if (0..n - 1).all(|i| rows[i].1 - rows[i].0 == rows[i + 1].1) {
        return Some(0);
    }
    // du plus ancien au plus récent
    if (0..n - 1).all(|i| rows[i].1 + rows[i + 1].0 == rows[i + 1].1) {
        return Some(n - 1);
    }
    // autre ordre : on suit la chaîne d'un solde à l'autre
    let mut by_before: std::collections::HashMap<Cents, Vec<usize>> =
        std::collections::HashMap::new();
    let mut balances: std::collections::HashMap<Cents, usize> = std::collections::HashMap::new();
    for (i, &(amount, after)) in rows.iter().enumerate() {
        by_before.entry(after - amount).or_default().push(i);
        *balances.entry(after).or_default() += 1;
    }
    // début : une ligne dont le solde avant n'est le solde après d'aucune autre
    let start = (0..n).find(|&i| {
        let before = rows[i].1 - rows[i].0;
        balances.get(&before).copied().unwrap_or(0) == usize::from(rows[i].0 == 0)
    })?;
    let mut used = vec![false; n];
    let mut cur = start;
    used[cur] = true;
    for _ in 1..n {
        let next = by_before
            .get(&rows[cur].1)?
            .iter()
            .copied()
            .find(|&j| !used[j])?;
        used[next] = true;
        cur = next;
    }
    Some(cur)
}

/// Libellé d'une ligne à partir de ses colonnes de texte (libellé, libellé
/// suggéré par la banque, commentaire). Une colonne qui ne fait que répéter
/// une autre (« CHQ. N.123 » et « Chq. N.123 ») n'est pas reprise.
fn join_labels<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let key = |s: &str| {
        normalize(s)
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let mut kept: Vec<(&str, String)> = Vec::new();
    for part in parts.map(str::trim).filter(|s| !s.is_empty()) {
        let k = key(part);
        if kept.iter().any(|(_, prev)| prev.contains(&k)) {
            continue;
        }
        // plus complet qu'une colonne déjà prise : il la remplace, à sa place
        if let Some(slot) = kept.iter_mut().find(|(_, prev)| k.contains(prev.as_str())) {
            *slot = (part, k);
            continue;
        }
        kept.push((part, k));
    }
    kept.into_iter()
        .map(|(s, _)| s)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Ligne d'un fichier sans colonne de montant : une date et une valeur.
struct SeriesRow {
    date: NaiveDate,
    value: Cents,
    label: String,
    invested: Option<Cents>,
    evidence: String,
}

/// Fichier sans colonne de montant. Trois cas :
/// - une série de valeurs (historique d'un placement) : chaque ligne est une valeur ;
/// - un relevé qui ne donne que le solde après chaque opération (colonnes
///   date, libellé, solde) : on garde le solde de fin de journée et on
///   retrouve chaque opération par différence avec la ligne précédente ;
/// - un relevé dont la colonne de montants porte un nom inattendu
///   (« Valeur »…) : libellés et plusieurs lignes le même jour, ce sont des
///   opérations, pas des valeurs.
fn read_series(p: &mut Parsed, mut rows: Vec<SeriesRow>, cols: &Columns) {
    let has_labels = rows.iter().any(|r| !r.label.is_empty());
    let mut dates = std::collections::HashSet::new();
    let same_day = rows.iter().any(|r| !dates.insert(r.date));
    if has_labels && (cols.balance_is_running || same_day) {
        // ordre chronologique (les exports bancaires listent souvent du plus récent au plus ancien)
        if rows.first().map(|r| r.date) > rows.last().map(|r| r.date) {
            rows.reverse();
        }
        if cols.balance_is_running {
            p.format = format!("{} (soldes après chaque opération)", p.format);
            let first_day = rows[0].date;
            let mut first_day_ops = 0;
            for pair in rows.windows(2) {
                let (prev, cur) = (&pair[0], &pair[1]);
                if cur.date == first_day {
                    first_day_ops += 1;
                    continue;
                }
                p.operations.push(ParsedOp {
                    date: cur.date,
                    label: cur.label.clone(),
                    amount_cents: cur.value - prev.value,
                });
            }
            let mut by_day: BTreeMap<NaiveDate, &SeriesRow> = BTreeMap::new();
            for r in &rows {
                by_day.insert(r.date, r);
            }
            for (date, r) in by_day {
                p.balances.push(StatedBalance {
                    date,
                    value_cents: r.value,
                    kind: BalanceKind::Closing,
                    evidence: r.evidence.clone(),
                    date_guessed: false,
                });
            }
            p.notes.push(format!(
                "Le fichier ne donne que le solde après chaque opération : les montants sont retrouvés par différence \
                 d'une ligne à l'autre, et le solde de fin de chaque journée est repris. Les {} opération(s) du {} \
                 servent de point de départ et ne sont pas reprises dans l'historique.",
                first_day_ops + 1,
                first_day.format("%d/%m/%Y"),
            ));
        } else {
            p.format = format!("{} (relevé d'opérations)", p.format);
            for r in rows {
                p.operations.push(ParsedOp {
                    date: r.date,
                    label: r.label,
                    amount_cents: r.value,
                });
            }
            p.notes.push(
                "Plusieurs lignes le même jour avec un libellé : la colonne de valeurs est lue comme le montant de chaque \
                 opération. Indique le solde du compte pour reconstituer l'historique."
                    .into(),
            );
        }
        return;
    }
    for r in rows {
        if let Some(inv) = r.invested {
            p.invested.push(StatedInvested {
                date: r.date,
                cents: inv,
                evidence: r.evidence.clone(),
            });
        }
        p.balances.push(StatedBalance {
            date: r.date,
            value_cents: r.value,
            kind: BalanceKind::Closing,
            evidence: r.evidence,
            date_guessed: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn boursobank() {
        let csv = "dateOp;dateVal;label;category;categoryParent;supplierFound;amount;comment;accountNum;accountLabel;accountbalance\n\
            2026-11-28;2026-11-28;\"CARTE 27/11/26 MONOP\";\"Alimentation\";\"Vie quotidienne\";\"monoprix\";-23,40;;00040123456;BoursoBank;1 520,10\n\
            2026-11-25;2026-11-25;\"VIR SALAIRE\";\"Salaires\";\"Revenus\";\"\";2 500,00;;00040123456;BoursoBank;1 520,10\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.format, "CSV BoursoBank");
        assert_eq!(p.operations.len(), 2);
        assert_eq!(p.operations[0].amount_cents, -2340);
        assert_eq!(p.operations[0].label, "CARTE 27/11/26 MONOP");
        assert_eq!(p.account_hint.as_deref(), Some("BoursoBank 00040123456"));
        assert_eq!(p.balances.len(), 1);
        assert_eq!(p.balances[0].value_cents, 152010);
        assert_eq!(p.balances[0].date, d("2026-11-28"));
        assert!(p.balances[0].date_guessed);
    }

    #[test]
    fn banque_postale_latin1_preamble() {
        let raw = b"Num\xe9ro Compte   ;0123456X020\r\nType   ;CCP\r\nCompte tenu en   ;euros\r\nDate   ;03/12/2026\r\nSolde (EUROS)   ;1 234,56\r\n\r\nDate;Libell\xe9;Montant(EUROS)\r\n02/12/2026;\"PRLV SEPA EDF\";-45,00\r\n01/12/2026;\"VIREMENT DE M. X\";100,00\r\n";
        let p = parse(&super::super::text::decode(raw)).unwrap();
        assert_eq!(p.format, "CSV La Banque Postale");
        assert_eq!(p.account_hint.as_deref(), Some("0123456X020"));
        assert_eq!(p.operations.len(), 2);
        assert_eq!(p.operations[1].amount_cents, 10000);
        assert_eq!(p.balances[0].value_cents, 123456);
        assert_eq!(p.balances[0].date, d("2026-12-03"));
        assert!(!p.balances[0].date_guessed);
    }

    #[test]
    fn debit_credit_and_running_balance() {
        let csv = "Date,Libellé,Débit,Crédit,Solde\n01/10/2026,A,10.00,,990.00\n02/10/2026,B,,20.00,1010.00\n02/10/2026,C,5.00,,1005.00\n";
        let p = parse(csv).unwrap();
        assert_eq!(
            p.operations
                .iter()
                .map(|o| o.amount_cents)
                .collect::<Vec<_>>(),
            vec![-1000, 2000, -500]
        );
        assert_eq!(p.balances.len(), 2);
        assert_eq!(p.balances[1].value_cents, 100500);
    }

    #[test]
    fn valuation_series() {
        let csv = "date;valeur;versements\n31/10/2026;10 500,00;10 000,00\n30/11/2026;10 700,00;10 200,00\n";
        let p = parse(csv).unwrap();
        assert!(p.operations.is_empty());
        assert_eq!(p.balances.len(), 2);
        assert_eq!(p.invested[1].cents, 1020000);
    }

    fn no_same_day_warning(p: &Parsed) {
        let a = super::super::analyze(p, &[], &[], None, None, d("2026-12-04"));
        assert!(
            !a.checks.iter().any(|c| c.title.contains("même date")),
            "{:?}",
            a.checks
        );
    }

    #[test]
    fn boursobank_livret_a_several_ops_same_day() {
        let csv = "dateOp;dateVal;label;category;categoryParent;supplierFound;amount;comment;accountNum;accountLabel;accountbalance\n\
            2026-12-01;2026-12-01;\"VIR INTERNE DEPUIS COMPTE\";\"Virements\";\"Mouvements internes\";\"\";200,00;;00040999999;Livret A;12 350,00\n\
            2026-12-01;2026-12-01;\"VIR INTERNE VERS COMPTE\";\"Virements\";\"Mouvements internes\";\"\";-50,00;;00040999999;Livret A;12 350,00\n\
            2025-12-31;2025-12-31;\"INTERETS 2025\";\"Intérêts\";\"Revenus\";\"\";180,00;;00040999999;Livret A;12 350,00\n";
        let p = super::super::parse("export-operations-04-12-2026.csv", csv.as_bytes()).unwrap();
        assert_eq!(p.account_kind, None);
        assert_eq!(p.operations.len(), 3);
        assert_eq!(p.balances.len(), 1);
        no_same_day_warning(&p);
    }

    #[test]
    fn banque_postale_livret_a_with_francs_column() {
        let raw = b"Num\xe9ro Compte   ;1234567A020\r\nType   ;Livret A\r\nCompte tenu en   ;euros\r\nDate   ;04/12/2026\r\nSolde (EUROS)   ;5 432,10\r\nSolde (FRANCS)   ;35 631,58\r\n\r\nDate;Libell\xe9;Montant(EUROS);Montant(FRANCS)\r\n02/12/2026;\"VIREMENT DE M. X\";100,00;\r\n02/12/2026;\"VIREMENT POUR M. X\";-40,00;\r\n01/12/2026;\"VIREMENT DE M. X\";20,00;\r\n";
        let p = super::super::parse("releve-livret-a.csv", raw).unwrap();
        assert_eq!(p.format, "CSV La Banque Postale");
        assert_eq!(
            p.operations
                .iter()
                .map(|o| o.amount_cents)
                .collect::<Vec<_>>(),
            vec![10000, -4000, 2000]
        );
        assert_eq!(p.balances.len(), 1);
        assert_eq!(p.balances[0].value_cents, 543210);
        no_same_day_warning(&p);
    }

    #[test]
    fn running_balance_only() {
        // du plus récent au plus ancien, deux opérations le 02/12
        let csv = "Date;Libellé;Solde\n02/12/2026;RETRAIT;1 050,00\n02/12/2026;VERSEMENT;1 100,00\n01/12/2026;VERSEMENT;1 000,00\n30/11/2026;OUVERTURE;900,00\n";
        let p = parse(csv).unwrap();
        assert_eq!(
            p.operations
                .iter()
                .map(|o| (o.date, o.amount_cents))
                .collect::<Vec<_>>(),
            vec![
                (d("2026-12-01"), 10000),
                (d("2026-12-02"), 10000),
                (d("2026-12-02"), -5000),
            ]
        );
        assert_eq!(p.operations[2].label, "RETRAIT");
        assert_eq!(
            p.balances.iter().map(|b| b.value_cents).collect::<Vec<_>>(),
            vec![90000, 100000, 105000]
        );
        let a = super::super::analyze(&p, &[], &[], None, None, d("2026-12-04"));
        assert!(
            !a.checks
                .iter()
                .any(|c| c.title.contains("même date") || c.title.contains("incohérent")),
            "{:?}",
            a.checks
        );
        assert_eq!(a.valuations.last().unwrap().value_cents, 105000);
        assert_eq!(a.valuations.first().unwrap().value_cents, 90000);
    }

    #[test]
    fn amounts_in_a_value_column() {
        let csv = "Date;Libellé;Valeur\n02/12/2026;VERSEMENT;100,00\n02/12/2026;RETRAIT;-30,00\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.operations.len(), 2);
        assert!(p.balances.is_empty());
        let csv = "Date;Libellé;Valeur;Solde\n02/12/2026;VERSEMENT;100,00;1 100,00\n02/12/2026;RETRAIT;-30,00;1 070,00\n";
        let p = parse(csv).unwrap();
        assert_eq!(
            p.operations
                .iter()
                .map(|o| o.amount_cents)
                .collect::<Vec<_>>(),
            vec![10000, -3000]
        );
        assert_eq!(p.balances.len(), 1);
        assert_eq!(p.balances[0].value_cents, 107000);
    }

    #[test]
    fn signed_debit_credit_column() {
        let csv = "Date;Libellé;Débit/Crédit\n02/12/2026;A;-10,00\n03/12/2026;B;25,00\n";
        let p = parse(csv).unwrap();
        assert_eq!(
            p.operations
                .iter()
                .map(|o| o.amount_cents)
                .collect::<Vec<_>>(),
            vec![-1000, 2500]
        );
    }

    /// Export BoursoBank en français : deux colonnes « Solde » (montant, puis
    /// solde après l'opération), libellé suggéré, libellé du compte, et
    /// plusieurs comptes dans le même fichier. Lu autrefois comme un relevé
    /// « soldes seulement » : montants inventés par différence (chèque fantôme).
    const BOURSO_FR: &str = "\u{feff}\"Date Opération\";\"Date Valeur\";Libellé;\"Libellé Suggéré\";Catégorie;\"Catégorie Parente\";Solde;Commentaire;\"Numéro Compte\";\"Libellé Compte\";Solde;Pointage\n\
        2026-11-30;2026-11-30;\"CHQ. N.1000001\";\"Chq. N.1000001\";\"Chèques\";\"Divers\";\"-120,00\";;00040111111;\"CPT COURANT CAMILLE\";2290.00;Non\n\
        2026-11-30;2026-11-30;\"CARTE 28/11/26 G20 CB*1234\";\"Supermarchés G20\";Alimentation;\"Vie quotidienne\";-8,94;;00040111111;\"CPT COURANT CAMILLE\";2410.00;Oui\n\
        2026-11-28;2026-11-28;\"VIR SEPA ACME\";\"Acme\";Salaires;Revenus;\"3 210,00\";\"novembre\";00040111111;\"CPT COURANT CAMILLE\";2418.94;Oui\n\
        2026-11-29;2026-11-29;\"VIR INTERNE\";\"\";Virements;\"Mouvements internes\";\"-1 000,00\";;00040222222;\"LIVRET A\";992.14;Non\n\
        2026-11-02;2026-11-02;\"INTERETS\";\"\";Intérêts;Revenus;12,00;;00040222222;\"LIVRET A\";1992.14;Non\n";

    #[test]
    fn boursobank_french_export_two_solde_columns() {
        let all = parse_all(&super::super::text::decode(BOURSO_FR.as_bytes())).unwrap();
        assert_eq!(all.len(), 2, "un compte par numéro");
        let p = &all[0];
        assert_eq!(p.format, "CSV BoursoBank");
        assert_eq!(
            p.account_hint.as_deref(),
            Some("CPT COURANT CAMILLE 00040111111")
        );
        assert_eq!(
            p.operations
                .iter()
                .map(|o| (o.label.as_str(), o.amount_cents))
                .collect::<Vec<_>>(),
            vec![
                ("CHQ. N.1000001", -12000),
                ("CARTE 28/11/26 G20 CB*1234 · Supermarchés G20", -894),
                ("VIR SEPA ACME · novembre", 321000),
            ]
        );
        assert!(
            !p.operations.iter().any(|o| o.label.contains("CPT COURANT")),
            "le nom du compte n'est pas un libellé"
        );
        // soldes de fin de journée : la ligne la plus récente du jour
        assert_eq!(
            p.balances
                .iter()
                .map(|b| (b.date, b.value_cents))
                .collect::<Vec<_>>(),
            vec![(d("2026-11-28"), 241894), (d("2026-11-30"), 229000),]
        );
        let a = super::super::analyze(p, &[], &[], None, None, d("2026-12-04"));
        assert!(
            !a.checks.iter().any(|c| c.title.contains("incohérent")),
            "{:?}",
            a.checks
        );

        let livret = &all[1];
        assert_eq!(livret.account_hint.as_deref(), Some("LIVRET A 00040222222"));
        assert_eq!(
            livret
                .operations
                .iter()
                .map(|o| o.amount_cents)
                .collect::<Vec<_>>(),
            vec![-100000, 1200]
        );

        // lecture simple : le compte qui a le plus d'opérations, l'autre signalé
        let one = parse(BOURSO_FR).unwrap();
        assert_eq!(one.operations.len(), 3);
        assert!(one.notes.iter().any(|n| n.contains("2 comptes")));

        // import en masse : les deux comptes, chacun avec son type
        let many = super::super::parse_many("export-operations.csv", BOURSO_FR.as_bytes()).unwrap();
        assert_eq!(many.len(), 2);
        assert_eq!(many[0].account_kind, None);
        assert_eq!(
            many[1].account_kind,
            Some(crate::model::AccountKind::LivretA)
        );
        assert_eq!(many[1].institution.as_deref(), Some("BoursoBank"));
    }

    /// Soldes enchaînés dans l'ordre de passage en banque, pas dans celui des
    /// dates d'opération (paiement par carte du 25 passé le 29) : lus par jour,
    /// ils semblaient incohérents (réimport de Robin, 4 relevés en erreur).
    #[test]
    fn boursobank_running_balance_in_booking_order() {
        let csv = "\"Date Opération\";\"Date Valeur\";Libellé;\"Libellé Suggéré\";Catégorie;\"Catégorie Parente\";Solde;Commentaire;\"Numéro Compte\";\"Libellé Compte\";Solde;Pointage\n\
            2026-11-30;2026-11-30;\"VIR A\";;;;\"-100,00\";;00040111111;CPT;1000.00;Non\n\
            2026-11-25;2026-11-29;\"CARTE 25/11 B\";;;;\"-50,00\";;00040111111;CPT;1100.00;Non\n\
            2026-11-28;2026-11-28;\"PRLV C\";;;;\"-20,00\";;00040111111;CPT;1150.00;Non\n\
            2026-11-27;2026-11-27;\"VIR SALAIRE\";;;;\"1 000,00\";;00040111111;CPT;1170.00;Non\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.balances.len(), 1);
        assert_eq!(
            (p.balances[0].date, p.balances[0].value_cents),
            (d("2026-11-30"), 100000)
        );
        let a = super::super::analyze(&p, &[], &[], None, None, d("2026-12-04"));
        assert!(
            !a.checks
                .iter()
                .any(|c| matches!(c.level, super::super::analyze::Level::Error)),
            "{:?}",
            a.checks
        );
        // avant le salaire : 170 €
        assert_eq!(a.valuations.first().map(|v| v.value_cents), Some(17000));
    }

    /// Export réel (forme) : le 2e « Solde » est le solde de fin de journée en
    /// date de valeur, le même sur toutes les lignes du jour ; fichier trié par
    /// date d'opération. Une carte du 26 passée le 29 faisait croire à des
    /// soldes incohérents.
    #[test]
    fn boursobank_balance_by_value_date() {
        let h = "Date Opération\tDate Valeur\tLibellé\tLibellé Suggéré\tCatégorie\tCatégorie Parente\tSolde\tCommentaire\tNuméro Compte\tLibellé Compte\tSolde\tPointage\n";
        let csv = format!(
            "{h}2020-09-28\t2020-09-28\tPRLV LOYER\tLoyer\tLogement\tLogement\t-400\t\t98765432\tCPT COURANT CAMILLE\t600\tNon\n\
             2020-09-28\t2020-09-28\tCARTE 27/09 X\tX\tA\tB\t-0,5\t\t98765432\tCPT COURANT CAMILLE\t600\tNon\n\
             2020-09-27\t2020-09-27\tVIR SALAIRE\tAcme\tSalaires\tRevenus\t1000,5\t\t98765432\tCPT COURANT CAMILLE\t1000.5\tNon\n\
             2020-09-26\t2020-09-29\tCARTE 26/09 Y\tY\tA\tB\t-50\t\t98765432\tCPT COURANT CAMILLE\t550\tNon\n"
        );
        let p = parse(&csv).unwrap();
        assert_eq!(
            p.account_hint.as_deref(),
            Some("CPT COURANT CAMILLE 98765432")
        );
        assert_eq!(
            p.operations
                .iter()
                .map(|o| o.amount_cents)
                .collect::<Vec<_>>(),
            vec![-40000, -50, 100050, -5000]
        );
        assert_eq!(
            p.balances
                .iter()
                .map(|b| (b.date, b.value_cents))
                .collect::<Vec<_>>(),
            vec![(d("2020-09-28"), 55000)]
        );
        let a = super::super::analyze(&p, &[], &[], None, None, d("2026-12-04"));
        assert!(
            !a.checks
                .iter()
                .any(|c| matches!(c.level, super::super::analyze::Level::Error)),
            "{:?}",
            a.checks
        );
        assert_eq!(
            a.valuations.first().map(|v| (v.date, v.value_cents)),
            Some((d("2020-09-25"), 0))
        );
    }

    /// Soldes qu'on ne sait raccorder ni par jour d'opération, ni par date de
    /// valeur, ni ligne à ligne : pas d'erreur bloquante, le plus récent sert
    /// de point de départ (à vérifier).
    #[test]
    fn unexplained_balances_are_not_blocking() {
        let csv = "Date Opération;Date Valeur;Libellé;Solde;Numéro Compte;Solde\n\
            2026-11-30;2026-11-30;A;-10;1;500\n\
            2026-11-20;2026-11-20;B;-10;1;900\n\
            2026-11-10;2026-11-10;C;-10;1;100\n";
        let p = parse(csv).unwrap();
        assert_eq!(p.balances.len(), 1);
        assert_eq!(p.balances[0].value_cents, 50000);
        assert!(p.balances[0].date_guessed);
        let a = super::super::analyze(&p, &[], &[], None, None, d("2026-12-04"));
        assert!(
            !a.checks
                .iter()
                .any(|c| matches!(c.level, super::super::analyze::Level::Error)),
            "{:?}",
            a.checks
        );
    }

    #[test]
    fn chain_in_any_order() {
        // ordre mélangé : 0 → +10 → 10, −3 → 7, +5 → 12
        assert_eq!(
            chain_end(&[(-300, 700), (1200 - 700, 1200), (1000, 1000)]),
            Some(1)
        );
        assert_eq!(
            chain_end(&[(-300, 700), (500, 1300)]),
            None,
            "trou : 700 + 500 ≠ 1300"
        );
    }

    #[test]
    fn labels_repeated_in_another_column_are_dropped() {
        assert_eq!(
            join_labels(["CHQ. N.1000001", "Chq. N.1000001", ""].into_iter()),
            "CHQ. N.1000001"
        );
        assert_eq!(
            join_labels(["PRLV EDF", "PRLV EDF ECH 03/11"].into_iter()),
            "PRLV EDF ECH 03/11"
        );
        assert_eq!(
            join_labels(["CARTE G20", "Supermarchés G20"].into_iter()),
            "CARTE G20 · Supermarchés G20"
        );
    }

    #[test]
    fn no_header() {
        assert!(parse("bonjour\nau revoir\n").is_err());
    }
}
