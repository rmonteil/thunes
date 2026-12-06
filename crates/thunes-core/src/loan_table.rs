//! Lecture du tableau d'amortissement fourni par la banque (PDF, CSV ou texte).
//!
//! Les tableaux varient d'une banque à l'autre (ordre des colonnes, assurance
//! présente ou non, capital restant dû avant ou après l'échéance). On ne se fie
//! pas aux en-têtes seuls : on cherche la paire de colonnes qui vérifie
//! « restant dû précédent − capital remboursé = restant dû », puis la colonne
//! des intérêts (proportionnelle au restant dû) et celle de l'assurance.
//! Le résultat est toujours montré à l'utilisateur avant d'être enregistré.

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::import::text::{decode, find_amounts, find_dates, normalize, parse_amount, parse_date};
use crate::loan::{Deferral, Insurance, InsuranceBase, ScheduleRow};
use crate::model::Cents;

/// Tableau lu, avec ce qu'on en déduit sur le prêt.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedTable {
    pub rows: Vec<ScheduleRow>,
    /// Les lignes portaient leur date ; sinon elles sont datées à partir de
    /// la 1re échéance donnée.
    pub dates_found: bool,
    /// Colonnes reconnues, dans l'ordre du fichier (« capital », « intérêts »…).
    pub columns: Vec<String>,
    /// Lignes avec des montants mais non reprises (totaux, en-têtes, lignes coupées).
    pub skipped_lines: u32,
    /// Incohérences relevées : à vérifier avant d'accepter.
    pub anomalies: Vec<String>,
    pub amount_cents: Cents,
    pub months: u32,
    pub first_due: NaiveDate,
    pub last_due: NaiveDate,
    /// Taux nominal déduit des intérêts.
    pub rate_pct: Option<f64>,
    pub insurance: Option<Insurance>,
    pub deferral: Deferral,
    pub deferral_months: u32,
    pub total_interest_cents: Cents,
    pub total_insurance_cents: Cents,
}

/// Une ligne du fichier qui contient des montants.
struct RawLine {
    date: Option<NaiveDate>,
    /// Position horizontale (ou numéro de colonne) et montant.
    amounts: Vec<(f64, Cents)>,
    text: String,
}

/// En-tête : position et intitulé normalisé.
type Header = Vec<(f64, String)>;

fn pdf_lines(bytes: &[u8]) -> Result<(Vec<RawLine>, Header)> {
    let lines = crate::import::pdf_layout::extract(bytes).map_err(Error::Invalid)?;
    let mut out = vec![];
    let mut header: Header = vec![];
    for l in &lines {
        let mut date = None;
        let mut amounts = vec![];
        for c in &l.cells {
            let t = c.text.trim();
            if date.is_none()
                && let Some((_, d)) = find_dates(t).first()
            {
                date = Some(*d);
                if find_amounts(t).is_empty() {
                    continue;
                }
            }
            if t.contains([',', '.'])
                && let Some(a) = parse_amount(t)
            {
                amounts.push((c.center(), a));
                continue;
            }
            let found = find_amounts(t);
            let len = t.len().max(1) as f64;
            for (pos, a) in found {
                amounts.push((c.x0 + (c.x1 - c.x0) * (pos as f64 + 4.0) / len, a));
            }
        }
        let text = normalize(&l.text());
        if amounts.is_empty() {
            if is_header(&text) {
                header = l
                    .cells
                    .iter()
                    .map(|c| (c.center(), normalize(&c.text)))
                    .collect();
            }
            continue;
        }
        out.push(RawLine {
            date,
            amounts,
            text,
        });
    }
    Ok((out, header))
}

fn text_lines(bytes: &[u8]) -> (Vec<RawLine>, Header) {
    let content = decode(bytes);
    let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
    // Séparateur : celui qui découpe le plus de lignes en au moins 3 cellules.
    // La virgule est le séparateur décimal français : pas un séparateur de colonnes
    // si les lignes contiennent déjà des montants « 1 234,56 ».
    let comma_decimals =
        lines.iter().filter(|l| find_amounts(l).len() >= 2).count() * 2 >= lines.len();
    let delim = [';', '\t', ',', '|']
        .into_iter()
        .filter(|d| *d != ',' || !comma_decimals)
        .map(|d| (d, lines.iter().filter(|l| l.split(d).count() >= 3).count()))
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n * 2 >= lines.len().min(10))
        .map(|(d, _)| d);
    let mut out = vec![];
    let mut header: Header = vec![];
    for l in lines {
        let text = normalize(l);
        let mut date = None;
        let mut amounts = vec![];
        match delim {
            Some(d) => {
                for (i, cell) in l.split(d).enumerate() {
                    let t = cell.trim().trim_matches('"').trim();
                    if t.is_empty() {
                        continue;
                    }
                    if date.is_none()
                        && t.len() >= 6
                        && let Some(dt) = parse_date(t)
                    {
                        date = Some(dt);
                        continue;
                    }
                    if let Some(a) = parse_amount(t) {
                        amounts.push((i as f64, a));
                    }
                }
                if amounts.is_empty() || (is_header(&text) && amounts.len() < 2) {
                    if is_header(&text) {
                        header = l
                            .split(d)
                            .enumerate()
                            .map(|(i, c)| (i as f64, normalize(c.trim_matches('"'))))
                            .collect();
                    }
                    continue;
                }
            }
            None => {
                date = find_dates(l).first().map(|d| d.1);
                amounts = find_amounts(l)
                    .into_iter()
                    .map(|(p, a)| (p as f64, a))
                    .collect();
                if amounts.is_empty() {
                    continue;
                }
            }
        }
        out.push(RawLine {
            date,
            amounts,
            text,
        });
    }
    (out, header)
}

fn is_header(text: &str) -> bool {
    ["interet", "capital", "assurance", "echeance", "restant"]
        .iter()
        .filter(|k| text.contains(*k))
        .count()
        >= 2
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Principal,
    Interest,
    Insurance,
    Total,
    Remaining,
}

fn header_role(h: &str) -> Option<Role> {
    if h.contains("restant")
        || h.contains("crd")
        || h.contains("du apres")
        || h.contains("capital du")
    {
        Some(Role::Remaining)
    } else if h.contains("interet") {
        Some(Role::Interest)
    } else if h.contains("assur") {
        Some(Role::Insurance)
    } else if h.contains("amorti") || h.contains("capital") {
        Some(Role::Principal)
    } else if h.contains("echeance")
        || h.contains("mensualite")
        || h.contains("total")
        || h.contains("montant")
    {
        Some(Role::Total)
    } else {
        None
    }
}

/// Lit un tableau d'amortissement. `fallback_first_due` date les lignes si le
/// fichier ne porte pas de dates.
pub fn parse(file_name: &str, bytes: &[u8], fallback_first_due: NaiveDate) -> Result<ParsedTable> {
    let is_pdf = bytes.starts_with(b"%PDF") || file_name.to_lowercase().ends_with(".pdf");
    let (lines, header) = if is_pdf {
        pdf_lines(bytes)?
    } else {
        text_lines(bytes)
    };
    let not_found = || {
        Error::Invalid(
            "Je ne reconnais pas de tableau d'amortissement dans ce fichier : il faut au moins les colonnes « capital amorti » et « capital restant dû ».".into(),
        )
    };
    // Totaux et lignes à un seul montant écartés.
    let data: Vec<&RawLine> = lines
        .iter()
        .filter(|l| l.amounts.len() >= 2 && !l.text.contains("total"))
        .collect();
    if data.len() < 3 {
        return Err(not_found());
    }
    // Colonnes : nombre de montants le plus fréquent, positions moyennes.
    let mut counts = std::collections::BTreeMap::new();
    for l in &data {
        *counts.entry(l.amounts.len()).or_insert(0) += 1;
    }
    let k = counts
        .iter()
        .max_by_key(|(n, c)| (**c, **n))
        .map(|(n, _)| *n)
        .ok_or_else(not_found)?;
    let model: Vec<&&RawLine> = data.iter().filter(|l| l.amounts.len() == k).collect();
    let centers: Vec<f64> = (0..k)
        .map(|j| model.iter().map(|l| l.amounts[j].0).sum::<f64>() / model.len() as f64)
        .collect();
    let nearest = |x: f64| {
        centers
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
            .map(|(i, _)| i)
            .unwrap_or(0)
    };
    let mut skipped = (lines.len() - data.len()) as u32;
    let mut matrix: Vec<(Option<NaiveDate>, Vec<Cents>)> = vec![];
    // Si la plupart des lignes sont datées, une ligne sans date n'est pas une échéance.
    let dated = data.iter().filter(|l| l.date.is_some()).count() * 2 > data.len();
    for l in &data {
        if l.amounts.len() > k || l.amounts.len() + 2 < k || (dated && l.date.is_none()) {
            skipped += 1;
            continue;
        }
        let mut row = vec![0; k];
        for (x, a) in &l.amounts {
            row[nearest(*x)] = *a;
        }
        matrix.push((l.date, row));
    }
    let n = matrix.len();
    let col = |j: usize| -> Vec<Cents> { matrix.iter().map(|r| r.1[j]).collect() };
    let cols: Vec<Vec<Cents>> = (0..k).map(col).collect();

    // 1. Capital remboursé et restant dû : la paire qui enchaîne le mieux.
    //    offset 0 : restant dû après l'échéance ; 1 : avant l'échéance.
    let chain = |p: &[Cents], c: &[Cents], offset: usize| -> f64 {
        let ok = (1..n)
            .filter(|&i| {
                let (prev, cur, pr) = if offset == 0 {
                    (c[i - 1], c[i], p[i])
                } else {
                    (c[i - 1], c[i], p[i - 1])
                };
                (prev - pr - cur).abs() <= 2 || (pr == 0 && cur >= prev)
            })
            .count();
        ok as f64 / (n - 1) as f64
    };
    let header_roles: Vec<Option<Role>> = centers
        .iter()
        .map(|x| {
            header
                .iter()
                .filter(|(hx, _)| (hx - x).abs() < if is_pdf { 40.0 } else { 0.5 })
                .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
                .and_then(|(_, h)| header_role(h))
        })
        .collect();
    let mut best: Option<(f64, usize, usize, usize)> = None;
    for p in 0..k {
        for c in 0..k {
            if p == c || cols[c].iter().all(|v| *v == 0) || cols[p].iter().all(|v| *v == 0) {
                continue;
            }
            for offset in 0..2 {
                let mut s = chain(&cols[p], &cols[c], offset);
                if header_roles[p] == Some(Role::Principal)
                    && header_roles[c] == Some(Role::Remaining)
                {
                    s += 0.05;
                }
                if best.is_none_or(|b| s > b.0) {
                    best = Some((s, p, c, offset));
                }
            }
        }
    }
    let (score, p, c, offset) = best.ok_or_else(not_found)?;
    if score < 0.6 {
        return Err(not_found());
    }
    let principal = &cols[p];
    let remaining_after: Vec<Cents> = if offset == 0 {
        cols[c].clone()
    } else {
        (0..n).map(|i| cols[c][i] - principal[i]).collect()
    };
    let before: Vec<Cents> = (0..n)
        .map(|i| {
            if i == 0 {
                remaining_after[0] + principal[0]
            } else {
                remaining_after[i - 1]
            }
        })
        .collect();

    // 2. Intérêts, assurance et mensualité parmi les autres colonnes.
    let rest: Vec<usize> = (0..k).filter(|j| *j != p && *j != c).collect();
    let near = |a: Cents, b: Cents| (a - b).abs() <= 2;
    let fits = |t: usize, parts: &[usize]| -> f64 {
        (0..n)
            .filter(|&i| {
                near(
                    cols[t][i],
                    principal[i] + parts.iter().map(|j| cols[*j][i]).sum::<Cents>(),
                )
            })
            .count() as f64
            / n as f64
    };
    let mut interest: Option<usize> = rest
        .iter()
        .copied()
        .find(|j| header_roles[*j] == Some(Role::Interest));
    let mut insurance: Option<usize> = rest
        .iter()
        .copied()
        .find(|j| header_roles[*j] == Some(Role::Insurance));
    let mut totals: Vec<usize> = vec![];
    // Une colonne « échéance » égale à capital + autres colonnes identifie celles-ci.
    let mut found_total: Option<(usize, Vec<usize>)> = None;
    for &t in &rest {
        let others: Vec<usize> = rest.iter().copied().filter(|j| *j != t).collect();
        for &a in &others {
            if fits(t, &[a]) >= 0.8 && found_total.is_none() {
                found_total = Some((t, vec![a]));
            }
            for &b in others.iter().filter(|b| **b > a) {
                if fits(t, &[a, b]) >= 0.8 {
                    found_total = Some((t, vec![a, b]));
                }
            }
        }
    }
    if let Some((t, parts)) = &found_total {
        totals.push(*t);
        for &j in &rest {
            if j != *t
                && !parts.contains(&j)
                && rest.iter().any(|x| x != t && fits(j, &[*x]) >= 0.8)
            {
                totals.push(j);
            }
        }
        if interest.is_none()
            || insurance.is_none()
            || !parts.contains(&interest.unwrap_or(usize::MAX))
        {
            let sum = |j: usize| cols[j].iter().sum::<Cents>();
            let mut sorted = parts.clone();
            sorted.sort_by_key(|j| std::cmp::Reverse(sum(*j)));
            if header_roles[sorted[0]] == Some(Role::Insurance) && sorted.len() == 2 {
                sorted.swap(0, 1);
            }
            interest = Some(sorted[0]);
            insurance = sorted.get(1).copied();
        }
    } else if interest.is_none() {
        // Sans colonne « échéance » : les intérêts sont proportionnels au restant dû.
        let ratio = |j: usize| -> Option<f64> {
            let v: Vec<f64> = (0..n)
                .filter(|&i| before[i] > 0 && cols[j][i] > 0)
                .map(|i| cols[j][i] as f64 / before[i] as f64)
                .collect();
            (v.len() * 2 >= n).then(|| median(v))
        };
        let mut cands: Vec<(usize, f64)> = rest
            .iter()
            .filter(|j| insurance != Some(**j))
            .filter_map(|j| ratio(*j).filter(|r| *r < 0.02).map(|r| (*j, r)))
            .collect();
        cands.sort_by(|a, b| b.1.total_cmp(&a.1));
        interest = cands.first().map(|x| x.0);
        if insurance.is_none() {
            insurance = cands.get(1).map(|x| x.0);
        }
    }
    let zero = vec![0; n];
    let interest_col = interest.map_or(&zero, |j| &cols[j]);
    let insurance_col = insurance.map_or(&zero, |j| &cols[j]);

    // 3. Lignes, datées.
    let dates_found = matrix.iter().filter(|r| r.0.is_some()).count() * 10 >= n * 9;
    let mut rows = Vec::with_capacity(n);
    let mut anomalies = vec![];
    let mut first_due = fallback_first_due;
    if dates_found && let Some(d) = matrix.iter().find_map(|r| r.0) {
        first_due = d;
    }
    for i in 0..n {
        let date = match (dates_found, matrix[i].0) {
            (true, Some(d)) => d,
            _ => first_due
                .checked_add_months(Months::new(i as u32))
                .unwrap_or(first_due),
        };
        let grew = remaining_after[i] - before[i];
        let (pr, payment) = if principal[i] == 0 && grew > 0 {
            // Différé total : intérêts capitalisés.
            (-grew, 0)
        } else {
            (principal[i], principal[i] + interest_col[i])
        };
        if i > 0 && grew <= 0 && !near(before[i] - principal[i], remaining_after[i]) {
            anomalies.push(format!(
                "Échéance {} ({}) : le capital restant dû ne suit pas le capital remboursé.",
                i + 1,
                date.format("%d/%m/%Y")
            ));
        }
        if let Some(prev) = rows.last().map(|r: &ScheduleRow| r.date)
            && date <= prev
        {
            anomalies.push(format!(
                "Échéance {} : date {} antérieure à la précédente.",
                i + 1,
                date.format("%d/%m/%Y")
            ));
        }
        rows.push(ScheduleRow {
            date,
            payment_cents: payment,
            principal_cents: pr,
            interest_cents: interest_col[i],
            insurance_cents: insurance_col[i],
            prepaid_cents: 0,
            penalty_cents: 0,
            remaining_cents: remaining_after[i],
        });
    }
    anomalies.truncate(20);
    let amount = before[0];
    let repaid: Cents = rows.iter().map(|r| r.principal_cents).sum();
    let last_left = rows.last().map_or(0, |r| r.remaining_cents);
    if !near(repaid + last_left, amount) {
        anomalies.push(format!(
            "La somme du capital remboursé ({}) ne correspond pas au capital emprunté ({}).",
            euros(repaid),
            euros(amount)
        ));
    }
    if last_left > 100 {
        anomalies.push(format!(
            "Le tableau s'arrête avec {} encore dû : il manque peut-être des pages.",
            euros(last_left)
        ));
    }

    // 4. Caractéristiques déduites.
    let rate = {
        let v: Vec<f64> = (0..n)
            .filter(|&i| before[i] > 0 && interest_col[i] > 0)
            .map(|i| interest_col[i] as f64 / before[i] as f64 * 1200.0)
            .collect();
        (!v.is_empty())
            .then(|| (median(v) * 1000.0).round() / 1000.0)
            .or(interest.map(|_| 0.0))
    };
    let insurance_guess = insurance.map(|_| {
        let paying: Vec<Cents> = (0..n)
            .filter(|&i| before[i] > 0)
            .map(|i| insurance_col[i])
            .collect();
        let (lo, hi) = (
            paying.iter().min().copied().unwrap_or(0),
            paying.iter().max().copied().unwrap_or(0),
        );
        if hi - lo <= 2 {
            Insurance {
                rate_pct: 0.0,
                base: InsuranceBase::Initial,
                monthly_cents: Some(hi),
                borrowers: vec![],
            }
        } else {
            let v: Vec<f64> = (0..n)
                .filter(|&i| before[i] > 0)
                .map(|i| insurance_col[i] as f64 / before[i] as f64 * 1200.0)
                .collect();
            Insurance {
                rate_pct: (median(v) * 1000.0).round() / 1000.0,
                base: InsuranceBase::Restant,
                monthly_cents: None,
                borrowers: vec![],
            }
        }
    });
    let deferral_months = rows.iter().take_while(|r| r.principal_cents <= 0).count() as u32;
    let deferral = match rows.first() {
        _ if deferral_months == 0 || deferral_months as usize == rows.len() => Deferral::Aucun,
        Some(r) if r.principal_cents < 0 || r.payment_cents == 0 => Deferral::Total,
        _ => Deferral::Partiel,
    };
    let mut columns: Vec<(usize, &str)> = vec![
        (p, "capital remboursé"),
        (
            c,
            if offset == 0 {
                "restant dû"
            } else {
                "restant dû (avant échéance)"
            },
        ),
    ];
    if let Some(j) = interest {
        columns.push((j, "intérêts"));
    }
    if let Some(j) = insurance {
        columns.push((j, "assurance"));
    }
    for t in totals {
        columns.push((t, "mensualité"));
    }
    columns.sort_by_key(|x| x.0);
    if insurance.is_none() {
        anomalies.push("Pas de colonne d'assurance reconnue : renseigne l'assurance dans le prêt si tu en paies une.".into());
    }
    Ok(ParsedTable {
        dates_found,
        columns: columns.into_iter().map(|x| x.1.to_owned()).collect(),
        skipped_lines: skipped,
        anomalies,
        amount_cents: amount,
        months: rows.len() as u32,
        first_due: rows.first().map_or(first_due, |r| r.date),
        last_due: rows.last().map_or(first_due, |r| r.date),
        rate_pct: rate,
        insurance: insurance_guess,
        deferral,
        deferral_months: if deferral == Deferral::Aucun {
            0
        } else {
            deferral_months
        },
        total_interest_cents: rows.iter().map(|r| r.interest_cents).sum(),
        total_insurance_cents: rows.iter().map(|r| r.insurance_cents).sum(),
        rows,
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn euros(c: Cents) -> String {
    let e = c as f64 / 100.0;
    let s = format!("{:.2}", e.abs()).replace('.', ",");
    let (int, dec) = s.split_once(',').unwrap_or((&s, "00"));
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('\u{a0}');
        }
        grouped.push(ch);
    }
    format!("{}{grouped},{dec} €", if c < 0 { "-" } else { "" })
}

/// Date de 1re échéance par défaut : un mois après le déblocage.
pub fn default_first_due(start: NaiveDate) -> NaiveDate {
    start.checked_add_months(Months::new(1)).unwrap_or(start)
}

/// Mois entre deux dates (pour comparer des tableaux).
pub fn months_between(a: NaiveDate, b: NaiveDate) -> i32 {
    (b.year() - a.year()) * 12 + b.month() as i32 - a.month() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loan::Loan;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn fr(c: Cents) -> String {
        format!("{},{:02}", c / 100, c % 100)
    }

    #[test]
    fn reads_a_bank_csv_with_insurance() {
        let mut l = Loan::simple(150_000_00, 3.2, 240, d("2023-05-05"));
        l.insurance = Some(Insurance {
            rate_pct: 0.36,
            base: InsuranceBase::Initial,
            monthly_cents: None,
            borrowers: vec![],
        });
        let rows = l.schedule();
        let mut csv = String::from(
            "N°;Date échéance;Montant échéance;Intérêts;Capital amorti;Assurance;Capital restant dû\n",
        );
        for (i, r) in rows.iter().enumerate() {
            csv.push_str(&format!(
                "{};{};{};{};{};{};{}\n",
                i + 1,
                r.date.format("%d/%m/%Y"),
                fr(r.payment_cents + r.insurance_cents),
                fr(r.interest_cents),
                fr(r.principal_cents),
                fr(r.insurance_cents),
                fr(r.remaining_cents)
            ));
        }
        csv.push_str(&format!(
            "Total;;;{};150000,00;;\n",
            fr(rows.iter().map(|r| r.interest_cents).sum())
        ));
        let t = parse("tableau.csv", csv.as_bytes(), d("2000-01-01")).unwrap();
        assert!(t.anomalies.is_empty(), "{:?}", t.anomalies);
        assert_eq!(t.rows, rows);
        assert_eq!(t.amount_cents, 150_000_00);
        assert_eq!(t.months, 240);
        assert!(t.dates_found);
        assert_eq!(t.rate_pct, Some(3.2));
        assert_eq!(t.insurance.as_ref().unwrap().monthly_cents, Some(45_00));
        assert_eq!(
            t.columns,
            [
                "mensualité",
                "intérêts",
                "capital remboursé",
                "assurance",
                "restant dû"
            ]
        );
    }

    #[test]
    fn reads_text_without_headers_nor_dates() {
        let mut l = Loan::simple(80_000_00, 1.0, 60, d("2024-01-10"));
        l.deferral = Deferral::Partiel;
        l.deferral_months = 6;
        l.insurance = Some(Insurance {
            rate_pct: 0.4,
            base: InsuranceBase::Restant,
            monthly_cents: None,
            borrowers: vec![],
        });
        let rows = l.schedule();
        // ordre inhabituel, restant dû AVANT l'échéance, séparé par des espaces
        let mut txt = String::new();
        let mut before = 80_000_00;
        for r in &rows {
            txt.push_str(&format!(
                "{}   {}   {}   {}\n",
                fr(before),
                fr(r.insurance_cents),
                fr(r.principal_cents),
                fr(r.interest_cents)
            ));
            before = r.remaining_cents;
        }
        let t = parse("collé.txt", txt.as_bytes(), d("2024-02-10")).unwrap();
        assert!(!t.dates_found);
        assert_eq!(t.rows.len(), 60);
        assert_eq!(t.rows[0].date, d("2024-02-10"));
        assert_eq!(
            t.rows.iter().map(|r| r.principal_cents).collect::<Vec<_>>(),
            rows.iter().map(|r| r.principal_cents).collect::<Vec<_>>()
        );
        assert_eq!(t.rows[10].interest_cents, rows[10].interest_cents);
        assert_eq!(t.rows[10].insurance_cents, rows[10].insurance_cents);
        assert_eq!(t.deferral, Deferral::Partiel);
        assert_eq!(t.deferral_months, 6);
        assert_eq!(t.insurance.unwrap().base, InsuranceBase::Restant);
        assert_eq!(t.rate_pct, Some(1.0));
    }

    #[test]
    fn rejects_unrelated_files() {
        assert!(
            parse(
                "x.csv",
                b"Date;Libelle;Montant\n01/01/2026;Courses;-12,30\n02/01/2026;Salaire;2000,00\n",
                d("2026-01-01")
            )
            .is_err()
        );
    }

    #[test]
    fn flags_inconsistent_rows() {
        let rows = Loan::simple(10_000_00, 2.0, 12, d("2024-01-01")).schedule();
        let mut csv = String::from("Date;Capital;Intérêts;Capital restant dû\n");
        for (i, r) in rows.iter().enumerate() {
            let left = if i == 5 {
                r.remaining_cents + 100_00
            } else {
                r.remaining_cents
            };
            csv.push_str(&format!(
                "{};{};{};{}\n",
                r.date.format("%d/%m/%Y"),
                fr(r.principal_cents),
                fr(r.interest_cents),
                fr(left)
            ));
        }
        let t = parse("t.csv", csv.as_bytes(), d("2024-01-01")).unwrap();
        assert!(!t.anomalies.is_empty());
    }
}
