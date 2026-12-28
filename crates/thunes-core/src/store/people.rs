//! Storage of people and account holders.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Row, params};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::people::{
    FULL_SHARE, NewPerson, Owner, Ownership, Person, Relation, Right, Scope, validate_owners,
};
use crate::transmission::{self, Bequest, Donation, DonationKind, GiftDeed, GiftLine, Kinship};

const PERSON_SELECT: &str = "SELECT id, name, relation, birth_date, color, in_household, archived, death_date, parentage, disabled, sibling_exempt, family_side, parent_id FROM persons";

/// The family side is only kept for relatives who have one.
fn family_side(new: &NewPerson) -> Option<&'static str> {
    new.family_side
        .filter(|_| new.relation.has_side())
        .map(crate::people::FamilySide::as_str)
}

fn person_from_row(r: &Row<'_>) -> rusqlite::Result<Person> {
    let relation: String = r.get(2)?;
    let birth: Option<String> = r.get(3)?;
    Ok(Person {
        id: r.get(0)?,
        name: r.get(1)?,
        relation: Relation::parse(&relation),
        birth_date: birth.map(|b| parse_date(3, &b)).transpose()?,
        color: r.get(4)?,
        in_household: r.get(5)?,
        archived: r.get(6)?,
        death_date: r
            .get::<_, Option<String>>(7)?
            .map(|d| parse_date(7, &d))
            .transpose()?,
        parentage: crate::people::Parentage::parse(r.get::<_, Option<String>>(8)?.as_deref()),
        disabled: r.get(9)?,
        sibling_exempt: r.get(10)?,
        family_side: crate::people::FamilySide::parse(r.get::<_, Option<String>>(11)?.as_deref()),
        parent_id: r.get(12)?,
    })
}

const DONATION_SELECT: &str =
    "SELECT id, date, donor_id, donee_id, kind, kinship, value_cents, right, account_id,
    duties_paid_cents, note, outside_share FROM donations";

fn donation_from_row(r: &Row<'_>) -> rusqlite::Result<Donation> {
    let date: String = r.get(1)?;
    let kind: String = r.get(4)?;
    let kinship: String = r.get(5)?;
    let right: String = r.get(7)?;
    Ok(Donation {
        id: r.get(0)?,
        date: parse_date(1, &date)?,
        donor_id: r.get(2)?,
        donee_id: r.get(3)?,
        kind: DonationKind::parse(&kind),
        kinship: Kinship::parse(&kinship),
        value_cents: r.get(6)?,
        right: Right::parse(&right),
        account_id: r.get(8)?,
        duties_paid_cents: r.get(9)?,
        note: r.get(10)?,
        outside_share: r.get(11)?,
    })
}

fn clean(new: &NewPerson) -> Result<(String, Option<String>)> {
    let name = new.name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("le prénom est obligatoire".into()));
    }
    if let (Some(b), Some(d)) = (new.birth_date, new.death_date)
        && d < b
    {
        return Err(Error::Invalid(
            "la date de décès précède la date de naissance".into(),
        ));
    }
    let color = new
        .color
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    if let Some(c) = color {
        let ok =
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
        if !ok {
            return Err(Error::Invalid(
                "couleur invalide (format #rrggbb attendu)".into(),
            ));
        }
    }
    Ok((name.to_string(), color.map(str::to_string)))
}

/// Writes an account's holders within an open transaction.
fn write_owners(tx: &rusqlite::Transaction<'_>, account_id: i64, owners: &[Owner]) -> Result<()> {
    // The usufruct reversion clause is kept while the account stays dismembered.
    let reversion: bool = tx.query_row(
        "SELECT COALESCE(MAX(reversion), 0) FROM account_owners WHERE account_id = ?1",
        [account_id],
        |r| r.get(0),
    )?;
    let reversion = reversion && owners.iter().any(|o| o.right == Right::Usufruct);
    tx.execute(
        "DELETE FROM account_owners WHERE account_id = ?1",
        [account_id],
    )?;
    for o in owners {
        tx.execute(
            "INSERT INTO account_owners (account_id, person_id, share_bp, right, reversion) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![account_id, o.person_id, o.share_bp, o.right.as_str(), reversion],
        )?;
    }
    // share held by tracked people (full ownership or nue-propriété / bare ownership)
    let mut total: u32 = owners
        .iter()
        .filter(|o| o.right != Right::Usufruct)
        .map(|o| o.share_bp)
        .sum();
    if total == 0 {
        total = FULL_SHARE; // only usufruit: the record keeps the whole asset
    }
    tx.execute(
        "UPDATE properties SET share_pct = ?2 WHERE account_id = ?1",
        params![account_id, f64::from(total) * 100.0 / f64::from(FULL_SHARE)],
    )?;
    Ok(())
}

impl Store {
    /// People, "Moi" (me) first, then the household, then the others.
    pub fn list_persons(&self) -> Result<Vec<Person>> {
        let mut stmt = self.conn.prepare(&format!(
            "{PERSON_SELECT} ORDER BY archived, relation <> 'moi', in_household DESC, sort_order, id"
        ))?;
        let rows = stmt.query_map([], person_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_person(&self, id: i64) -> Result<Person> {
        self.conn
            .query_row(
                &format!("{PERSON_SELECT} WHERE id = ?1"),
                [id],
                person_from_row,
            )
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn create_person(&self, new: &NewPerson) -> Result<Person> {
        let (name, color) = clean(new)?;
        if new.relation == Relation::Me {
            return Err(Error::Invalid("il ne peut y avoir qu'un « Moi »".into()));
        }
        self.conn.execute(
            "INSERT INTO persons (name, relation, birth_date, color, in_household, archived, death_date, parentage, disabled, sibling_exempt, family_side, parent_id, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM persons))",
            params![
                name,
                new.relation.as_str(),
                new.birth_date.map(|d| d.to_string()),
                color,
                new.in_household,
                new.archived,
                new.death_date.map(|d| d.to_string()),
                new.parentage.as_str(),
                new.disabled,
                new.sibling_exempt,
                family_side(new),
                self.checked_parent(None, new)?
            ],
        )?;
        self.get_person(self.conn.last_insert_rowid())
    }

    pub fn update_person(&self, id: i64, new: &NewPerson) -> Result<Person> {
        let (name, color) = clean(new)?;
        let current = self.get_person(id)?;
        // "Moi" stays "Moi", in the household and active.
        let is_me = current.relation == Relation::Me;
        if !is_me && new.relation == Relation::Me {
            return Err(Error::Invalid("il ne peut y avoir qu'un « Moi »".into()));
        }
        self.conn.execute(
            "UPDATE persons SET name = ?2, relation = ?3, birth_date = ?4, color = ?5,
                in_household = ?6, archived = ?7, death_date = ?8, parentage = ?9, disabled = ?10,
                sibling_exempt = ?11, family_side = ?12, parent_id = ?13 WHERE id = ?1",
            params![
                id,
                name,
                if is_me { Relation::Me } else { new.relation }.as_str(),
                new.birth_date.map(|d| d.to_string()),
                color,
                is_me || new.in_household,
                !is_me && new.archived,
                if is_me {
                    None
                } else {
                    new.death_date.map(|d| d.to_string())
                },
                new.parentage.as_str(),
                new.disabled,
                new.sibling_exempt,
                if is_me { None } else { family_side(new) },
                if is_me {
                    None
                } else {
                    self.checked_parent(Some(id), new)?
                }
            ],
        )?;
        self.get_person(id)
    }

    /// The "child of" link, kept only when it points to a person whose relation can
    /// be this person's parent (a nephew's parent is a brother or sister…).
    fn checked_parent(&self, id: Option<i64>, new: &NewPerson) -> Result<Option<i64>> {
        let (Some(pid), Some(expected)) = (new.parent_id, new.relation.parent_relation()) else {
            return Ok(None);
        };
        if Some(pid) == id {
            return Ok(None);
        }
        let parent = self.get_person(pid)?;
        if parent.relation != expected {
            return Err(Error::Invalid(format!(
                "« {} » ne peut pas être le parent de cette personne : choisis un(e) {}",
                parent.name,
                crate::people::relation_label(expected).to_lowercase()
            )));
        }
        Ok(Some(pid))
    }

    /// Deletes a person who no longer holds anything.
    pub fn delete_person(&self, id: i64) -> Result<()> {
        let p = self.get_person(id)?;
        if p.relation == Relation::Me {
            return Err(Error::Invalid("« Moi » ne peut pas être supprimé".into()));
        }
        let owned: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM account_owners WHERE person_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let gifts: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM donations WHERE donor_id = ?1 OR donee_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let clauses: i64 = self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM life_beneficiaries WHERE person_id = ?1)
                  + (SELECT COUNT(*) FROM life_contracts WHERE insured_id = ?1 OR co_insured_id = ?1)
                  + (SELECT COUNT(*) FROM death_cover_beneficiaries WHERE person_id = ?1)
                  + (SELECT COUNT(*) FROM death_covers WHERE insured_id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if clauses > 0 {
            return Err(Error::Invalid(format!(
                "{} figure dans une clause bénéficiaire d'assurance vie ou de prévoyance : retire-la de la clause, ou archive-la",
                p.name
            )));
        }
        if gifts > 0 {
            return Err(Error::Invalid(format!(
                "{} figure dans {gifts} donation(s) : archive-la plutôt que de la supprimer",
                p.name
            )));
        }
        if owned > 0 {
            return Err(Error::Invalid(format!(
                "{} est titulaire de {owned} compte(s) : retire-la d'abord des titulaires, ou archive-la",
                p.name
            )));
        }
        self.conn
            .execute("DELETE FROM persons WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The "Moi" person, default holder of new accounts.
    pub fn me(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM persons WHERE relation = 'moi' ORDER BY id LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(1))
    }

    /// Holders of all accounts.
    pub fn ownership(&self) -> Result<Ownership> {
        let mut owners: HashMap<i64, Vec<Owner>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT account_id, person_id, share_bp, right, reversion FROM account_owners ORDER BY account_id, share_bp DESC")?;
        let rows = stmt.query_map([], |r| {
            let right: String = r.get(3)?;
            Ok((
                r.get::<_, i64>(0)?,
                Owner {
                    person_id: r.get(1)?,
                    share_bp: r.get(2)?,
                    right: Right::parse(&right),
                },
                r.get::<_, bool>(4)?,
            ))
        })?;
        let mut reversion = std::collections::HashSet::new();
        for row in rows {
            let (account, owner, reverts) = row?;
            owners.entry(account).or_default().push(owner);
            if reverts {
                reversion.insert(account);
            }
        }
        let mut periods: HashMap<i64, Vec<(chrono::NaiveDate, Vec<Owner>)>> = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT account_id, until, person_id, share_bp, right FROM account_owner_periods
             ORDER BY account_id, until, share_bp DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let until: String = r.get(1)?;
            let right: String = r.get(4)?;
            Ok((
                r.get::<_, i64>(0)?,
                parse_date(1, &until)?,
                Owner {
                    person_id: r.get(2)?,
                    share_bp: r.get(3)?,
                    right: Right::parse(&right),
                },
            ))
        })?;
        for row in rows {
            let (account, until, owner) = row?;
            let list = periods.entry(account).or_default();
            match list.last_mut() {
                Some((u, o)) if *u == until => o.push(owner),
                _ => list.push((until, vec![owner])),
            }
        }
        Ok(Ownership {
            reversion,
            owners,
            default_person: self.me()?,
            periods,
        })
    }

    /// Earlier holders of an account, oldest first, each until a date (exclusive).
    pub fn owner_periods(&self, account_id: i64) -> Result<Vec<(chrono::NaiveDate, Vec<Owner>)>> {
        Ok(self
            .ownership()?
            .periods
            .remove(&account_id)
            .unwrap_or_default())
    }

    /// Replaces an account's holders from a date: the holders before it are kept
    /// for the history (net worth by person, before that date).
    pub fn set_account_owners_since(
        &self,
        account_id: i64,
        owners: &[Owner],
        since: chrono::NaiveDate,
    ) -> Result<Vec<Owner>> {
        let before = self.ownership()?;
        let previous = before.owners_at(account_id, since.pred_opt().unwrap_or(since));
        let tx = self.conn.unchecked_transaction()?;
        // a later change replaces the periods it covers
        tx.execute(
            "DELETE FROM account_owner_periods WHERE account_id = ?1 AND until >= ?2",
            params![account_id, since.to_string()],
        )?;
        if previous.as_slice() != owners {
            for o in &previous {
                tx.execute(
                    "INSERT INTO account_owner_periods (account_id, until, person_id, share_bp, right)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![account_id, since.to_string(), o.person_id, o.share_bp, o.right.as_str()],
                )?;
            }
        }
        tx.commit()?;
        self.set_account_owners(account_id, owners)
    }

    /// Forgets an earlier set of holders (the next one then applies further back).
    pub fn delete_owner_period(&self, account_id: i64, until: chrono::NaiveDate) -> Result<()> {
        self.conn.execute(
            "DELETE FROM account_owner_periods WHERE account_id = ?1 AND until = ?2",
            params![account_id, until.to_string()],
        )?;
        Ok(())
    }

    /// Usufruct reversion clause of a dismembered account (deed of gift or
    /// purchase): on a usufructuary's death, the others take their usufruct.
    pub fn usufruct_reversion(&self, account_id: i64) -> Result<bool> {
        Ok(self.ownership()?.reversion.contains(&account_id))
    }

    pub fn set_usufruct_reversion(&self, account_id: i64, reversion: bool) -> Result<()> {
        let owners = self.account_owners(account_id)?;
        let usufructuaries = owners.iter().filter(|o| o.right == Right::Usufruct).count();
        if reversion && usufructuaries < 2 {
            return Err(Error::Invalid(
                "la réversion d'usufruit suppose au moins deux usufruitiers (par exemple les deux parents)".into(),
            ));
        }
        self.conn.execute(
            "UPDATE account_owners SET reversion = ?2 WHERE account_id = ?1",
            params![account_id, reversion],
        )?;
        Ok(())
    }

    pub fn account_owners(&self, account_id: i64) -> Result<Vec<Owner>> {
        Ok(self.ownership()?.owners_of(account_id))
    }

    /// Replaces an account's holders. For a real-estate property, the
    /// record's ownership share follows the holders' total.
    pub fn set_account_owners(&self, account_id: i64, owners: &[Owner]) -> Result<Vec<Owner>> {
        validate_owners(owners)?;
        self.get_account(account_id)?;
        for o in owners {
            self.get_person(o.person_id)?;
        }
        let tx = self.conn.unchecked_transaction()?;
        write_owners(&tx, account_id, owners)?;
        tx.commit()?;
        self.account_owners(account_id)
    }

    // ------------------------------------------------------------ donations

    pub fn list_donations(&self) -> Result<Vec<Donation>> {
        let mut stmt = self
            .conn
            .prepare(&format!("{DONATION_SELECT} ORDER BY date DESC, id DESC"))?;
        let rows = stmt.query_map([], donation_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Creates (id = 0) or updates a donation.
    pub fn save_donation(&self, d: &Donation) -> Result<Donation> {
        d.validate()?;
        self.get_person(d.donor_id)?;
        self.get_person(d.donee_id)?;
        if let Some(a) = d.account_id {
            self.get_account(a)?;
        }
        let values = params![
            d.date.to_string(),
            d.donor_id,
            d.donee_id,
            d.kind.as_str(),
            d.kinship.as_str(),
            d.value_cents,
            d.right.as_str(),
            d.account_id,
            d.duties_paid_cents,
            d.note.trim(),
            d.outside_share,
            d.id
        ];
        let id = if d.id == 0 {
            self.conn.execute(
                "INSERT INTO donations (date, donor_id, donee_id, kind, kinship, value_cents, right, account_id,
                    duties_paid_cents, note, outside_share) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                &values[..11],
            )?;
            self.conn.last_insert_rowid()
        } else {
            let n = self.conn.execute(
                "UPDATE donations SET date = ?1, donor_id = ?2, donee_id = ?3, kind = ?4, kinship = ?5,
                    value_cents = ?6, right = ?7, account_id = ?8, duties_paid_cents = ?9, note = ?10,
                    outside_share = ?11 WHERE id = ?12",
                values,
            )?;
            if n == 0 {
                return Err(Error::NotFound);
            }
            d.id
        };
        self.conn
            .query_row(
                &format!("{DONATION_SELECT} WHERE id = ?1"),
                [id],
                donation_from_row,
            )
            .map_err(Into::into)
    }

    /// Value received, allowance and duties of each beneficiary of a donation to be recorded.
    pub fn plan_gift(&self, deed: &GiftDeed) -> Result<Vec<GiftLine>> {
        transmission::plan_gift(
            deed,
            &self.list_donations()?,
            &self.list_persons()?,
            self.couple_union()?,
        )
    }

    /// Records a donation to one or more beneficiaries (one row per
    /// beneficiary) and, if requested, updates the asset's holders.
    pub fn record_gift(&self, deed: &GiftDeed) -> Result<Vec<Donation>> {
        let lines = self.plan_gift(deed)?;
        let owners = match (deed.update_owners, deed.account_id) {
            (true, Some(account_id)) => {
                self.get_account(account_id)?;
                let donee_right = if deed.right == Right::BareOwnership {
                    Right::BareOwnership
                } else {
                    Right::FullOwnership
                };
                let mut owners: Vec<Owner> = Vec::new();
                if deed.right == Right::BareOwnership {
                    owners.push(Owner {
                        person_id: deed.donor_id,
                        share_bp: FULL_SHARE,
                        right: Right::Usufruct,
                    });
                }
                owners.extend(deed.donees.iter().map(|d| Owner {
                    person_id: d.person_id,
                    share_bp: d.share_bp,
                    right: donee_right,
                }));
                validate_owners(&owners)?;
                Some((account_id, owners))
            }
            _ => None,
        };
        if let Some(a) = deed.account_id {
            self.get_account(a)?;
        }
        let before = self.ownership()?;
        let tx = self.conn.unchecked_transaction()?;
        let mut ids = Vec::with_capacity(lines.len());
        for (line, share) in lines.iter().zip(&deed.donees) {
            tx.execute(
                "INSERT INTO donations (date, donor_id, donee_id, kind, kinship, value_cents, right, account_id,
                    duties_paid_cents, note, outside_share) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    deed.date.to_string(),
                    deed.donor_id,
                    line.donee_id,
                    deed.kind.as_str(),
                    line.kinship.as_str(),
                    line.value_cents,
                    deed.right.as_str(),
                    deed.account_id,
                    share.duties_paid_cents,
                    deed.note.trim(),
                    deed.outside_share
                ],
            )?;
            ids.push(tx.last_insert_rowid());
        }
        if let Some((account_id, owners)) = &owners {
            // the holders before the deed stay in the history
            let previous = before.owners_at(*account_id, deed.date.pred_opt().unwrap_or(deed.date));
            tx.execute(
                "DELETE FROM account_owner_periods WHERE account_id = ?1 AND until >= ?2",
                params![account_id, deed.date.to_string()],
            )?;
            for o in previous
                .iter()
                .filter(|_| previous.as_slice() != owners.as_slice())
            {
                tx.execute(
                    "INSERT INTO account_owner_periods (account_id, until, person_id, share_bp, right)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![account_id, deed.date.to_string(), o.person_id, o.share_bp, o.right.as_str()],
                )?;
            }
            write_owners(&tx, *account_id, owners)?;
        }
        tx.commit()?;
        Ok(self
            .list_donations()?
            .into_iter()
            .filter(|d| ids.contains(&d.id))
            .collect())
    }

    // ------------------------------------------------------------ bequests

    pub fn list_bequests(&self) -> Result<Vec<Bequest>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, testator_id, beneficiary_id, account_id, share_bp, amount_cents, note
             FROM bequests ORDER BY testator_id, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Bequest {
                id: r.get(0)?,
                testator_id: r.get(1)?,
                beneficiary_id: r.get(2)?,
                account_id: r.get(3)?,
                share_bp: r.get(4)?,
                amount_cents: r.get(5)?,
                note: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Creates (id = 0) or updates a bequest.
    pub fn save_bequest(&self, b: &Bequest) -> Result<Bequest> {
        b.validate()?;
        self.get_person(b.testator_id)?;
        self.get_person(b.beneficiary_id)?;
        if let Some(a) = b.account_id {
            self.get_account(a)?;
        }
        let amount = if b.account_id.is_some() {
            None
        } else {
            b.amount_cents
        };
        let values = params![
            b.testator_id,
            b.beneficiary_id,
            b.account_id,
            b.share_bp,
            amount,
            b.note.trim(),
            b.id
        ];
        let id = if b.id == 0 {
            self.conn.execute(
                "INSERT INTO bequests (testator_id, beneficiary_id, account_id, share_bp, amount_cents, note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                &values[..6],
            )?;
            self.conn.last_insert_rowid()
        } else {
            if self.conn.execute(
                "UPDATE bequests SET testator_id = ?1, beneficiary_id = ?2, account_id = ?3, share_bp = ?4,
                 amount_cents = ?5, note = ?6 WHERE id = ?7",
                values,
            )? == 0
            {
                return Err(Error::NotFound);
            }
            b.id
        };
        self.list_bequests()?
            .into_iter()
            .find(|x| x.id == id)
            .ok_or(Error::NotFound)
    }

    pub fn delete_bequest(&self, id: i64) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM bequests WHERE id = ?1", [id])?
            == 0
        {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    pub fn delete_donation(&self, id: i64) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM donations WHERE id = ?1", [id])?
            == 0
        {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Dashboard for a scope (people, asset types).
    pub fn dashboard(
        &self,
        scope: &Scope,
        today: chrono::NaiveDate,
    ) -> Result<crate::analytics::Dashboard> {
        Ok(crate::analytics::dashboard_scoped(
            &self.list_accounts()?,
            &self.all_valuations()?,
            &self.list_properties()?,
            &self.ownership()?,
            &self.list_persons()?,
            scope,
            today,
        ))
    }

    /// Share (0..1) of each account within a scope; 0 = outside the scope.
    pub fn owner_shares(&self, scope: &Scope) -> Result<HashMap<i64, f64>> {
        self.owner_shares_at(scope, chrono::Local::now().date_naive())
    }

    /// Who earns what, for the operations engine: household members, the
    /// employers on their payslips and the accounts each holds alone.
    ///
    /// On the joint accounts, it also knows who put in what, so that their
    /// expenses follow what each person pays (see [`crate::funding`]).
    pub fn attribution(&self, scope: &Scope) -> Result<crate::ledger::Attribution> {
        use crate::finance::categorize::normalize;
        use crate::funding::JointAccount;
        use crate::ledger::{Attribution, Earner, employer_key};
        let persons: Vec<Person> = self
            .list_persons()?
            .into_iter()
            .filter(|p| p.in_household && !p.archived)
            .collect();
        let mut employers: HashMap<i64, Vec<String>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT person_id, employer FROM payslips")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (p, e) = row?;
            let key = employer_key(&e);
            if !key.is_empty() {
                let list = employers.entry(p).or_default();
                if !list.contains(&key) {
                    list.push(key);
                }
            }
        }
        let people = persons
            .iter()
            .map(|p| Earner {
                person_id: p.id,
                // First name only: « Léa Martin » is written « LEA » in a transfer label.
                name: normalize(p.name.split_whitespace().next().unwrap_or_default()),
                employers: employers.remove(&p.id).unwrap_or_default(),
            })
            .collect();
        let ownership = self.ownership()?;
        let household: HashSet<i64> = persons.iter().map(|p| p.id).collect();
        let settings = self.joint_settings()?;
        let accounts = self.list_accounts()?;
        let everyone = self.list_persons()?;
        let today = chrono::Local::now().date_naive();
        let mut sole_owner = HashMap::new();
        let mut joint = HashMap::new();
        for a in &accounts {
            let mut owners: Vec<i64> = ownership
                .owners_of(a.id)
                .iter()
                .map(|o| o.person_id)
                .filter(|p| household.contains(p))
                .collect();
            // The « Compte commun » screen also says who funds it, even when
            // the holders of the account were never entered.
            if settings.account_id == Some(a.id) {
                for p in &settings.persons {
                    if household.contains(p) && !owners.contains(p) {
                        owners.push(*p);
                    }
                }
            }
            if let [only] = owners[..] {
                sole_owner.insert(a.id, only);
            } else if owners.len() >= 2 && a.kind == crate::model::AccountKind::CurrentAccount {
                let share = |of: &[i64]| ownership.share_of(a.id, of, &everyone, today);
                let outside: Vec<i64> = scope
                    .persons
                    .iter()
                    .copied()
                    .filter(|p| !owners.contains(p))
                    .collect();
                joint.insert(
                    a.id,
                    JointAccount {
                        owned: owners.iter().map(|p| share(&[*p])).collect(),
                        held: share(&owners),
                        outside: if outside.is_empty() {
                            0.0
                        } else {
                            share(&outside)
                        },
                        people: owners,
                        months: Default::default(),
                    },
                );
            }
        }
        let mut at = Attribution {
            people,
            scope: scope.persons.iter().copied().collect(),
            sole_owner,
            assigned: self
                .income_earners()?
                .into_iter()
                .filter(|x| household.contains(&x.person_id))
                .map(|x| ((x.account_id, x.key), x.person_id))
                .collect(),
            joint,
            joint_from: HashMap::new(),
        };
        if !at.joint.is_empty() {
            let rows = self.operation_rows_shared()?;
            let pieces =
                crate::ledger::categorize_pieces(&rows, &self.finance_profile()?.category_rules);
            let plans = self.joint_plans()?;
            crate::funding::fill(
                &mut at,
                &rows,
                &pieces,
                settings.account_id.map(|id| (id, plans.as_slice())),
            );
        }
        Ok(at)
    }

    /// Share of each account for income and spending, with who earns and funds
    /// what. Same as [`Self::owner_shares`] except the joint accounts, whose
    /// flows follow what each person puts in ([`crate::ledger::Attribution::weight`]
    /// gives the exact share of each transaction). Accounts outside the chosen
    /// asset types are absent.
    pub fn flows(&self, scope: &Scope) -> Result<(HashMap<i64, f64>, crate::ledger::Attribution)> {
        let at = self.attribution(scope)?;
        let mut weights = self.owner_shares(scope)?;
        for a in self.list_accounts()? {
            if !scope.includes_category(a.kind.category()) {
                weights.remove(&a.id);
            }
        }
        if !at.scope.is_empty() {
            let month = crate::recap::month_key(chrono::Local::now().date_naive());
            for (id, j) in &at.joint {
                if j.people.iter().any(|p| at.scope.contains(p))
                    && let Some(w) = weights.get_mut(id)
                {
                    // Never zero: a funder sees the account, even in a month
                    // when the others pay for everything.
                    *w = j.weight(&month, &at.scope).max(1e-9);
                }
            }
        }
        Ok((weights, at))
    }

    /// Earners chosen by hand.
    pub fn income_earners(&self) -> Result<Vec<crate::earners::Assigned>> {
        Ok(self
            .get_setting(crate::earners::SETTINGS_KEY)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    /// Says who earns the incomes that carry this label on this account
    /// (`None`: back to what Thunes finds by itself).
    pub fn set_income_earner(
        &self,
        account_id: i64,
        label: &str,
        person_id: Option<i64>,
    ) -> Result<()> {
        let key = crate::ledger::income_key(label);
        if key.is_empty() {
            return Err(Error::Invalid("libellé de revenu vide".into()));
        }
        self.get_account(account_id)?;
        let mut all = self.income_earners()?;
        all.retain(|x| !(x.account_id == account_id && x.key == key));
        if let Some(person_id) = person_id {
            self.get_person(person_id)?;
            all.push(crate::earners::Assigned {
                account_id,
                key,
                person_id,
            });
        }
        let json = serde_json::to_string(&all).map_err(|e| Error::Invalid(e.to_string()))?;
        self.set_setting(crate::earners::SETTINGS_KEY, &json)
    }

    pub fn owner_shares_at(
        &self,
        scope: &Scope,
        date: chrono::NaiveDate,
    ) -> Result<HashMap<i64, f64>> {
        Ok(self
            .ownership()?
            .weights_at(&self.list_accounts()?, &self.list_persons()?, scope, date))
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::model::{AccountKind, Category, NewAccount};

    fn np(name: &str, relation: Relation) -> NewPerson {
        NewPerson {
            name: name.into(),
            relation,
            birth_date: None,
            color: None,
            in_household: true,
            archived: false,
            death_date: None,
            parentage: Default::default(),
            disabled: false,
            sibling_exempt: false,
            family_side: None,
            parent_id: None,
        }
    }

    #[test]
    fn earlier_holders_stay_in_the_history() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let lea = s.create_person(&np("Léa", Relation::Spouse)).unwrap().id;
        let a = s
            .create_account(&NewAccount {
                name: "Livret".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        let d = |y| chrono::NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
        s.set_account_owners(a.id, &[Owner::full(me, FULL_SHARE)])
            .unwrap();
        // joint since 2023
        s.set_account_owners_since(
            a.id,
            &[Owner::full(me, 5_000), Owner::full(lea, 5_000)],
            d(2023),
        )
        .unwrap();
        let mine = Scope {
            persons: vec![me],
            categories: vec![],
        };
        assert_eq!(s.owner_shares_at(&mine, d(2022)).unwrap()[&a.id], 1.0);
        assert_eq!(s.owner_shares_at(&mine, d(2024)).unwrap()[&a.id], 0.5);
        let periods = s.owner_periods(a.id).unwrap();
        assert_eq!(periods, vec![(d(2023), vec![Owner::full(me, FULL_SHARE)])]);
        // the same holders again: nothing to keep
        s.set_account_owners_since(
            a.id,
            &[Owner::full(me, 5_000), Owner::full(lea, 5_000)],
            d(2025),
        )
        .unwrap();
        assert_eq!(s.owner_periods(a.id).unwrap().len(), 1);
        s.delete_owner_period(a.id, d(2023)).unwrap();
        assert_eq!(s.owner_shares_at(&mine, d(2022)).unwrap()[&a.id], 0.5);
    }

    #[test]
    fn extended_family_side_and_parent_link() {
        let s = Store::in_memory().unwrap();
        let sister = s.create_person(&np("Lise", Relation::Sibling)).unwrap();
        let nephew = s
            .create_person(&NewPerson {
                parent_id: Some(sister.id),
                family_side: Some(crate::people::FamilySide::Maternal), // meaningless here
                ..np("Tom", Relation::NephewNiece)
            })
            .unwrap();
        assert_eq!(nephew.parent_id, Some(sister.id));
        assert_eq!(nephew.family_side, None);
        let gran = s
            .create_person(&NewPerson {
                family_side: Some(crate::people::FamilySide::Paternal),
                ..np("Mamie", Relation::Grandparent)
            })
            .unwrap();
        assert_eq!(gran.family_side, Some(crate::people::FamilySide::Paternal));
        // a cousin's parent must be an uncle or aunt
        let err = s
            .create_person(&NewPerson {
                parent_id: Some(sister.id),
                ..np("Léo", Relation::Cousin)
            })
            .unwrap_err();
        assert!(err.to_string().contains("oncle ou tante"));
        // the link goes away with the parent
        s.delete_person(sister.id).unwrap();
        assert_eq!(s.get_person(nephew.id).unwrap().parent_id, None);
        let kin = transmission::kinship_matrix(&s.list_persons().unwrap());
        let me = s.me().unwrap();
        assert!(kin.contains(&(gran.id, me, Kinship::Grandchild)));
    }

    #[test]
    fn persons_crud_and_joint_account() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        assert_eq!(s.list_persons().unwrap()[0].name, "Moi");
        let lea = s.create_person(&np("Léa", Relation::Spouse)).unwrap();
        let tom = s.create_person(&np("Tom", Relation::Child)).unwrap();
        assert!(s.create_person(&np("Moi bis", Relation::Me)).is_err());

        let joint = s
            .create_account(&NewAccount {
                name: "Joint".into(),
                institution: String::new(),
                kind: AccountKind::CurrentAccount,
            })
            .unwrap();
        let savings = s
            .create_account(&NewAccount {
                name: "Livret Tom".into(),
                institution: String::new(),
                kind: AccountKind::LivretA,
            })
            .unwrap();
        // no holder recorded: mine
        assert_eq!(
            s.account_owners(joint.id).unwrap(),
            vec![Owner::full(me, FULL_SHARE)]
        );

        s.set_account_owners(
            joint.id,
            &[Owner::full(me, 5_000), Owner::full(lea.id, 5_000)],
        )
        .unwrap();
        s.set_account_owners(savings.id, &[Owner::full(tom.id, FULL_SHARE)])
            .unwrap();
        assert!(
            s.set_account_owners(savings.id, &[Owner::full(999, 1)])
                .is_err()
        );

        let w = s
            .owner_shares(&Scope {
                persons: vec![me],
                categories: vec![],
            })
            .unwrap();
        assert_eq!((w[&joint.id], w[&savings.id]), (0.5, 0.0));
        let w = s
            .owner_shares(&Scope {
                persons: vec![],
                categories: vec![Category::RegulatedSavings],
            })
            .unwrap();
        assert_eq!((w[&joint.id], w[&savings.id]), (0.0, 1.0));

        // a person who still holds an account cannot be deleted
        assert!(s.delete_person(tom.id).is_err());
        assert!(s.delete_person(me).is_err());
        s.set_account_owners(savings.id, &[Owner::full(me, FULL_SHARE)])
            .unwrap();
        s.delete_person(tom.id).unwrap();

        // donations: recorded, and they block deletion
        let gift = Donation {
            id: 0,
            date: chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
            donor_id: me,
            donee_id: lea.id,
            kind: DonationKind::ManualGift,
            kinship: Kinship::Spouse,
            value_cents: 10_000_00,
            right: Right::FullOwnership,
            account_id: Some(joint.id),
            duties_paid_cents: None,
            note: " anniversaire ".into(),
            outside_share: false,
        };
        let saved = s.save_donation(&gift).unwrap();
        assert_eq!(saved.note, "anniversaire");
        let updated = s
            .save_donation(&Donation {
                value_cents: 12_000_00,
                ..saved.clone()
            })
            .unwrap();
        assert_eq!((updated.id, updated.value_cents), (saved.id, 12_000_00));
        assert_eq!(s.list_donations().unwrap().len(), 1);
        s.set_account_owners(joint.id, &[Owner::full(me, FULL_SHARE)])
            .unwrap();
        assert!(s.delete_person(lea.id).is_err());
        s.delete_donation(saved.id).unwrap();
        s.delete_person(lea.id).unwrap();

        // "Moi" never leaves the household
        let mut upd = np("Robin", Relation::Child);
        upd.in_household = false;
        let me_p = s.update_person(me, &upd).unwrap();
        assert_eq!(
            (me_p.name.as_str(), me_p.relation, me_p.in_household),
            ("Robin", Relation::Me, true)
        );
    }

    #[test]
    fn migration_gives_everything_to_me_and_keeps_property_share() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &super::super::MIGRATIONS[..6] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 6).unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, name, kind) VALUES (1, 'PEA', 'pea'), (2, 'Appart', 'immobilier');
             INSERT INTO properties (account_id, property_type, usage, purchase_date, purchase_price_cents, share_pct)
                 VALUES (2, 'appartement', 'residence_principale', '2020-01-01', 20000000, 50);",
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        let o = s.ownership().unwrap();
        assert_eq!(o.owners[&1], vec![Owner::full(1, 10_000)]);
        assert_eq!(o.owners[&2], vec![Owner::full(1, 5_000)]);
    }

    #[test]
    fn house_received_in_bare_ownership_then_father_dies() {
        use crate::realestate::{Acquisition, Property, PropertyType, Usage};
        let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        let father = s
            .create_person(&NewPerson {
                birth_date: Some(d("1958-03-10")),
                in_household: false,
                ..np("Papa", Relation::Parent)
            })
            .unwrap();
        let brother = s
            .create_person(&NewPerson {
                in_household: false,
                ..np("Hugo", Relation::Sibling)
            })
            .unwrap();
        let house = s
            .create_property(
                "Maison de Papa",
                "",
                &Property {
                    account_id: 0,
                    property_type: PropertyType::House,
                    usage: Usage::OccupiedByRelative,
                    address: String::new(),
                    commune_code: String::new(),
                    commune_name: String::new(),
                    surface_m2: None,
                    purchase_date: d("2026-11-15"),
                    purchase_price_cents: 400_000_00,
                    notary_fees_cents: 9_000_00,
                    agency_fees_cents: 0,
                    works_cents: 0,
                    share_pct: 100.0,
                    loans: vec![],
                    acquisition: Acquisition::Donation,
                },
            )
            .unwrap();
        assert_eq!(house.acquisition, Acquisition::Donation);
        assert_eq!(
            s.get_property(house.account_id).unwrap().unwrap().usage,
            Usage::OccupiedByRelative
        );

        let share = |p: i64| transmission::GiftShare {
            person_id: p,
            share_bp: 5_000,
            kinship: None,
            duties_paid_cents: None,
        };
        let deed = GiftDeed {
            date: d("2026-11-15"),
            donor_id: father.id,
            kind: DonationKind::DonationPartage,
            right: Right::BareOwnership,
            full_value_cents: 400_000_00,
            account_id: Some(house.account_id),
            donees: vec![share(me), share(brother.id)],
            update_owners: true,
            outside_share: false,
            note: "Me Martin".into(),
        };
        let saved = s.record_gift(&deed).unwrap();
        assert_eq!(saved.len(), 2);
        assert!(
            saved
                .iter()
                .all(|g| g.value_cents == 120_000_00 && g.kinship == Kinship::DirectLine)
        );
        let owners = s.account_owners(house.account_id).unwrap();
        assert_eq!(owners.len(), 3);
        assert!(owners.contains(&Owner {
            person_id: father.id,
            share_bp: FULL_SHARE,
            right: Right::Usufruct
        }));
        assert_eq!(
            s.get_property(house.account_id).unwrap().unwrap().share_pct,
            100.0
        );

        let mine = Scope {
            persons: vec![me],
            categories: vec![],
        };
        let w = s.owner_shares_at(&mine, d("2026-12-04")).unwrap();
        assert!((w[&house.account_id] - 0.3).abs() < 1e-9);

        // sale in 2030 (Dad aged 72: nue-propriété 70%) at €460,000:
        // Robin gets 50% × 70% = €161,000, for an acquisition price of 50% × 60% × 400,000 = €120,000
        s.set_valuation(house.account_id, d("2030-01-01"), 460_000_00, "manual")
            .unwrap();
        let r = s
            .property_report(house.account_id, d("2030-01-01"))
            .unwrap();
        let mine_gain = r.owner_gains.iter().find(|g| g.person_id == me).unwrap();
        assert_eq!(mine_gain.gain.sale_price_cents, 161_000_00);
        // basis: 120,000 + actual costs 50% × 9,000 (no flat rate for a received asset)
        assert_eq!(mine_gain.gain.tax_basis_cents, 124_500_00);
        assert_eq!(mine_gain.gain.taxable_gain_cents, 36_500_00);
        assert!(mine_gain.gain.total_tax_cents > 0);
        assert_eq!(r.owner_gains.len(), 2);

        // Dad dies: Robin becomes full owner of his half
        let mut upd = np("Papa", Relation::Parent);
        upd.birth_date = Some(d("1958-03-10"));
        upd.in_household = false;
        upd.death_date = Some(d("2040-01-01"));
        s.update_person(father.id, &upd).unwrap();
        let w = s.owner_shares_at(&mine, d("2040-01-02")).unwrap();
        assert!((w[&house.account_id] - 0.5).abs() < 1e-9);
        // history: Robin's share rises to 35% on 10/03/2029 (aged 71), then 50% at the death (value €460,000 since 2030)
        let db = s.dashboard(&mine, d("2040-06-01")).unwrap();
        let at = |date: &str| {
            db.history
                .iter()
                .rev()
                .find(|h| h.date <= d(date))
                .unwrap()
                .total_cents
        };
        assert_eq!(at("2027-01-01"), 120_000_00);
        assert_eq!(at("2029-03-10"), 140_000_00);
        assert_eq!(at("2040-01-01"), 230_000_00); // 50% of €460,000

        upd.death_date = Some(d("1950-01-01"));
        assert!(s.update_person(father.id, &upd).is_err());
    }
}
