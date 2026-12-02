pub mod index;
mod marks;
pub mod schema;
pub mod text;
pub mod view;

use anyhow::Result;
use index::{Flag, PhotoIndex};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub struct Catalog {
    pub dir: PathBuf,
    pub conn: Connection,
    pub index: PhotoIndex,
    /// Called with the ids whose marks or keywords changed (sidecar writes listen here).
    pub photos_changed: Vec<PhotosHook>,
}

/// Runs after a commit, with the catalog lock held: it may only enqueue work.
pub type PhotosHook = Box<dyn Fn(&[u32]) + Send>;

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
    pub iso: Option<u32>,
    /// F-number, e.g. 2.8.
    pub aperture: Option<f64>,
    /// Exposure time in seconds.
    pub shutter: Option<f64>,
    /// Focal length in millimetres.
    pub focal: Option<f64>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
    pub rating: u8,
    pub flag: Flag,
    pub label: u8,
    pub thumb_ver: u32,
    pub synthetic: bool,
    pub missing: bool,
    /// Sidecar state: "none", "read", "written" or "failed".
    pub xmp: &'static str,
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
            photos_changed: Vec::new(),
        })
    }

    pub fn on_photos_changed(&self, ids: &[u32]) {
        for hook in &self.photos_changed {
            hook(ids);
        }
    }

    pub fn reload_index(&mut self) -> Result<()> {
        self.index = PhotoIndex::load(&self.conn)?;
        Ok(())
    }

    pub fn view(&self, spec: &view::ViewSpec) -> view::View {
        view::run(&self.index, spec)
    }

    pub fn photo(&self, id: u32) -> Result<Option<PhotoInfo>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row(
                "SELECT p.id, r.path, f.rel_path, p.file_name, p.format, p.width, p.height,
                        p.capture_time, p.camera, p.lens, p.rating, p.flag, p.label,
                        p.thumb_ver, p.synthetic, p.iso, p.aperture, p.shutter, p.focal,
                        p.gps_lat, p.gps_lon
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
                        iso: r.get(15)?,
                        aperture: r.get(16)?,
                        shutter: r.get(17)?,
                        focal: r.get(18)?,
                        gps_lat: r.get(19)?,
                        gps_lon: r.get(20)?,
                        rating: r.get(10)?,
                        flag: Flag::from_db(r.get(11)?),
                        label: r.get(12)?,
                        thumb_ver: r.get(13)?,
                        synthetic: r.get::<_, i64>(14)? != 0,
                        missing: false,
                        xmp: "none",
                    })
                },
            )
            .optional()?
            .map(|mut p| {
                let files = self.conn.query_row(
                    "SELECT missing, xmp_state FROM photos WHERE id = ?1",
                    [id],
                    |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, i64>(1)?)),
                );
                if let Ok((missing, state)) = files {
                    p.missing = missing;
                    p.xmp = ["none", "read", "written", "failed"]
                        .get(state as usize)
                        .copied()
                        .unwrap_or("none");
                }
                p
            }))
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
#[cfg(test)]
mod tests_index;
