//! Opérations bancaires : enregistrement de celles que la banque transmet
//! (sans jamais compter deux fois une opération déjà importée d'un relevé),
//! lecture pour la page « Opérations », catégories et notes retouchées,
//! et reconstitution de l'historique du solde.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Days, NaiveDate};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::finance::categorize::{OpCategory, normalize};
use crate::finance::split::{SplitPart, validate_parts};
use crate::model::Cents;

/// Écart de dates toléré entre la même opération vue par la banque (date
/// comptable) et sur un relevé (date d'opération ou de valeur).
pub const MATCH_DAYS: i64 = 4;

/// Opération transmise par la banque.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BankOp {
    pub external_id: Option<String>,
    pub date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    pub label: String,
    pub counterparty: Option<String>,
    pub amount_cents: Cents,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BankOpsResult {
    /// Nouvelles opérations enregistrées.
    pub added: usize,
    /// Opérations déjà importées d'un relevé, reconnues et rattachées.
    pub linked: usize,
    /// Déjà connues d'une synchronisation précédente.
    pub known: usize,
    pub oldest: Option<NaiveDate>,
    pub newest: Option<NaiveDate>,
}

/// Une opération stockée, pour la page « Opérations ».
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OperationRow {
    pub id: i64,
    pub account_id: i64,
    pub date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    pub label: String,
    pub counterparty: Option<String>,
    pub amount_cents: Cents,
    /// « import » ou « banque ».
    pub source: String,
    /// Catégorie choisie à la main.
    pub category: Option<OpCategory>,
    /// Catégorie personnalisée choisie à la main (rangée sous `category`).
    pub custom: Option<u32>,
    pub note: String,
    /// Ventilation saisie à la main (vide si l'opération n'est pas ventilée).
    pub splits: Vec<SplitPart>,
    /// Étiquettes libres (« Vacances Bretagne 2026 », « Travaux cuisine »…).
    pub tags: Vec<String>,
    /// Compte en devise : montant d'origine (`amount_cents` est alors en euros,
    /// au taux BCE de la date).
    pub native: Option<NativeAmount>,
}

/// Montant dans la devise du compte.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NativeAmount {
    pub cents: Cents,
    pub currency: String,
}

/// Catégorie manuelle stockée : `{"type":"depense","kind":"enfants"}`, avec
/// éventuellement `"custom": 7` pour une catégorie personnalisée.
pub(crate) fn parse_category(raw: Option<String>) -> Option<OpCategory> {
    let mut v: serde_json::Value = serde_json::from_str(&raw?).ok()?;
    if let Some(o) = v.as_object_mut() {
        o.remove("custom");
    }
    serde_json::from_value(v).ok()
}

/// Catégorie personnalisée d'une catégorie manuelle stockée.
pub(crate) fn parse_custom(raw: Option<&str>) -> Option<u32> {
    let v: serde_json::Value = serde_json::from_str(raw?).ok()?;
    v.get("custom")?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
}

/// JSON stocké d'une catégorie manuelle (voir [`parse_category`]).
pub(crate) fn category_json(category: OpCategory, custom: Option<u32>) -> String {
    let mut v = serde_json::to_value(category).expect("JSON");
    if let (Some(id), Some(o)) = (custom, v.as_object_mut()) {
        o.insert("custom".into(), id.into());
    }
    v.to_string()
}

pub(crate) fn parse_splits(raw: Option<String>) -> Vec<SplitPart> {
    raw.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn parse_tags(raw: Option<String>) -> Vec<String> {
    raw.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Longueur maximale d'une étiquette.
pub const TAG_MAX_CHARS: usize = 40;

/// Étiquette nettoyée : espaces superflus retirés, longueur bornée ; `None` si vide.
pub fn clean_tag(raw: &str) -> Option<String> {
    let t: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t
        .trim_start_matches('#')
        .trim()
        .chars()
        .take(TAG_MAX_CHARS)
        .collect();
    (!t.is_empty()).then_some(t)
}

/// Clé de comparaison d'une étiquette : sans accents ni casse.
pub fn tag_key(t: &str) -> String {
    normalize(t)
}

fn tags_json(tags: &[String]) -> Option<String> {
    (!tags.is_empty()).then(|| serde_json::to_string(tags).expect("JSON"))
}

/// Identifiant de repli quand la banque n'en fournit pas : date, montant,
/// libellé et rang parmi les opérations identiques du lot.
fn synthetic_ids(ops: &[BankOp]) -> Vec<String> {
    let mut seen: BTreeMap<(NaiveDate, Cents, String), usize> = BTreeMap::new();
    ops.iter()
        .map(|o| match &o.external_id {
            Some(id) => id.clone(),
            None => {
                let label = normalize(&o.label);
                let n = seen
                    .entry((o.date, o.amount_cents, label.clone()))
                    .or_default();
                let id = format!("h:{}|{}|{}|{}", o.date, o.amount_cents, label, n);
                *n += 1;
                id
            }
        })
        .collect()
}

fn month_end(d: NaiveDate) -> NaiveDate {
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).expect("date valide") - Days::new(1)
}

/// Réglage des mois notés « sans relevé » : {compte: ["2021-03", …]}.
pub const QUIET_MONTHS_KEY: &str = "months_without_statement";
impl Store {
    /// Enregistre les opérations transmises par la banque pour un compte.
    ///
    /// Une opération déjà vue (même identifiant) est ignorée. Une opération
    /// déjà importée d'un relevé (même montant, dates à `MATCH_DAYS` jours près,
    /// pas encore rattachée) reçoit l'identifiant bancaire au lieu d'être
    /// ajoutée une seconde fois.
    pub fn save_bank_operations(&self, account_id: i64, ops: &[BankOp]) -> Result<BankOpsResult> {
        let tx = self.conn.unchecked_transaction()?;
        let mut known_ids: HashSet<String> = HashSet::new();
        // Opérations importées non rattachées : (id, date, montant)
        let mut unlinked: Vec<(i64, NaiveDate, Cents)> = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT id, date, amount_cents, external_id FROM operations WHERE account_id = ?1",
            )?;
            let rows = stmt.query_map([account_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    parse_date(1, &r.get::<_, String>(1)?)?,
                    r.get::<_, Cents>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?;
            for row in rows {
                let (id, date, amount, ext) = row?;
                match ext {
                    Some(e) => {
                        known_ids.insert(e);
                    }
                    None => unlinked.push((id, date, amount)),
                }
            }
        }
        let mut res = BankOpsResult::default();
        let mut used: HashSet<i64> = HashSet::new();
        {
            let mut insert = tx.prepare(
                "INSERT OR IGNORE INTO operations
                    (account_id, date, label, amount_cents, fingerprint, source, external_id, value_date, counterparty)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'banque', ?6, ?7, ?8)",
            )?;
            let mut link = tx.prepare(
                "UPDATE operations SET external_id = ?2,
                    value_date = COALESCE(value_date, ?3), counterparty = COALESCE(counterparty, ?4)
                 WHERE id = ?1",
            )?;
            for (op, ext) in ops.iter().zip(synthetic_ids(ops)) {
                res.oldest = Some(res.oldest.map_or(op.date, |d: NaiveDate| d.min(op.date)));
                res.newest = Some(res.newest.map_or(op.date, |d: NaiveDate| d.max(op.date)));
                if !known_ids.insert(ext.clone()) {
                    res.known += 1;
                    continue;
                }
                let distance = |d: NaiveDate| {
                    let a = (d - op.date).num_days().abs();
                    op.value_date.map_or(a, |v| a.min((d - v).num_days().abs()))
                };
                let candidate = unlinked
                    .iter()
                    .filter(|(id, d, amount)| {
                        *amount == op.amount_cents
                            && !used.contains(id)
                            && distance(*d) <= MATCH_DAYS
                    })
                    .min_by_key(|(_, d, _)| distance(*d))
                    .map(|(id, _, _)| *id);
                let value_date = op.value_date.map(|d| d.to_string());
                match candidate {
                    Some(id) => {
                        used.insert(id);
                        link.execute(params![id, ext, value_date, op.counterparty])?;
                        res.linked += 1;
                    }
                    None => {
                        res.added += insert.execute(params![
                            account_id,
                            op.date.to_string(),
                            op.label.trim(),
                            op.amount_cents,
                            format!("bank|{ext}"),
                            ext,
                            value_date,
                            op.counterparty,
                        ])?;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(res)
    }

    /// Toutes les opérations, des plus récentes aux plus anciennes.
    /// Couverture des opérations par compte : mois présents, première et
    /// dernière date (pour « ce qu'il manque »).
    pub fn operations_coverage(
        &self,
    ) -> Result<std::collections::HashMap<i64, crate::gaps::OpsCoverage>> {
        let mut stmt = self.conn.prepare(
            "SELECT account_id, substr(date, 1, 7), MIN(date), MAX(date) FROM operations GROUP BY account_id, substr(date, 1, 7)",
        )?;
        let mut out: std::collections::HashMap<i64, crate::gaps::OpsCoverage> =
            std::collections::HashMap::new();
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let quiet = self.quiet_months()?;
        for row in rows {
            let (id, month, min, max) = row?;
            let e = out.entry(id).or_insert_with(|| crate::gaps::OpsCoverage {
                quiet: quiet.get(&id).cloned().unwrap_or_default(),
                ..Default::default()
            });
            let min = parse_date(2, &min)?;
            let max = parse_date(3, &max)?;
            e.first = Some(e.first.map_or(min, |d| d.min(min)));
            e.last = Some(e.last.map_or(max, |d| d.max(max)));
            e.months.insert(month);
        }
        Ok(out)
    }

    /// Mois notés « sans relevé » (aucun mouvement), par compte.
    pub fn quiet_months(&self) -> Result<crate::gaps::QuietMonths> {
        Ok(self
            .get_setting(QUIET_MONTHS_KEY)?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    /// Note (ou retire) des mois « sans relevé » pour un compte : ils ne sont
    /// plus signalés comme relevés manquants. Renvoie les mois changés.
    pub fn set_quiet_months(
        &self,
        account_id: i64,
        months: &[String],
        quiet: bool,
    ) -> Result<Vec<String>> {
        if let Some(bad) = months.iter().find(|m| !crate::gaps::is_month_key(m)) {
            return Err(crate::Error::Invalid(format!("mois invalide : {bad}")));
        }
        let mut all = self.quiet_months()?;
        let set = all.entry(account_id).or_default();
        let changed: Vec<String> = months
            .iter()
            .filter(|m| {
                if quiet {
                    set.insert((*m).clone())
                } else {
                    set.remove(*m)
                }
            })
            .cloned()
            .collect();
        if set.is_empty() {
            all.remove(&account_id);
        }
        if !changed.is_empty() {
            self.set_setting(
                QUIET_MONTHS_KEY,
                &serde_json::to_string(&all).expect("JSON"),
            )?;
        }
        Ok(changed)
    }

    pub fn all_operation_rows(&self) -> Result<Vec<OperationRow>> {
        Ok(self.operation_rows_shared()?.as_ref().clone())
    }

    /// Comme `all_operation_rows`, sans copie (lecture gardée tant que rien ne change).
    pub fn operation_rows_shared(&self) -> Result<std::sync::Arc<Vec<OperationRow>>> {
        if let Some(v) = &self.fresh_cache()?.operations {
            return Ok(v.clone());
        }
        let rows = std::sync::Arc::new(self.read_operation_rows()?);
        self.fresh_cache()?.operations = Some(rows.clone());
        Ok(rows)
    }

    fn read_operation_rows(&self) -> Result<Vec<OperationRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, account_id, date, value_date, label, counterparty, amount_cents, source, category, note, splits, tags
             FROM operations ORDER BY date DESC, id DESC",
        )?;
        let conv = self.op_converter()?;
        let rows = stmt.query_map([], |r| {
            let (account_id, date, amount): (i64, NaiveDate, Cents) = (
                r.get(1)?,
                parse_date(2, &r.get::<_, String>(2)?)?,
                r.get(6)?,
            );
            let native = conv(account_id, amount, date);
            let mut splits = parse_splits(r.get(10)?);
            let raw_category: Option<String> = r.get(8)?;
            if let Some((eur, _)) = &native {
                super::fx::scale_parts(&mut splits, amount, *eur);
            }
            Ok(OperationRow {
                id: r.get(0)?,
                account_id,
                date,
                value_date: r
                    .get::<_, Option<String>>(3)?
                    .map(|s| parse_date(3, &s))
                    .transpose()?,
                label: r.get(4)?,
                counterparty: r.get(5)?,
                amount_cents: native.as_ref().map_or(amount, |n| n.0),
                source: r.get(7)?,
                custom: parse_custom(raw_category.as_deref()),
                category: parse_category(raw_category),
                note: r.get(9)?,
                splits,
                tags: parse_tags(r.get(11)?),
                native: native.map(|(_, currency)| NativeAmount {
                    cents: amount,
                    currency,
                }),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Fixe (ou efface avec `None`) la catégorie de plusieurs opérations.
    /// Une opération ventilée redevient d'une seule catégorie.
    pub fn set_operations_category(
        &self,
        ids: &[i64],
        category: Option<OpCategory>,
    ) -> Result<usize> {
        self.set_operations_category_custom(ids, category, None)
    }

    /// Comme [`Self::set_operations_category`], avec une catégorie
    /// personnalisée rangée sous `category`.
    pub fn set_operations_category_custom(
        &self,
        ids: &[i64],
        category: Option<OpCategory>,
        custom: Option<u32>,
    ) -> Result<usize> {
        let json = category.map(|c| category_json(c, custom));
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        {
            let mut stmt =
                tx.prepare("UPDATE operations SET category = ?2, splits = NULL WHERE id = ?1")?;
            for id in ids {
                n += stmt.execute(params![id, json])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    /// Ventile une opération sur plusieurs catégories (`None` : annule la
    /// ventilation, l'opération revient à sa catégorie automatique).
    pub fn set_operation_splits(&self, id: i64, parts: Option<&[SplitPart]>) -> Result<()> {
        let amount: Cents = self
            .conn
            .query_row(
                "SELECT amount_cents FROM operations WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| Error::NotFound)?;
        let json = match parts {
            Some(p) => {
                validate_parts(amount, p)?;
                let clean: Vec<SplitPart> = p
                    .iter()
                    .map(|x| SplitPart {
                        note: x.note.trim().to_owned(),
                        ..x.clone()
                    })
                    .collect();
                Some(serde_json::to_string(&clean).expect("JSON"))
            }
            None => None,
        };
        self.conn.execute(
            "UPDATE operations SET splits = ?2, category = NULL WHERE id = ?1",
            params![id, json],
        )?;
        Ok(())
    }

    /// Toutes les étiquettes utilisées, avec leur graphie d'origine.
    fn known_tags(&self) -> Result<BTreeMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT tags FROM operations WHERE tags IS NOT NULL")?;
        let rows = stmt.query_map([], |r| r.get::<_, Option<String>>(0))?;
        let mut out = BTreeMap::new();
        for raw in rows {
            for t in parse_tags(raw?) {
                out.entry(tag_key(&t)).or_insert(t);
            }
        }
        Ok(out)
    }

    /// Ajoute et retire des étiquettes sur plusieurs opérations.
    /// Une étiquette déjà utilisée garde sa graphie (« vacances » rejoint « Vacances »).
    pub fn edit_operations_tags(
        &self,
        ids: &[i64],
        add: &[String],
        remove: &[String],
    ) -> Result<usize> {
        let known = self.known_tags()?;
        let add: Vec<String> = add
            .iter()
            .filter_map(|t| clean_tag(t))
            .map(|t| known.get(&tag_key(&t)).cloned().unwrap_or(t))
            .collect();
        let remove: HashSet<String> = remove.iter().map(|t| tag_key(t)).collect();
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        {
            let mut get = tx.prepare("SELECT tags FROM operations WHERE id = ?1")?;
            let mut set = tx.prepare("UPDATE operations SET tags = ?2 WHERE id = ?1")?;
            for id in ids {
                let Some(raw) = get.query_row([id], |r| r.get::<_, Option<String>>(0)).ok() else {
                    continue;
                };
                let mut tags: Vec<String> = parse_tags(raw)
                    .into_iter()
                    .filter(|t| !remove.contains(&tag_key(t)))
                    .collect();
                for t in &add {
                    if !tags.iter().any(|x| tag_key(x) == tag_key(t)) {
                        tags.push(t.clone());
                    }
                }
                n += set.execute(params![id, tags_json(&tags)])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    /// Renomme une étiquette partout (`to` vide : la supprime partout).
    /// Si le nouveau nom existe déjà, les deux étiquettes fusionnent.
    pub fn rename_tag(&self, from: &str, to: &str) -> Result<usize> {
        let from = tag_key(from);
        let to = clean_tag(to);
        let tx = self.conn.unchecked_transaction()?;
        let rows: Vec<(i64, Vec<String>)> = {
            let mut stmt = tx.prepare("SELECT id, tags FROM operations WHERE tags IS NOT NULL")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, parse_tags(r.get(1)?))))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let mut n = 0;
        {
            let mut set = tx.prepare("UPDATE operations SET tags = ?2 WHERE id = ?1")?;
            for (id, tags) in rows {
                if !tags.iter().any(|t| tag_key(t) == from) {
                    continue;
                }
                let mut out: Vec<String> = Vec::new();
                for t in tags {
                    let t = if tag_key(&t) == from {
                        match &to {
                            Some(x) => x.clone(),
                            None => continue,
                        }
                    } else {
                        t
                    };
                    if !out.iter().any(|x| tag_key(x) == tag_key(&t)) {
                        out.push(t);
                    }
                }
                n += set.execute(params![id, tags_json(&out)])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn set_operation_note(&self, id: i64, note: &str) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE operations SET note = ?2 WHERE id = ?1",
            params![id, note.trim()],
        )?;
        if n == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Opérations d'un compte (date, montant, banque ?) pour repérer les doublons à l'import.
    pub fn existing_operations(&self, account_id: i64) -> Result<Vec<crate::import::ExistingOp>> {
        let mut stmt = self.conn.prepare(
            "SELECT date, amount_cents, fingerprint, source FROM operations WHERE account_id = ?1 ORDER BY date",
        )?;
        let rows = stmt.query_map([account_id], |r| {
            Ok(crate::import::ExistingOp {
                date: parse_date(0, &r.get::<_, String>(0)?)?,
                amount_cents: r.get(1)?,
                fingerprint: r.get(2)?,
                from_bank: r.get::<_, String>(3)? == "banque",
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Reconstitue le solde de fin de mois d'un compte en remontant les
    /// opérations depuis le solde du jour : solde(d) = solde du jour − opérations après d.
    ///
    /// Seules les dates à partir de `from` (veille de la plus ancienne opération
    /// d'un historique complet) sont calculées. Une valeur saisie ou importée
    /// n'est jamais remplacée : seules les valeurs « historique » le sont.
    pub fn rebuild_balance_history(
        &self,
        account_id: i64,
        balance_today: Cents,
        today: NaiveDate,
        from: NaiveDate,
    ) -> Result<usize> {
        let ops: Vec<(NaiveDate, Cents)> = {
            let mut stmt = self.conn.prepare(
                "SELECT date, amount_cents FROM operations WHERE account_id = ?1 AND date > ?2 ORDER BY date DESC",
            )?;
            let rows = stmt.query_map(params![account_id, from.to_string()], |r| {
                Ok((
                    parse_date(0, &r.get::<_, String>(0)?)?,
                    r.get::<_, Cents>(1)?,
                ))
            })?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let mut dates = vec![from];
        let mut m = month_end(from);
        if m == from {
            m = month_end(m + Days::new(1));
        }
        while m < today {
            dates.push(m);
            m = month_end(m + Days::new(1));
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut written = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO valuations (account_id, date, value_cents, source) VALUES (?1, ?2, ?3, 'historique')
                 ON CONFLICT (account_id, date) DO UPDATE SET value_cents = excluded.value_cents
                 WHERE valuations.source = 'historique'",
            )?;
            for d in dates.into_iter().rev() {
                let after: Cents = ops.iter().filter(|(od, _)| *od > d).map(|(_, a)| a).sum();
                written +=
                    stmt.execute(params![account_id, d.to_string(), balance_today - after])?;
            }
        }
        tx.commit()?;
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::profile::ExpenseKind;
    use crate::import::ParsedOp;
    use crate::model::{AccountKind, NewAccount};
    use crate::store::ImportCommit;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn bank(ext: Option<&str>, date: &str, label: &str, amount: Cents) -> BankOp {
        BankOp {
            external_id: ext.map(Into::into),
            date: d(date),
            value_date: None,
            label: label.into(),
            counterparty: None,
            amount_cents: amount,
        }
    }

    fn account(s: &Store) -> i64 {
        s.create_account(&NewAccount {
            name: "Courant".into(),
            institution: "BoursoBank".into(),
            kind: AccountKind::CompteCourant,
        })
        .unwrap()
        .id
    }

    #[test]
    fn bank_operations_are_never_counted_twice() {
        let s = Store::in_memory().unwrap();
        let acc = account(&s);
        // Un relevé importé contient déjà le prélèvement EDF, daté au jour d'opération.
        s.commit_import(&ImportCommit {
            file_name: "releve.pdf".into(),
            file_hash: "h".into(),
            format: "PDF".into(),
            account_hint: None,
            account_id: Some(acc),
            new_account: None,
            operations: vec![ParsedOp {
                date: d("2026-11-02"),
                label: "PRLV EDF".into(),
                amount_cents: -4500,
            }],
            valuations: vec![],
            fingerprints: None,
        })
        .unwrap();

        let ops = vec![
            bank(Some("E1"), "2026-11-04", "PRLV SEPA EDF", -4500),
            bank(Some("E2"), "2026-11-05", "CB BOULANGERIE", -320),
            bank(None, "2026-11-05", "CB BOULANGERIE", -320),
            bank(None, "2026-11-05", "CB BOULANGERIE", -320),
        ];
        let r = s.save_bank_operations(acc, &ops).unwrap();
        assert_eq!((r.added, r.linked, r.known), (3, 1, 0));
        assert_eq!(
            (r.oldest, r.newest),
            (Some(d("2026-11-04")), Some(d("2026-11-05")))
        );
        // Deuxième synchro : rien de nouveau.
        let r = s.save_bank_operations(acc, &ops).unwrap();
        assert_eq!((r.added, r.linked, r.known), (0, 0, 4));
        let rows = s.all_operation_rows().unwrap();
        assert_eq!(rows.len(), 4);
        let edf = rows.iter().find(|o| o.amount_cents == -4500).unwrap();
        assert_eq!((edf.source.as_str(), edf.date), ("import", d("2026-11-02")));
    }

    #[test]
    fn categories_and_notes() {
        let s = Store::in_memory().unwrap();
        let acc = account(&s);
        s.save_bank_operations(acc, &[bank(Some("1"), "2026-11-04", "CB TRUC", -1000)])
            .unwrap();
        let id = s.all_operation_rows().unwrap()[0].id;
        let cat = OpCategory::Depense(ExpenseKind::Loisirs);
        assert_eq!(s.set_operations_category(&[id], Some(cat)).unwrap(), 1);
        s.set_operation_note(id, " cadeau ").unwrap();
        let row = &s.all_operation_rows().unwrap()[0];
        assert_eq!((row.category, row.note.as_str()), (Some(cat), "cadeau"));
        assert_eq!(
            s.operations_since(d("2026-01-01")).unwrap()[0].category,
            Some(cat)
        );
        s.set_operations_category(&[id], None).unwrap();
        assert_eq!(s.all_operation_rows().unwrap()[0].category, None);
        assert!(s.set_operation_note(999, "x").is_err());
    }

    #[test]
    fn custom_categories_follow_parent_and_return_on_delete() {
        use crate::finance::categorize::Rule;
        use crate::finance::split::SplitPart;
        let s = Store::in_memory().unwrap();
        let acc = account(&s);
        s.save_bank_operations(
            acc,
            &[
                bank(Some("1"), "2026-11-04", "PRLV CANTINE MAIRIE", -8000),
                bank(Some("2"), "2026-11-05", "CB CARREFOUR", -5000),
            ],
        )
        .unwrap();
        let rows = s.all_operation_rows().unwrap();
        let id_of = |l: &str| rows.iter().find(|r| r.label == l).unwrap().id;
        let (cantine, carrefour) = (id_of("PRLV CANTINE MAIRIE"), id_of("CB CARREFOUR"));
        let enfants = OpCategory::Depense(ExpenseKind::Enfants);
        let sante = OpCategory::Depense(ExpenseKind::Sante);
        let alim = OpCategory::Depense(ExpenseKind::Alimentation);
        let c = s.save_custom_category(None, "Cantine", enfants).unwrap();
        s.set_operations_category_custom(&[cantine], Some(enfants), Some(c.id))
            .unwrap();
        s.set_operation_splits(
            carrefour,
            Some(&[
                SplitPart {
                    amount_cents: -3000,
                    category: alim,
                    custom: None,
                    note: String::new(),
                },
                SplitPart {
                    amount_cents: -2000,
                    category: enfants,
                    custom: Some(c.id),
                    note: String::new(),
                },
            ]),
        )
        .unwrap();
        let mut p = s.finance_profile().unwrap();
        p.category_rules.push(Rule {
            custom: Some(c.id),
            ..Rule::contains("GOUTER", enfants)
        });
        s.save_finance_profile(&p).unwrap();
        let row = |id| {
            s.all_operation_rows()
                .unwrap()
                .into_iter()
                .find(|r| r.id == id)
                .unwrap()
        };
        assert_eq!(row(cantine).custom, Some(c.id));
        // Les indicateurs ne voient que la catégorie parente.
        assert!(
            s.operations_since(d("2026-01-01"))
                .unwrap()
                .iter()
                .all(|o| o.category.is_some())
        );
        assert_eq!(s.custom_category_counts().unwrap()[&c.id], 2);

        // Nouveau parent : opérations, parts et règles suivent.
        s.save_custom_category(Some(c.id), "Cantine", sante)
            .unwrap();
        assert_eq!(row(cantine).category, Some(sante));
        assert_eq!(row(cantine).custom, Some(c.id));
        assert_eq!(row(carrefour).splits[1].category, sante);
        assert_eq!(
            s.finance_profile().unwrap().category_rules[0].category,
            sante
        );

        // Suppression : tout revient dans le parent, sans catégorie personnalisée.
        assert_eq!(s.delete_custom_category(c.id).unwrap(), 2);
        assert_eq!(
            (row(cantine).category, row(cantine).custom),
            (Some(sante), None)
        );
        assert_eq!(row(carrefour).splits[1].custom, None);
        let p = s.finance_profile().unwrap();
        assert!(p.custom_categories.is_empty());
        assert_eq!(p.category_rules[0].custom, None);
        assert!(s.delete_custom_category(c.id).is_err());
    }

    #[test]
    fn splits_flow_into_indicators_and_tags_merge() {
        use crate::finance::split::SplitPart;
        let s = Store::in_memory().unwrap();
        let acc = account(&s);
        s.save_bank_operations(
            acc,
            &[
                bank(Some("1"), "2026-11-04", "CB FNAC", -5000),
                bank(Some("2"), "2026-11-05", "CB SNCF", -2000),
            ],
        )
        .unwrap();
        let id = s
            .all_operation_rows()
            .unwrap()
            .iter()
            .find(|r| r.label == "CB FNAC")
            .unwrap()
            .id;
        let loisirs = OpCategory::Depense(ExpenseKind::Loisirs);
        let alim = OpCategory::Depense(ExpenseKind::Alimentation);
        let parts = vec![
            SplitPart {
                amount_cents: -3000,
                category: loisirs,
                custom: None,
                note: " livres ".into(),
            },
            SplitPart {
                amount_cents: -2000,
                category: alim,
                custom: None,
                note: String::new(),
            },
        ];
        // La somme doit tomber juste.
        let bad = [
            parts[0].clone(),
            SplitPart {
                amount_cents: -1000,
                ..parts[1].clone()
            },
        ];
        assert!(s.set_operation_splits(id, Some(&bad)).is_err());
        s.set_operations_category(&[id], Some(alim)).unwrap();
        s.set_operation_splits(id, Some(&parts)).unwrap();
        let row = s
            .all_operation_rows()
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(
            (row.category, row.splits.len(), row.splits[0].note.as_str()),
            (None, 2, "livres")
        );
        // Les indicateurs lisent les parts.
        let ops = s.operations_since(d("2026-01-01")).unwrap();
        let fnac: Vec<(Cents, Option<OpCategory>)> = ops
            .iter()
            .filter(|o| o.label == "CB FNAC")
            .map(|o| (o.amount_cents, o.category))
            .collect();
        assert_eq!(fnac, vec![(-3000, Some(loisirs)), (-2000, Some(alim))]);
        // Choisir une catégorie unique annule la ventilation.
        s.set_operations_category(&[id], Some(alim)).unwrap();
        assert!(
            s.all_operation_rows()
                .unwrap()
                .iter()
                .find(|r| r.id == id)
                .unwrap()
                .splits
                .is_empty()
        );
        s.set_operation_splits(id, Some(&parts)).unwrap();
        s.set_operation_splits(id, None).unwrap();
        assert_eq!(s.operations_since(d("2026-01-01")).unwrap().len(), 2);

        // Étiquettes : graphie conservée, doublons fusionnés, renommage et suppression.
        let ids: Vec<i64> = s
            .all_operation_rows()
            .unwrap()
            .iter()
            .map(|r| r.id)
            .collect();
        s.edit_operations_tags(&[id], &["Vacances  Bretagne".into()], &[])
            .unwrap();
        s.edit_operations_tags(&ids, &["#vacances bretagne".into(), "Pro".into()], &[])
            .unwrap();
        let tags = |s: &Store| {
            s.all_operation_rows()
                .unwrap()
                .into_iter()
                .map(|r| (r.label, r.tags))
                .collect::<Vec<_>>()
        };
        assert!(
            tags(&s)
                .iter()
                .all(|(_, t)| t == &vec!["Vacances Bretagne".to_string(), "Pro".to_string()])
        );
        s.edit_operations_tags(&[id], &[], &["PRO".into()]).unwrap();
        s.rename_tag("vacances bretagne", "Pro").unwrap();
        let t = tags(&s);
        assert!(
            t.iter().all(|(_, t)| t == &vec!["Pro".to_string()]),
            "{t:?}"
        );
        s.rename_tag("pro", "").unwrap();
        assert!(tags(&s).iter().all(|(_, t)| t.is_empty()));
    }

    #[test]
    fn rebuilds_month_end_balances() {
        let s = Store::in_memory().unwrap();
        let acc = account(&s);
        s.save_bank_operations(
            acc,
            &[
                bank(Some("1"), "2026-09-10", "SALAIRE", 200000),
                bank(Some("2"), "2026-10-05", "LOYER", -80000),
                bank(Some("3"), "2026-11-20", "CB", -5000),
            ],
        )
        .unwrap();
        // Une valeur saisie à la main fin octobre est conservée.
        s.set_valuation(acc, d("2026-10-31"), 99, "manual").unwrap();
        let n = s
            .rebuild_balance_history(acc, 300000, d("2026-12-04"), d("2026-09-09"))
            .unwrap();
        assert_eq!(n, 3);
        let v: Vec<(NaiveDate, Cents, String)> = s
            .list_valuations(acc)
            .unwrap()
            .into_iter()
            .map(|v| (v.date, v.value_cents, v.source))
            .collect();
        assert!(v.contains(&(d("2026-09-09"), 185000, "historique".into())));
        assert!(v.contains(&(d("2026-09-30"), 385000, "historique".into())));
        assert!(v.contains(&(d("2026-10-31"), 99, "manual".into())));
        assert!(v.contains(&(d("2026-11-30"), 300000, "historique".into())));
        // Recalcul : les valeurs « historique » sont mises à jour.
        s.rebuild_balance_history(acc, 310000, d("2026-12-04"), d("2026-09-09"))
            .unwrap();
        assert_eq!(
            s.list_valuations(acc)
                .unwrap()
                .iter()
                .find(|v| v.date == d("2026-11-30"))
                .unwrap()
                .value_cents,
            310000
        );
    }
}
