//! The catalog side of sidecar sync: a photo's marks and keywords as XMP fields,
//! and merged fields written back, straight through the shared catalog tables.

use anyhow::Result;
use nr_catalog::Catalog;
use nr_catalog::index::{Flag, Marks};
use nr_xmp::{Fields, label_name, label_number};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeSet, HashMap};

/// The keyword tree, loaded once per batch and reloaded when an id is unknown.
#[derive(Default)]
pub struct Keywords {
    by_id: HashMap<u32, (Option<u32>, String)>,
}

impl Keywords {
    pub fn load(conn: &Connection) -> Result<Keywords> {
        let mut stmt = conn.prepare("SELECT id, parent_id, name FROM keywords")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        Ok(Keywords {
            by_id: rows.collect::<rusqlite::Result<_>>()?,
        })
    }

    fn path(&self, mut id: u32) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for _ in 0..64 {
            let (parent, name) = self.by_id.get(&id)?;
            out.push(name.clone());
            match parent {
                Some(p) => id = *p,
                None => {
                    out.reverse();
                    return Some(out);
                }
            }
        }
        None
    }

    /// The keyword at `path`, creating missing levels.
    fn ensure(&mut self, conn: &Connection, path: &[String]) -> Result<u32> {
        let mut parent: Option<u32> = None;
        for name in path {
            let found: Option<u32> = conn
                .query_row(
                    "SELECT id FROM keywords WHERE COALESCE(parent_id, 0) = ?1 AND name = ?2",
                    params![parent.unwrap_or(0), name],
                    |r| r.get(0),
                )
                .optional()?;
            let id = match found {
                Some(id) => id,
                None => {
                    conn.execute(
                        "INSERT INTO keywords (parent_id, name) VALUES (?1, ?2)",
                        params![parent, name],
                    )?;
                    conn.last_insert_rowid() as u32
                }
            };
            self.by_id.insert(id, (parent, name.clone()));
            parent = Some(id);
        }
        parent.ok_or_else(|| anyhow::anyhow!("empty keyword path"))
    }

    /// A photo's keywords as (id, path).
    fn of_photo(&mut self, conn: &Connection, id: u32) -> Result<Vec<(u32, Vec<String>)>> {
        let mut stmt =
            conn.prepare_cached("SELECT keyword_id FROM photo_keywords WHERE photo_id = ?1")?;
        let ids: Vec<u32> = stmt
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if ids.iter().any(|k| self.path(*k).is_none()) {
            *self = Keywords::load(conn)?;
        }
        Ok(ids
            .into_iter()
            .filter_map(|k| Some((k, self.path(k)?)))
            .collect())
    }
}

/// XMP rating and label for catalog marks. A label the catalog cannot show (a
/// custom Lightroom label) stays as `base` has it while the catalog has none.
pub fn mark_fields(m: Marks, base: &Fields) -> (Option<i8>, Option<String>) {
    let rating = match (m.flag(), m.rating()) {
        (Flag::Reject, _) => Some(-1),
        (_, 0) => None,
        (_, r) => Some(r as i8),
    };
    let base_num = base.label.as_deref().map(label_number);
    let label = match (m.label(), base_num) {
        (l, Some(Some(b))) if b == l => base.label.clone(),
        (0, Some(None)) => base.label.clone(),
        (l, _) => label_name(l).map(String::from),
    };
    (rating, label)
}

/// Catalog marks after taking `f`'s rating and label; picks survive, stars survive a reject.
pub fn marks_from(f: &Fields, cur: Marks) -> Marks {
    let unreject = |fl: Flag| if fl == Flag::Reject { Flag::None } else { fl };
    let (rating, flag) = match f.rating {
        Some(r) if r < 0 => (cur.rating(), Flag::Reject),
        Some(r) => (r as u8, unreject(cur.flag())),
        None => (0, unreject(cur.flag())),
    };
    let label = f.label.as_deref().and_then(label_number).unwrap_or(0);
    Marks::new(rating, flag, label)
}

/// What was last synced with the sidecar, and the sidecar mtime then.
pub fn base(conn: &Connection, id: u32) -> Result<(Fields, Option<i64>)> {
    let (json, mtime): (Option<String>, Option<i64>) = conn.query_row(
        "SELECT xmp_base, xmp_mtime FROM photos WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let base = json
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    Ok((base, mtime))
}

/// The photo's current marks and its catalog state as XMP fields.
pub fn ours(
    conn: &Connection,
    kw: &mut Keywords,
    id: u32,
    base: &Fields,
) -> Result<(Marks, Fields)> {
    let m: Marks = conn.query_row(
        "SELECT rating, flag, label FROM photos WHERE id = ?1",
        [id],
        |r| Ok(Marks::new(r.get(0)?, Flag::from_db(r.get(1)?), r.get(2)?)),
    )?;
    let (rating, label) = mark_fields(m, base);
    let keywords: BTreeSet<Vec<String>> =
        kw.of_photo(conn, id)?.into_iter().map(|(_, p)| p).collect();
    Ok((
        m,
        Fields {
            rating,
            label,
            keywords,
        },
    ))
}

/// What `apply` changed: new marks, and the photo's new keyword set if it changed.
/// Keywords are left for the caller to set through `replace_keywords`.
#[derive(Default, Debug)]
pub struct Applied {
    pub marks: Option<Marks>,
    pub keywords: Option<Vec<Vec<String>>>,
}

/// Writes the marks of `merged` that differ from `ours` into the catalog.
pub fn apply(
    conn: &Connection,
    id: u32,
    cur: Marks,
    ours: &Fields,
    merged: &Fields,
) -> Result<Applied> {
    let mut out = Applied::default();
    if (merged.rating, &merged.label) != (ours.rating, &ours.label) {
        let m = marks_from(merged, cur);
        if m != cur {
            conn.execute(
                "UPDATE photos SET rating = ?2, flag = ?3, label = ?4 WHERE id = ?1",
                params![id, m.rating(), m.flag().to_db(), m.label()],
            )?;
            out.marks = Some(m);
        }
    }
    if merged.keywords != ours.keywords {
        out.keywords = Some(merged.keywords.iter().cloned().collect());
    }
    Ok(out)
}

/// Stand-in for the org branch's `Catalog::replace_photo_keywords(id, paths)`, with
/// the same signature; at merge its body becomes that call.
pub fn replace_keywords(cat: &mut Catalog, id: u32, paths: &[Vec<String>]) -> Result<()> {
    let tx = cat.conn.unchecked_transaction()?;
    tx.execute("DELETE FROM photo_keywords WHERE photo_id = ?1", [id])?;
    let mut kw = Keywords::default();
    for p in paths {
        let k = kw.ensure(&tx, p)?;
        tx.execute(
            "INSERT OR IGNORE INTO photo_keywords (photo_id, keyword_id) VALUES (?1, ?2)",
            params![id, k],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub const STATE_READ: i64 = 1;
pub const STATE_WRITTEN: i64 = 2;
pub const STATE_FAILED: i64 = 3;

pub fn record(
    conn: &Connection,
    id: u32,
    mtime: Option<i64>,
    base: &Fields,
    state: i64,
    dirty: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE photos SET xmp_mtime = ?2, xmp_base = ?3, xmp_state = ?4, xmp_dirty = ?5 WHERE id = ?1",
        params![id, mtime, serde_json::to_string(base)?, state, dirty as i64],
    )?;
    Ok(())
}

/// Merges a sidecar just read into the catalog, the sidecar winning conflicts.
/// Returns what changed and whether the sidecar still needs our side written.
pub fn sync_read(
    conn: &Connection,
    kw: &mut Keywords,
    id: u32,
    theirs: &Fields,
    mtime: i64,
) -> Result<(Applied, bool)> {
    let (base, _) = base(conn, id)?;
    let (cur, ours) = ours(conn, kw, id, &base)?;
    let merged = nr_xmp::merge(&base, &ours, theirs, false);
    let applied = apply(conn, id, cur, &ours, &merged)?;
    let dirty = merged != *theirs;
    record(conn, id, Some(mtime), theirs, STATE_READ, dirty)?;
    Ok((applied, dirty))
}
