//! Stockage des personnes et des titulaires de comptes.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, Row, params};

use super::{Store, parse_date};
use crate::error::{Error, Result};
use crate::people::{FULL_SHARE, NewPerson, Owner, Ownership, Person, Relation, Scope, validate_owners};

const PERSON_SELECT: &str = "SELECT id, name, relation, birth_date, color, in_household, archived FROM persons";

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
    })
}

fn clean(new: &NewPerson) -> Result<(String, Option<String>)> {
    let name = new.name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("le prénom est obligatoire".into()));
    }
    let color = new.color.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if let Some(c) = color {
        let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
        if !ok {
            return Err(Error::Invalid("couleur invalide (format #rrggbb attendu)".into()));
        }
    }
    Ok((name.to_string(), color.map(str::to_string)))
}

impl Store {
    /// Personnes, « Moi » d'abord, puis le foyer, puis les autres.
    pub fn list_persons(&self) -> Result<Vec<Person>> {
        let mut stmt = self.conn.prepare(&format!(
            "{PERSON_SELECT} ORDER BY archived, relation <> 'moi', in_household DESC, sort_order, id"
        ))?;
        let rows = stmt.query_map([], person_from_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_person(&self, id: i64) -> Result<Person> {
        self.conn
            .query_row(&format!("{PERSON_SELECT} WHERE id = ?1"), [id], person_from_row)
            .optional()?
            .ok_or(Error::NotFound)
    }

    pub fn create_person(&self, new: &NewPerson) -> Result<Person> {
        let (name, color) = clean(new)?;
        if new.relation == Relation::Moi {
            return Err(Error::Invalid("il ne peut y avoir qu'un « Moi »".into()));
        }
        self.conn.execute(
            "INSERT INTO persons (name, relation, birth_date, color, in_household, archived, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM persons))",
            params![
                name,
                new.relation.as_str(),
                new.birth_date.map(|d| d.to_string()),
                color,
                new.in_household,
                new.archived
            ],
        )?;
        self.get_person(self.conn.last_insert_rowid())
    }

    pub fn update_person(&self, id: i64, new: &NewPerson) -> Result<Person> {
        let (name, color) = clean(new)?;
        let current = self.get_person(id)?;
        // « Moi » reste « Moi », dans le foyer et actif.
        let is_me = current.relation == Relation::Moi;
        if !is_me && new.relation == Relation::Moi {
            return Err(Error::Invalid("il ne peut y avoir qu'un « Moi »".into()));
        }
        self.conn.execute(
            "UPDATE persons SET name = ?2, relation = ?3, birth_date = ?4, color = ?5,
                in_household = ?6, archived = ?7 WHERE id = ?1",
            params![
                id,
                name,
                if is_me { Relation::Moi } else { new.relation }.as_str(),
                new.birth_date.map(|d| d.to_string()),
                color,
                is_me || new.in_household,
                !is_me && new.archived
            ],
        )?;
        self.get_person(id)
    }

    /// Supprime une personne qui ne détient plus rien.
    pub fn delete_person(&self, id: i64) -> Result<()> {
        let p = self.get_person(id)?;
        if p.relation == Relation::Moi {
            return Err(Error::Invalid("« Moi » ne peut pas être supprimé".into()));
        }
        let owned: i64 =
            self.conn.query_row("SELECT COUNT(*) FROM account_owners WHERE person_id = ?1", [id], |r| r.get(0))?;
        if owned > 0 {
            return Err(Error::Invalid(format!(
                "{} est titulaire de {owned} compte(s) : retire-la d'abord des titulaires, ou archive-la",
                p.name
            )));
        }
        self.conn.execute("DELETE FROM persons WHERE id = ?1", [id])?;
        Ok(())
    }

    /// La personne « Moi », titulaire par défaut des nouveaux comptes.
    pub fn me(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT id FROM persons WHERE relation = 'moi' ORDER BY id LIMIT 1", [], |r| r.get(0))
            .optional()?
            .unwrap_or(1))
    }

    /// Titulaires de tous les comptes.
    pub fn ownership(&self) -> Result<Ownership> {
        let mut owners: HashMap<i64, Vec<Owner>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT account_id, person_id, share_bp FROM account_owners ORDER BY account_id, share_bp DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, Owner { person_id: r.get(1)?, share_bp: r.get(2)? }))
        })?;
        for row in rows {
            let (account, owner) = row?;
            owners.entry(account).or_default().push(owner);
        }
        Ok(Ownership { owners, default_person: self.me()? })
    }

    pub fn account_owners(&self, account_id: i64) -> Result<Vec<Owner>> {
        Ok(self.ownership()?.owners_of(account_id))
    }

    /// Remplace les titulaires d'un compte. Pour un bien immobilier, la
    /// quote-part de la fiche suit le total des titulaires.
    pub fn set_account_owners(&self, account_id: i64, owners: &[Owner]) -> Result<Vec<Owner>> {
        validate_owners(owners)?;
        self.get_account(account_id)?;
        for o in owners {
            self.get_person(o.person_id)?;
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM account_owners WHERE account_id = ?1", [account_id])?;
        for o in owners {
            tx.execute(
                "INSERT INTO account_owners (account_id, person_id, share_bp) VALUES (?1, ?2, ?3)",
                params![account_id, o.person_id, o.share_bp],
            )?;
        }
        let total: u32 = owners.iter().map(|o| o.share_bp).sum();
        tx.execute(
            "UPDATE properties SET share_pct = ?2 WHERE account_id = ?1",
            params![account_id, f64::from(total) * 100.0 / f64::from(FULL_SHARE)],
        )?;
        tx.commit()?;
        self.account_owners(account_id)
    }

    /// Quote-part (0..1) de chaque compte dans un périmètre ; 0 = hors périmètre.
    pub fn owner_shares(&self, scope: &Scope) -> Result<HashMap<i64, f64>> {
        Ok(self.ownership()?.weights(&self.list_accounts()?, &self.list_persons()?, scope))
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::model::{AccountKind, Category, NewAccount};

    fn np(name: &str, relation: Relation) -> NewPerson {
        NewPerson { name: name.into(), relation, birth_date: None, color: None, in_household: true, archived: false }
    }

    #[test]
    fn persons_crud_and_joint_account() {
        let s = Store::in_memory().unwrap();
        let me = s.me().unwrap();
        assert_eq!(s.list_persons().unwrap()[0].name, "Moi");
        let lea = s.create_person(&np("Léa", Relation::Conjoint)).unwrap();
        let tom = s.create_person(&np("Tom", Relation::Enfant)).unwrap();
        assert!(s.create_person(&np("Moi bis", Relation::Moi)).is_err());

        let joint = s
            .create_account(&NewAccount { name: "Joint".into(), institution: String::new(), kind: AccountKind::CompteCourant })
            .unwrap();
        let livret = s
            .create_account(&NewAccount { name: "Livret Tom".into(), institution: String::new(), kind: AccountKind::LivretA })
            .unwrap();
        // sans titulaire enregistré : à moi
        assert_eq!(s.account_owners(joint.id).unwrap(), vec![Owner { person_id: me, share_bp: FULL_SHARE }]);

        s.set_account_owners(
            joint.id,
            &[Owner { person_id: me, share_bp: 5_000 }, Owner { person_id: lea.id, share_bp: 5_000 }],
        )
        .unwrap();
        s.set_account_owners(livret.id, &[Owner { person_id: tom.id, share_bp: FULL_SHARE }]).unwrap();
        assert!(s.set_account_owners(livret.id, &[Owner { person_id: 999, share_bp: 1 }]).is_err());

        let w = s.owner_shares(&Scope { persons: vec![me], categories: vec![] }).unwrap();
        assert_eq!((w[&joint.id], w[&livret.id]), (0.5, 0.0));
        let w = s.owner_shares(&Scope { persons: vec![], categories: vec![Category::EpargneReglementee] }).unwrap();
        assert_eq!((w[&joint.id], w[&livret.id]), (0.0, 1.0));

        // on ne supprime pas une personne qui détient encore un compte
        assert!(s.delete_person(tom.id).is_err());
        assert!(s.delete_person(me).is_err());
        s.set_account_owners(livret.id, &[Owner { person_id: me, share_bp: FULL_SHARE }]).unwrap();
        s.delete_person(tom.id).unwrap();

        // « Moi » ne sort jamais du foyer
        let mut upd = np("Robin", Relation::Enfant);
        upd.in_household = false;
        let me_p = s.update_person(me, &upd).unwrap();
        assert_eq!((me_p.name.as_str(), me_p.relation, me_p.in_household), ("Robin", Relation::Moi, true));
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
        assert_eq!(o.owners[&1], vec![Owner { person_id: 1, share_bp: 10_000 }]);
        assert_eq!(o.owners[&2], vec![Owner { person_id: 1, share_bp: 5_000 }]);
    }
}
