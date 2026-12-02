pub mod index;
pub mod schema;
pub mod view;

use anyhow::Result;
use index::{Flag, Marks, PhotoIndex};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub struct Catalog {
    pub dir: PathBuf,
    pub conn: Connection,
    pub index: PhotoIndex,
}

/// A change to ratings, flags or labels; fields left out stay as they are.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct MarkChange {
    pub rating: Option<u8>,
    pub flag: Option<Flag>,
    pub label: Option<u8>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PhotoInfo {
    pub id: u32,
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub capture_time: Option<i64>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub rating: u8,
    pub flag: Flag,
    pub label: u8,
    pub thumb_ver: u32,
    pub synthetic: bool,
}

impl Catalog {
    pub fn open(dir: &Path) -> Result<Catalog> {
        std::fs::create_dir_all(dir)?;
        let conn = schema::open(&dir.join("catalog.db"))?;
        let index = PhotoIndex::load(&conn)?;
        Ok(Catalog {
            dir: dir.to_owned(),
            conn,
            index,
        })
    }

    pub fn reload_index(&mut self) -> Result<()> {
        self.index = PhotoIndex::load(&self.conn)?;
        Ok(())
    }

    pub fn view(&self, spec: &view::ViewSpec) -> view::View {
        view::run(&self.index, spec)
    }

    /// Applies `change` to every photo in `ids` and logs the old values for undo.
    pub fn set_marks(&mut self, ids: &[u32], change: &MarkChange) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut before: Vec<(u32, u8)> = Vec::with_capacity(ids.len());
        {
            let mut stmt = tx.prepare_cached(
                "UPDATE photos SET rating = ?2, flag = ?3, label = ?4 WHERE id = ?1",
            )?;
            for &id in ids {
                let Some(&row) = self.index.row_of.get(&id) else {
                    continue;
                };
                let old = self.index.marks[row as usize];
                let new = Marks::new(
                    change.rating.unwrap_or(old.rating()),
                    change.flag.unwrap_or(old.flag()),
                    change.label.unwrap_or(old.label()),
                );
                stmt.execute(params![id, new.rating(), new.flag().to_db(), new.label()])?;
                before.push((id, old.0));
            }
            tx.execute(
                "INSERT INTO ops (time, kind, payload) VALUES (?1, 'marks', ?2)",
                params![
                    now(),
                    serde_json::to_string(&serde_json::json!({
                        "change": change, "before": before
                    }))?
                ],
            )?;
        }
        tx.commit()?;
        for &(id, _) in &before {
            let row = self.index.row_of[&id] as usize;
            let old = self.index.marks[row];
            self.index.marks[row] = Marks::new(
                change.rating.unwrap_or(old.rating()),
                change.flag.unwrap_or(old.flag()),
                change.label.unwrap_or(old.label()),
            );
        }
        Ok(before.len())
    }

    pub fn photo(&self, id: u32) -> Result<Option<PhotoInfo>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row(
                "SELECT p.id, r.path, f.rel_path, p.file_name, p.format, p.width, p.height,
                        p.capture_time, p.camera, p.lens, p.rating, p.flag, p.label,
                        p.thumb_ver, p.synthetic
                 FROM photos p JOIN folders f ON f.id = p.folder_id JOIN roots r ON r.id = f.root_id
                 WHERE p.id = ?1",
                [id],
                |r| {
                    let root: String = r.get(1)?;
                    let rel: String = r.get(2)?;
                    let name: String = r.get(3)?;
                    Ok(PhotoInfo {
                        id: r.get(0)?,
                        path: Path::new(&root)
                            .join(rel)
                            .join(&name)
                            .to_string_lossy()
                            .into(),
                        file_name: name,
                        format: r.get(4)?,
                        width: r.get(5)?,
                        height: r.get(6)?,
                        capture_time: r.get(7)?,
                        camera: r.get(8)?,
                        lens: r.get(9)?,
                        rating: r.get(10)?,
                        flag: Flag::from_db(r.get(11)?),
                        label: r.get(12)?,
                        thumb_ver: r.get(13)?,
                        synthetic: r.get::<_, i64>(14)? != 0,
                    })
                },
            )
            .optional()?)
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
