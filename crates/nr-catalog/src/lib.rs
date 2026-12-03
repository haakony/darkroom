mod album_edit;
pub mod albums;
mod bulk;
pub mod clusters;
pub mod edits;
pub mod geo;
pub mod geo_edit;
mod history;
pub mod index;
mod keyword_edit;
pub mod keywords;
pub mod luts;
mod marks;
pub mod org;
pub mod people;
pub mod places;
pub mod presets;
pub mod schema;
mod stack_auto;
pub mod stacks;
pub mod text;
pub mod view;
mod view_more;

pub use album_edit::{AlbumOut, AlbumsChanged};
pub use edits::{EditsChanged, HistoryEntry};
pub use history::Undone;
pub use keyword_edit::{KeywordOut, KeywordsChanged};
pub use org::{KeywordRef, Refused};

use anyhow::Result;
use index::{Flag, PhotoIndex};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub struct Catalog {
    pub dir: PathBuf,
    pub conn: Connection,
    pub index: PhotoIndex,
    /// Called with photo ids after their marks or keywords change (sidecar writes).
    pub photos_changed: Vec<org::PhotosHook>,
    /// Called with photo ids after their edit document changes (thumbnail refresh).
    pub edits_changed: Vec<org::PhotosHook>,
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
    pub keywords: Vec<org::PhotoKeyword>,
    /// Manual albums holding the photo.
    pub albums: Vec<u32>,
    pub stack: Option<org::PhotoStack>,
    pub missing: bool,
    /// Sidecar state: "none", "read", "written" or "failed".
    pub xmp: &'static str,
    /// Nearest city to the photo's location, from the built-in GeoNames table.
    pub place: Option<places::Place>,
    /// Bumped on every saved edit, undo or redo of an edit.
    pub edit_ver: u32,
    /// For a virtual copy, the photo whose file it shares.
    pub master: Option<u32>,
    /// Named people with a face on the photo.
    pub people: Vec<people::PhotoPerson>,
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
            edits_changed: Vec::new(),
        })
    }

    pub fn reload_index(&mut self) -> Result<()> {
        let edits = self.index.geo.edits;
        self.index = PhotoIndex::load(&self.conn)?;
        self.index.geo.edits = edits;
        Ok(())
    }

    /// Swaps in `fresh`, loaded without the lock when `index.geo.edits()` was `seen`,
    /// keeping marks, organisation and locations that changed meanwhile.
    pub fn swap_index(&mut self, mut fresh: PhotoIndex, seen: u64) -> Result<()> {
        fresh.carry_marks(&self.index);
        let edits = self.index.geo.edits;
        if edits != seen {
            geo::load(&mut fresh, &self.conn)?;
        }
        fresh.geo.edits = edits;
        self.index = fresh;
        Ok(())
    }

    pub fn view(&self, spec: &view::ViewSpec) -> view::View {
        view::run(&self.index, spec)
    }

    pub fn photo(&self, id: u32) -> Result<Option<PhotoInfo>> {
        use rusqlite::OptionalExtension;
        let info = self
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
                        keywords: Vec::new(),
                        albums: Vec::new(),
                        stack: None,
                        missing: false,
                        xmp: "none",
                        place: None,
                        edit_ver: 0,
                        master: None,
                        people: Vec::new(),
                    })
                },
            )
            .optional()?
            .map(|mut p| {
                let files = self.conn.query_row(
                    "SELECT missing, xmp_state, edit_ver, master_id FROM photos WHERE id = ?1",
                    [id],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)? != 0,
                            r.get::<_, i64>(1)?,
                            r.get(2)?,
                            r.get(3)?,
                        ))
                    },
                );
                if let Ok((missing, state, edit_ver, master)) = files {
                    p.missing = missing;
                    p.edit_ver = edit_ver;
                    p.master = master;
                    p.xmp = ["none", "read", "written", "failed"]
                        .get(state as usize)
                        .copied()
                        .unwrap_or("none");
                }
                p
            });
        let info = info.map(|mut i| -> Result<PhotoInfo> {
            i.place = self.photo_place(i.id)?;
            i.people = self.photo_people(i.id)?;
            Ok(i)
        });
        info.transpose()?.map(|i| self.with_org(i)).transpose()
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
mod tests_albums;
#[cfg(test)]
mod tests_develop;
#[cfg(test)]
mod tests_filters;
#[cfg(test)]
mod tests_geo;
#[cfg(test)]
mod tests_index;
#[cfg(test)]
mod tests_keywords;
#[cfg(test)]
mod tests_migrate;
#[cfg(test)]
mod tests_people;
#[cfg(test)]
mod tests_stacks;
