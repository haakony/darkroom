//! What the user does in the People view: name faces or a group, rename, merge, move
//! faces and reject them. Each is one undoable step (history kind "people").

use super::undo::{Touch, read_person};
use crate::Catalog;
use crate::org::{invalid, not_found};
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    /// Not a face at all: hidden for good, also from later scans of the same file.
    NotFace,
    /// A face, but not of the person it was in: back to grouping, never into that person.
    NotPerson,
}

/// What a people change touched, so open views can refetch just that.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct PeopleChanged {
    /// The person the request ended with (named, merged into, moved to).
    pub person: Option<u32>,
    /// People created, changed or removed.
    pub people: Vec<u32>,
    /// Photos whose faces changed person.
    pub photos: Vec<u32>,
}

const MAX_NAME: usize = 200;

fn clean_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME {
        return Err(invalid(format!("a name needs 1 to {MAX_NAME} characters")));
    }
    Ok(n.to_owned())
}

fn named(tx: &Transaction, name: &str) -> Result<Option<u32>> {
    Ok(tx
        .query_row(
            "SELECT id FROM people WHERE name = ?1 COLLATE NOCASE",
            [name],
            |r| r.get(0),
        )
        .optional()?)
}

fn faces_of(tx: &Transaction, person: u32) -> Result<Vec<u32>> {
    let mut stmt = tx.prepare("SELECT id FROM faces WHERE person_id = ?1")?;
    Ok(stmt
        .query_map([person], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn set_face(tx: &Transaction, face: u32, person: Option<u32>, state: &str) -> Result<()> {
    let not_person: Option<u32> = None;
    tx.execute(
        "UPDATE faces SET person_id = ?2, state = ?3, not_person = ?4 WHERE id = ?1",
        params![face, person, state, not_person],
    )?;
    Ok(())
}

/// Moves every face of `from` into `into`; confirmed when `confirm`, else as they were.
fn move_all(tx: &Transaction, t: &mut Touch, from: u32, into: u32, confirm: bool) -> Result<()> {
    t.person(tx, into)?;
    for f in faces_of(tx, from)? {
        t.face(tx, f)?;
    }
    let state = if confirm { "'confirmed'" } else { "state" };
    tx.execute(
        &format!("UPDATE faces SET person_id = ?2, state = {state} WHERE person_id = ?1"),
        params![from, into],
    )?;
    Ok(())
}

fn exists(tx: &Transaction, person: u32) -> Result<()> {
    match read_person(tx, person)? {
        Some(_) => Ok(()),
        None => Err(not_found("person", person)),
    }
}

impl Catalog {
    /// Runs one people change in a transaction and logs it for undo.
    fn people_change(
        &mut self,
        f: impl FnOnce(&Transaction, &mut Touch) -> Result<Option<u32>>,
    ) -> Result<PeopleChanged> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut t = Touch::default();
        let person = f(&tx, &mut t)?;
        let changed = t.finish(&tx, person)?;
        tx.commit()?;
        self.index.people.reload(&self.conn, &changed.people)?;
        Ok(changed)
    }

    /// Gives `faces` to the person called `name`, made when there is none (`POST /api/people`).
    pub fn name_faces(&mut self, name: &str, faces: &[u32]) -> Result<PeopleChanged> {
        let name = clean_name(name)?;
        if faces.is_empty() {
            return Err(invalid("name at least one face"));
        }
        self.people_change(|tx, t| {
            for &f in faces {
                if !t.face(tx, f)? {
                    return Err(not_found("face", f));
                }
            }
            let person = match named(tx, &name)? {
                Some(p) => p,
                None => {
                    tx.execute(
                        "INSERT INTO people (name, created) VALUES (?1, ?2)",
                        params![name, crate::now()],
                    )?;
                    let id = tx.last_insert_rowid() as u32;
                    t.created(id);
                    id
                }
            };
            t.person(tx, person)?;
            for &f in faces {
                set_face(tx, f, Some(person), "confirmed")?;
            }
            Ok(Some(person))
        })
    }

    /// Names a group or renames a person; a name already in use merges into that person.
    /// Naming confirms the faces.
    pub fn rename_person(&mut self, id: u32, name: &str) -> Result<PeopleChanged> {
        let name = clean_name(name)?;
        self.people_change(|tx, t| {
            exists(tx, id)?;
            t.person(tx, id)?;
            if let Some(other) = named(tx, &name)?.filter(|&o| o != id) {
                move_all(tx, t, id, other, true)?;
                return Ok(Some(other));
            }
            for f in faces_of(tx, id)? {
                t.face(tx, f)?;
            }
            tx.execute(
                "UPDATE people SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?;
            tx.execute(
                "UPDATE faces SET state = 'confirmed' WHERE person_id = ?1 AND state = 'auto'",
                [id],
            )?;
            Ok(Some(id))
        })
    }

    /// Moves all of `id`'s faces into `into` and removes `id`. If only `id` had a name,
    /// `into` takes it; faces end up confirmed when the result is named.
    pub fn merge_people(&mut self, id: u32, into: u32) -> Result<PeopleChanged> {
        if id == into {
            return Err(invalid("cannot merge a person into itself"));
        }
        self.people_change(|tx, t| {
            exists(tx, id)?;
            exists(tx, into)?;
            t.person(tx, id)?;
            t.person(tx, into)?;
            let name_of = |p: u32| read_person(tx, p).map(|r| r.and_then(|r| r.name));
            let (from_name, into_name) = (name_of(id)?, name_of(into)?);
            if into_name.is_none() && from_name.is_some() {
                tx.execute("UPDATE people SET name = NULL WHERE id = ?1", [id])?;
                tx.execute(
                    "UPDATE people SET name = ?2 WHERE id = ?1",
                    params![into, from_name],
                )?;
            }
            let confirm = into_name.is_some() || from_name.is_some();
            if confirm {
                for f in faces_of(tx, into)? {
                    t.face(tx, f)?;
                }
                tx.execute(
                    "UPDATE faces SET state = 'confirmed' WHERE person_id = ?1 AND state = 'auto'",
                    [into],
                )?;
            }
            move_all(tx, t, id, into, confirm)?;
            Ok(Some(into))
        })
    }

    /// Puts faces in `person` as the user's choice (`POST /api/faces/move`).
    pub fn move_faces(&mut self, faces: &[u32], person: u32) -> Result<PeopleChanged> {
        self.people_change(|tx, t| {
            exists(tx, person)?;
            t.person(tx, person)?;
            for &f in faces {
                if !t.face(tx, f)? {
                    return Err(not_found("face", f));
                }
                set_face(tx, f, Some(person), "confirmed")?;
            }
            Ok(Some(person))
        })
    }

    /// Takes faces out of their person: for good (not a face) or back to grouping.
    pub fn reject_faces(&mut self, faces: &[u32], reason: RejectReason) -> Result<PeopleChanged> {
        self.people_change(|tx, t| {
            for &f in faces {
                if !t.face(tx, f)? {
                    return Err(not_found("face", f));
                }
                match reason {
                    RejectReason::NotFace => set_face(tx, f, None, "rejected")?,
                    RejectReason::NotPerson => {
                        tx.execute(
                            "UPDATE faces SET not_person = COALESCE(person_id, not_person),
                                 person_id = NULL, state = 'auto' WHERE id = ?1",
                            [f],
                        )?;
                    }
                }
            }
            Ok(None)
        })
    }
}
