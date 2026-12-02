//! Reads a Lightroom Classic catalog (`.lrcat`, SQLite) strictly read-only.

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct LrRoot {
    pub id: i64,
    pub name: String,
    /// As Lightroom stored it: forward slashes and a trailing slash.
    pub absolute_path: String,
    pub relative_from_catalog: Option<String>,
}

#[derive(Clone, Debug)]
pub struct LrImage {
    pub id: i64,
    /// Set on virtual copies: the image they are a copy of.
    pub master: Option<i64>,
    pub copy_name: Option<String>,
    pub rating: u8,
    /// -1 rejected, 0 unflagged, 1 picked.
    pub pick: i64,
    /// Colour label text in the catalog's label set and language; empty for none.
    pub label: String,
    pub capture_time: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// Lightroom's two-letter orientation code (`AB` is upright).
    pub orientation: Option<String>,
    pub root: i64,
    pub path_from_root: String,
    pub file_name: String,
}

#[derive(Clone, Debug)]
pub struct LrKeyword {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    /// `None` at the top level (the hidden root keyword is left out).
    pub parent: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    Set,
    Manual,
    Smart,
}

#[derive(Clone, Debug)]
pub struct LrCollection {
    pub id: i64,
    pub name: String,
    pub parent: Option<i64>,
    pub kind: CollectionKind,
    /// A smart collection's rules as Lightroom stores them (Lua source).
    pub rules: Option<String>,
}

#[derive(Clone, Debug)]
pub struct LrStack {
    pub id: i64,
    pub collapsed: bool,
    /// Image and position; position 1 is the top.
    pub members: Vec<(i64, f64)>,
}

#[derive(Clone, Debug, Default)]
pub struct LrCatalog {
    pub path: PathBuf,
    /// `Adobe_DBVersion`, e.g. `1300025` for Lightroom Classic 13.
    pub version: String,
    /// Identifies the catalog across imports, so a second import reuses what the first made.
    pub key: String,
    pub roots: Vec<LrRoot>,
    pub images: Vec<LrImage>,
    pub keywords: Vec<LrKeyword>,
    /// (image, keyword)
    pub image_keywords: Vec<(i64, i64)>,
    pub collections: Vec<LrCollection>,
    /// Names of saved books, slideshows, prints and web galleries, which are not imported.
    pub other_collections: Vec<String>,
    /// (collection, image, position)
    pub collection_images: Vec<(i64, i64, f64)>,
    pub stacks: Vec<LrStack>,
}

fn variable(conn: &Connection, name: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT CAST(value AS TEXT) FROM Adobe_variablesTable WHERE name = ?1",
            [name],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None))
}

pub fn read(path: &Path) -> Result<LrCatalog> {
    let opened = crate::open::open(path)?;
    let conn = &opened.conn;
    let mut lr = LrCatalog {
        path: path.to_owned(),
        version: variable(conn, "Adobe_DBVersion")?.unwrap_or_default(),
        ..Default::default()
    };
    lr.roots = query(
        conn,
        "SELECT id_local, name, absolutePath, relativePathFromCatalog FROM AgLibraryRootFolder",
        |r| {
            Ok(LrRoot {
                id: r.get(0)?,
                name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                absolute_path: r.get(2)?,
                relative_from_catalog: r.get(3)?,
            })
        },
    )?;
    let first_root: Option<String> = conn
        .query_row(
            "SELECT id_global FROM AgLibraryRootFolder ORDER BY id_local LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    lr.key = variable(conn, "Adobe_storeProviderID")?
        .filter(|s| !s.is_empty())
        .or(first_root)
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    lr.images = query(
        conn,
        "SELECT i.id_local, i.masterImage, i.copyName, i.rating, CAST(i.pick AS INTEGER),
                i.colorLabels, i.captureTime, i.fileWidth, i.fileHeight, i.orientation,
                fo.rootFolder, fo.pathFromRoot, fi.baseName, fi.extension
         FROM Adobe_images i
         JOIN AgLibraryFile fi ON fi.id_local = i.rootFile
         JOIN AgLibraryFolder fo ON fo.id_local = fi.folder
         ORDER BY i.id_local",
        |r| {
            let base: String = r.get(12)?;
            let ext: String = r.get::<_, Option<String>>(13)?.unwrap_or_default();
            Ok(LrImage {
                id: r.get(0)?,
                master: r.get(1)?,
                copy_name: r.get(2)?,
                rating: r.get::<_, Option<f64>>(3)?.unwrap_or(0.0).clamp(0.0, 5.0) as u8,
                pick: r.get::<_, Option<i64>>(4)?.unwrap_or(0).clamp(-1, 1),
                label: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                capture_time: r.get(6)?,
                width: r.get(7)?,
                height: r.get(8)?,
                orientation: r.get(9)?,
                root: r.get(10)?,
                path_from_root: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
                file_name: if ext.is_empty() {
                    base
                } else {
                    format!("{base}.{ext}")
                },
            })
        },
    )?;
    crate::read_org::read(conn, &mut lr)?;
    Ok(lr)
}

pub(crate) fn query<T>(
    conn: &Connection,
    sql: &str,
    f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], f)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl LrCatalog {
    pub fn image_by_id(&self) -> HashMap<i64, &LrImage> {
        self.images.iter().map(|i| (i.id, i)).collect()
    }
}
