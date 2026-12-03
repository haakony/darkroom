//! The undo record of a people change: every touched face and person before and after,
//! restored as a whole so undo and redo do not depend on what grouping did meanwhile.

use super::PeopleChanged;
use super::store::refresh;
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct FaceRow {
    pub person: Option<u32>,
    pub state: String,
    pub not_person: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(crate) struct PersonRow {
    pub name: Option<String>,
    pub cover: Option<u32>,
    pub created: i64,
}

/// Faces: `[id, photo, before, after]`; people: `[id, before, after]`, `None` = no row.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct PeopleOp {
    pub faces: Vec<(u32, u32, FaceRow, FaceRow)>,
    pub people: Vec<(u32, Option<PersonRow>, Option<PersonRow>)>,
}

pub(crate) fn read_face(tx: &Transaction, id: u32) -> Result<Option<(u32, FaceRow)>> {
    Ok(tx
        .query_row(
            "SELECT photo_id, person_id, state, not_person FROM faces WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    FaceRow {
                        person: r.get(1)?,
                        state: r.get(2)?,
                        not_person: r.get(3)?,
                    },
                ))
            },
        )
        .optional()?)
}

pub(crate) fn read_person(tx: &Transaction, id: u32) -> Result<Option<PersonRow>> {
    Ok(tx
        .query_row(
            "SELECT name, cover_face, created FROM people WHERE id = ?1",
            [id],
            |r| {
                Ok(PersonRow {
                    name: r.get(0)?,
                    cover: r.get(1)?,
                    created: r.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Records the faces and people a change touches, reading each one's state when first seen.
#[derive(Default)]
pub(crate) struct Touch {
    faces: BTreeMap<u32, (u32, FaceRow)>,
    people: BTreeMap<u32, Option<PersonRow>>,
}

impl Touch {
    /// Notes a face and its current person; false when there is no such face.
    pub fn face(&mut self, tx: &Transaction, id: u32) -> Result<bool> {
        if self.faces.contains_key(&id) {
            return Ok(true);
        }
        let Some((photo, row)) = read_face(tx, id)? else {
            return Ok(false);
        };
        if let Some(p) = row.person {
            self.person(tx, p)?;
        }
        self.faces.insert(id, (photo, row));
        Ok(true)
    }

    /// Notes a person this change made, so undo removes it.
    pub fn created(&mut self, id: u32) {
        self.people.insert(id, None);
    }

    pub fn person(&mut self, tx: &Transaction, id: u32) -> Result<()> {
        if let std::collections::btree_map::Entry::Vacant(e) = self.people.entry(id) {
            e.insert(read_person(tx, id)?);
        }
        Ok(())
    }

    /// Tidies the touched people, then logs the change; returns what it touched.
    pub fn finish(self, tx: &Transaction, person: Option<u32>) -> Result<PeopleChanged> {
        refresh(tx, &self.people.keys().copied().collect())?;
        let mut op = PeopleOp::default();
        for (id, (photo, before)) in self.faces {
            let after = read_face(tx, id)?.map_or(before.clone(), |a| a.1);
            op.faces.push((id, photo, before, after));
        }
        for (id, before) in self.people {
            op.people.push((id, before, read_person(tx, id)?));
        }
        crate::history::log(tx, "people", &serde_json::to_string(&op)?)?;
        Ok(changed(&op, person, BTreeSet::new()))
    }
}

fn changed(op: &PeopleOp, person: Option<u32>, mut people: BTreeSet<u32>) -> PeopleChanged {
    people.extend(op.people.iter().map(|p| p.0));
    let photos: BTreeSet<u32> = op.faces.iter().map(|f| f.1).collect();
    PeopleChanged {
        person,
        people: people.into_iter().collect(),
        photos: photos.into_iter().collect(),
    }
}

/// Puts back one side of a logged change: before for undo, after for redo.
pub(crate) fn apply(tx: &Transaction, payload: &str, undo: bool) -> Result<PeopleChanged> {
    let op: PeopleOp = serde_json::from_str(payload)?;
    let pick = |b: &(u32, Option<PersonRow>, Option<PersonRow>)| match undo {
        true => b.1.clone(),
        false => b.2.clone(),
    };
    // Faces may sit in groups made since; those groups need their sums redone too.
    let mut also = BTreeSet::new();
    for (id, ..) in &op.faces {
        if let Some((_, now)) = read_face(tx, *id)? {
            also.extend(now.person);
        }
    }
    for (id, ..) in &op.people {
        tx.execute("UPDATE people SET name = NULL WHERE id = ?1", [id])?;
    }
    for p in &op.people {
        let Some(row) = pick(p) else { continue };
        let taken = match &row.name {
            Some(n) => tx
                .query_row(
                    "SELECT 1 FROM people WHERE name = ?1 COLLATE NOCASE AND id != ?2",
                    params![n, p.0],
                    |_| Ok(()),
                )
                .optional()?
                .is_some(),
            None => false,
        };
        tx.execute(
            "INSERT INTO people (id, name, cover_face, created) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET name = ?2, cover_face = ?3",
            params![p.0, row.name.filter(|_| !taken), row.cover, row.created],
        )?;
    }
    for (id, _, before, after) in &op.faces {
        let to = if undo { before } else { after };
        tx.execute(
            "UPDATE faces SET person_id = ?2, state = ?3, not_person = ?4 WHERE id = ?1",
            params![id, to.person, to.state, to.not_person],
        )?;
    }
    let mut keep = BTreeSet::new();
    for p in &op.people {
        match pick(p) {
            Some(_) => keep.insert(p.0),
            None => tx.execute("DELETE FROM people WHERE id = ?1", [p.0])? > 0,
        };
    }
    also.retain(|id| !op.people.iter().any(|p| p.0 == *id));
    refresh(tx, &keep.iter().chain(&also).copied().collect())?;
    Ok(changed(&op, None, also))
}
