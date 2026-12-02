use crate::keywords::{Keyword, SetChange, parse_path};
use crate::org::{KeywordRef, invalid, not_found};
use crate::{Catalog, history};
use anyhow::Result;
use rusqlite::{Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize)]
pub struct KeywordOut {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    /// Photos tagged with this keyword directly.
    pub count: u32,
}

/// Photo ids with all their keyword ids after a change, sorted.
pub type KeywordsChanged = Vec<(u32, Vec<u32>)>;

#[derive(Serialize, Deserialize)]
pub(crate) struct KeywordsOp {
    pub photos: Vec<SetChange>,
}

fn check_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') {
        return Err(invalid(format!(
            "keyword name {name:?} is empty or holds a /"
        )));
    }
    Ok(name)
}

impl Catalog {
    /// Every keyword with its direct photo count, ordered by path.
    pub fn keywords(&self) -> Vec<KeywordOut> {
        let k = &self.index.keywords;
        let mut out: Vec<(String, KeywordOut)> = k
            .nodes
            .iter()
            .map(|(&id, n)| {
                let o = KeywordOut {
                    id,
                    parent: n.parent,
                    name: n.name.clone(),
                    count: k.count(id) as u32,
                };
                (k.path(id).to_lowercase(), o)
            })
            .collect();
        out.sort_by(|a, b| crate::index::natural_cmp(&a.0, &b.0));
        out.into_iter().map(|(_, o)| o).collect()
    }

    /// Creates the missing levels of `places/Norway/Lofoten` and returns the last one's id.
    pub fn create_keyword(&mut self, path: &str) -> Result<u32> {
        let names =
            parse_path(path).ok_or_else(|| invalid(format!("bad keyword path {path:?}")))?;
        self.ensure_keyword(&names)
    }

    /// The keyword at the end of `names` (top level first), creating missing levels. Levels
    /// arrive already split, so a name may hold a `/` (sidecars carry names like "AC/DC").
    pub fn ensure_keyword(&mut self, names: &[&str]) -> Result<u32> {
        let mut parent = None;
        for &name in names {
            let name = name.trim();
            if name.is_empty() {
                return Err(invalid("keyword name is empty"));
            }
            let id = match self.index.keywords.find(parent, name) {
                Some(id) => id,
                None => {
                    self.conn.execute(
                        "INSERT INTO keywords (parent_id, name) VALUES (?1, ?2)",
                        params![parent, name],
                    )?;
                    let id = self.conn.last_insert_rowid() as u32;
                    let node = Keyword {
                        parent,
                        name: name.to_owned(),
                    };
                    self.index.keywords.nodes.insert(id, node);
                    id
                }
            };
            parent = Some(id);
        }
        parent.ok_or_else(|| invalid("empty keyword path"))
    }

    /// Photo ids tagged with `ids` or any keyword below them.
    fn photos_under(&self, ids: &[u32]) -> Vec<u32> {
        let k = &self.index.keywords;
        let mut rows: Vec<u32> = k
            .subtree(ids)
            .iter()
            .flat_map(|id| k.rows.get(id).into_iter().flatten().copied())
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows.iter().map(|&r| self.index.ids[r as usize]).collect()
    }

    /// Renames a keyword and/or moves it under `parent` (`Some(None)` = top level).
    pub fn edit_keyword(
        &mut self,
        id: u32,
        name: Option<&str>,
        parent: Option<Option<u32>>,
    ) -> Result<()> {
        let k = &self.index.keywords;
        let cur = k.nodes.get(&id).ok_or_else(|| not_found("keyword", id))?;
        let name = name
            .map(check_name)
            .transpose()?
            .unwrap_or(&cur.name)
            .to_owned();
        let parent = parent.unwrap_or(cur.parent);
        if let Some(p) = parent {
            if !k.nodes.contains_key(&p) {
                return Err(not_found("keyword", p));
            }
            if k.subtree(&[id]).contains(&p) {
                return Err(invalid("a keyword cannot move below itself"));
            }
        }
        let clash = k.nodes.iter().any(|(&o, n)| {
            o != id && n.parent == parent && n.name.to_lowercase() == name.to_lowercase()
        });
        if clash {
            return Err(invalid(format!(
                "a keyword named {name:?} is already there"
            )));
        }
        self.conn.execute(
            "UPDATE keywords SET name = ?2, parent_id = ?3 WHERE id = ?1",
            params![id, name, parent],
        )?;
        self.index
            .keywords
            .nodes
            .insert(id, Keyword { parent, name });
        self.on_photos_changed(&self.photos_under(&[id]));
        Ok(())
    }

    /// Deletes a keyword and everything below it, untagging their photos; returns how many.
    pub fn delete_keyword(&mut self, id: u32) -> Result<usize> {
        if !self.index.keywords.nodes.contains_key(&id) {
            return Err(not_found("keyword", id));
        }
        let photos = self.photos_under(&[id]);
        let gone = self.index.keywords.subtree(&[id]);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
        for k in &gone {
            tx.execute("DELETE FROM photo_keywords WHERE keyword_id = ?1", [k])?;
        }
        for k in &gone {
            tx.execute("DELETE FROM keywords WHERE id = ?1", [k])?;
        }
        tx.commit()?;
        for k in &gone {
            self.index.keywords.nodes.remove(k);
            self.index.keywords.rows.remove(k);
        }
        self.on_photos_changed(&photos);
        Ok(photos.len())
    }

    /// Tags `ids` with `add` and untags `remove`, as one undoable step.
    pub fn tag_photos(
        &mut self,
        ids: &[u32],
        add: &[KeywordRef],
        remove: &[u32],
    ) -> Result<KeywordsChanged> {
        let mut plus = Vec::with_capacity(add.len());
        for a in add {
            plus.push(match a {
                KeywordRef::Id(id) if self.index.keywords.nodes.contains_key(id) => *id,
                KeywordRef::Id(id) => return Err(not_found("keyword", *id)),
                KeywordRef::Path(p) => self.create_keyword(p)?,
            });
        }
        let minus: HashSet<u32> = remove.iter().copied().collect();
        let photos = self.index.rows_of(ids);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut targets = Vec::with_capacity(photos.len());
        for &(id, _) in &photos {
            let mut set = read_set(&tx, id)?;
            set.extend(plus.iter().copied());
            set.retain(|k| !minus.contains(k));
            set.sort_unstable();
            set.dedup();
            targets.push((id, set));
        }
        let changes = write_sets(&tx, &targets)?;
        if !changes.is_empty() {
            let op = KeywordsOp {
                photos: changes.clone(),
            };
            history::log(&tx, "keywords", &serde_json::to_string(&op)?)?;
        }
        tx.commit()?;
        self.index.keywords.apply(&changes, &self.index.row_of);
        let ids: Vec<u32> = changes.iter().map(|c| c.0).collect();
        self.on_photos_changed(&ids);
        Ok(targets)
    }

    /// Replaces a photo's keywords with `paths` (top level first), creating keywords; for
    /// sidecar import, so it is not undoable and calls no hook. True when anything changed.
    pub fn replace_photo_keywords(&mut self, id: u32, paths: &[Vec<String>]) -> Result<bool> {
        let mut set = Vec::with_capacity(paths.len());
        for p in paths {
            // Blank levels from other apps are skipped rather than failing the whole import.
            let names: Vec<&str> = p
                .iter()
                .map(|n| n.trim())
                .filter(|n| !n.is_empty())
                .collect();
            if !names.is_empty() {
                set.push(self.ensure_keyword(&names)?);
            }
        }
        set.sort_unstable();
        set.dedup();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changes = write_sets(&tx, &[(id, set)])?;
        tx.commit()?;
        self.index.keywords.apply(&changes, &self.index.row_of);
        Ok(!changes.is_empty())
    }

    /// Keyword ids a photo is tagged with directly, sorted.
    pub fn photo_keywords(&self, id: u32) -> Result<Vec<u32>> {
        read_set(&self.conn, id)
    }
}

pub(crate) fn read_set(tx: &rusqlite::Connection, id: u32) -> Result<Vec<u32>> {
    let mut stmt =
        tx.prepare_cached("SELECT keyword_id FROM photo_keywords WHERE photo_id = ?1")?;
    let mut v = stmt
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<u32>>>()?;
    v.sort_unstable();
    Ok(v)
}

/// Gives each photo exactly the keyword set in `targets`; returns the sets that changed.
pub(crate) fn write_sets(tx: &Transaction, targets: &[(u32, Vec<u32>)]) -> Result<Vec<SetChange>> {
    let mut out = Vec::new();
    let mut del =
        tx.prepare_cached("DELETE FROM photo_keywords WHERE photo_id = ?1 AND keyword_id = ?2")?;
    let mut ins = tx.prepare_cached(
        "INSERT OR IGNORE INTO photo_keywords (photo_id, keyword_id) VALUES (?1, ?2)",
    )?;
    for (id, after) in targets {
        let before = read_set(tx, *id)?;
        if &before == after {
            continue;
        }
        for k in before.iter().filter(|k| !after.contains(k)) {
            del.execute(params![id, k])?;
        }
        for k in after.iter().filter(|k| !before.contains(k)) {
            ins.execute(params![id, k])?;
        }
        out.push((*id, before, after.clone()));
    }
    Ok(out)
}
