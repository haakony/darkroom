use crate::albums::{Album, AlbumKind, parse_spec};
use crate::index::PhotoIndex;
use crate::org::{invalid, not_found};
use crate::view::Filter;
use crate::{Catalog, history, now};
use anyhow::Result;
use rusqlite::{Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Serialize)]
pub struct AlbumOut {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub kind: AlbumKind,
    pub count: u32,
    pub spec: Option<Value>,
}

/// Photos with their new album position, `None` = removed.
pub(crate) type Positions = Vec<(u32, Option<f64>)>;

/// Photo ids with the manual albums holding them, after a change.
pub type AlbumsChanged = Vec<(u32, Vec<u32>)>;

#[derive(Serialize, Deserialize)]
struct AlbumOp {
    album: u32,
    /// Photo, position before, position after (`None` = not in the album).
    photos: Vec<(u32, Option<f64>, Option<f64>)>,
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(invalid("album name is empty"));
    }
    Ok(n.to_owned())
}

fn check_spec(spec: &Value) -> Result<()> {
    serde_json::from_value::<Filter>(spec.clone())
        .map(|_| ())
        .map_err(|e| invalid(format!("smart album spec is not a filter: {e}")))
}

impl Catalog {
    fn album(&self, id: u32) -> Result<&Album> {
        self.index
            .albums
            .albums
            .get(&id)
            .ok_or_else(|| not_found("album", id))
    }

    /// `parent` must be a set, and not `id` or below it.
    fn check_parent(&self, id: Option<u32>, parent: Option<u32>) -> Result<()> {
        let Some(p) = parent else { return Ok(()) };
        if self.album(p)?.kind != AlbumKind::Set {
            return Err(invalid("albums can only go inside a set"));
        }
        if id.is_some_and(|id| self.index.albums.subtree(id).contains(&p)) {
            return Err(invalid("a set cannot move inside itself"));
        }
        Ok(())
    }

    /// Every album with its photo count (live for smart albums and sets), ordered by name.
    pub fn albums(&self) -> Vec<AlbumOut> {
        let a = &self.index.albums;
        let mut out: Vec<AlbumOut> = a
            .albums
            .iter()
            .map(|(&id, al)| AlbumOut {
                id,
                parent: al.parent,
                name: al.name.clone(),
                kind: al.kind,
                count: a.count(&self.index, id) as u32,
                spec: al.spec.clone(),
            })
            .collect();
        out.sort_by(|x, y| crate::index::natural_cmp(&x.name, &y.name).then(x.id.cmp(&y.id)));
        out
    }

    pub fn create_album(
        &mut self,
        name: &str,
        kind: AlbumKind,
        parent: Option<u32>,
        spec: Option<Value>,
    ) -> Result<u32> {
        let name = check_name(name)?;
        self.check_parent(None, parent)?;
        let spec = match (kind, spec) {
            (AlbumKind::Smart, s) => Some(s.unwrap_or_else(|| serde_json::json!({}))),
            (_, Some(_)) => return Err(invalid("only smart albums have a spec")),
            (_, None) => None,
        };
        if let Some(s) = &spec {
            check_spec(s)?;
        }
        let created = now();
        self.conn.execute(
            "INSERT INTO albums (parent_id, name, kind, spec, created) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                parent,
                name,
                kind.as_str(),
                spec.as_ref().map(Value::to_string),
                created
            ],
        )?;
        let id = self.conn.last_insert_rowid() as u32;
        let album = Album {
            parent,
            name,
            kind,
            filter: parse_spec(spec.as_ref()),
            spec,
            created,
        };
        self.index.albums.albums.insert(id, album);
        Ok(id)
    }

    /// Renames, moves (`Some(None)` = top level) or changes a smart album's spec.
    pub fn edit_album(
        &mut self,
        id: u32,
        name: Option<&str>,
        parent: Option<Option<u32>>,
        spec: Option<Value>,
    ) -> Result<()> {
        let mut a = self.album(id)?.clone();
        if let Some(n) = name {
            a.name = check_name(n)?;
        }
        if let Some(p) = parent {
            self.check_parent(Some(id), p)?;
            a.parent = p;
        }
        if let Some(s) = spec {
            if a.kind != AlbumKind::Smart {
                return Err(invalid("only smart albums have a spec"));
            }
            check_spec(&s)?;
            a.filter = parse_spec(Some(&s));
            a.spec = Some(s);
        }
        self.conn.execute(
            "UPDATE albums SET name = ?2, parent_id = ?3, spec = ?4 WHERE id = ?1",
            params![id, a.name, a.parent, a.spec.as_ref().map(Value::to_string)],
        )?;
        self.index.albums.albums.insert(id, a);
        Ok(())
    }

    /// Deletes an album; a set goes with every album inside it. Photos stay.
    pub fn delete_album(&mut self, id: u32) -> Result<()> {
        self.album(id)?;
        let gone = self.index.albums.subtree(id);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for a in gone.iter().rev() {
            tx.execute("DELETE FROM album_photos WHERE album_id = ?1", [a])?;
            tx.execute("DELETE FROM albums WHERE id = ?1", [a])?;
        }
        tx.commit()?;
        for a in &gone {
            self.index.albums.albums.remove(a);
            self.index.albums.members.remove(a);
        }
        Ok(())
    }

    /// Adds and removes photos of a manual album as one undoable step. With `before`,
    /// added photos (members or not) go just before that member, in the order given.
    pub fn album_photos(
        &mut self,
        album: u32,
        add: &[u32],
        remove: &[u32],
        before: Option<u32>,
    ) -> Result<AlbumsChanged> {
        if self.album(album)?.kind != AlbumKind::Manual {
            return Err(invalid("photos can only be added to manual albums"));
        }
        let ix = &self.index;
        let mut order: Vec<(u32, f64)> = ix.albums.members.get(&album).map_or(vec![], |l| {
            l.iter().map(|&(p, r)| (ix.ids[r as usize], p)).collect()
        });
        let was: HashMap<u32, f64> = order.iter().copied().collect();
        let gone: HashSet<u32> = remove.iter().copied().collect();
        let mut seen = HashSet::new();
        let mut adds: Vec<u32> = ix
            .rows_of(add)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| Some(id) != before && !gone.contains(&id) && seen.insert(id))
            .collect();
        if let Some(b) = before.filter(|b| !was.contains_key(b) || gone.contains(b)) {
            return Err(invalid(format!("photo {b} is not in the album")));
        }
        if before.is_none() {
            adds.retain(|id| !was.contains_key(id));
        }
        let moving: HashSet<u32> = adds.iter().copied().collect();
        order.retain(|(id, _)| !gone.contains(id) && !moving.contains(id));
        let at = before.map_or(order.len(), |b| {
            order.iter().position(|o| o.0 == b).unwrap()
        });
        let lo = match at {
            0 => order.first().map_or(0.0, |o| o.1 - 1.0),
            _ => order[at - 1].1,
        };
        let hi = order.get(at).map_or(lo + adds.len() as f64 + 1.0, |o| o.1);
        let step = (hi - lo) / (adds.len() as f64 + 1.0);
        let placed = adds
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, lo + step * (i as f64 + 1.0)));
        order.splice(at..at, placed);
        if step < 1e-6 {
            for (i, o) in order.iter_mut().enumerate() {
                o.1 = i as f64 + 1.0;
            }
        }
        let mut photos: Vec<(u32, Option<f64>, Option<f64>)> = order
            .iter()
            .filter(|(id, p)| was.get(id) != Some(p))
            .map(|&(id, p)| (id, was.get(&id).copied(), Some(p)))
            .collect();
        photos.extend(
            gone.iter()
                .filter_map(|&id| Some((id, Some(*was.get(&id)?), None))),
        );
        let list: Vec<(u32, Option<f64>)> = photos.iter().map(|p| (p.0, p.2)).collect();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        write(&tx, album, &list)?;
        if !photos.is_empty() {
            let op = serde_json::to_string(&AlbumOp { album, photos })?;
            history::log(&tx, "album", &op)?;
        }
        tx.commit()?;
        self.apply_positions(album, &list);
        let mut ids: Vec<u32> = add.iter().chain(remove).copied().collect();
        ids.sort_unstable();
        ids.dedup();
        ids.retain(|id| self.index.row_of.contains_key(id));
        self.albums_of(&ids)
    }
}

/// The positions to write for undoing (`undo`) or redoing a logged album change.
pub(crate) fn plan(ix: &PhotoIndex, payload: &str, undo: bool) -> Result<(u32, Positions)> {
    let op: AlbumOp = serde_json::from_str(payload)?;
    if !ix.albums.albums.contains_key(&op.album) {
        return Ok((op.album, vec![]));
    }
    let list = op
        .photos
        .into_iter()
        .filter(|p| ix.row_of.contains_key(&p.0))
        .map(|(id, b, a)| (id, if undo { b } else { a }))
        .collect();
    Ok((op.album, list))
}

pub(crate) fn write(tx: &Transaction, album: u32, list: &[(u32, Option<f64>)]) -> Result<()> {
    let mut put = tx.prepare_cached(
        "INSERT INTO album_photos (album_id, photo_id, position) VALUES (?1, ?2, ?3)
         ON CONFLICT (album_id, photo_id) DO UPDATE SET position = excluded.position",
    )?;
    let mut del =
        tx.prepare_cached("DELETE FROM album_photos WHERE album_id = ?1 AND photo_id = ?2")?;
    for &(id, p) in list {
        match p {
            Some(p) => put.execute(params![album, id, p])?,
            None => del.execute(params![album, id])?,
        };
    }
    Ok(())
}
