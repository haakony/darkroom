//! Opening a catalog without ever writing beside it, even while Lightroom has it open.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Tables every supported catalog has (Lightroom 3 and later).
const TABLES: &[&str] = &[
    "Adobe_images",
    "AgLibraryFile",
    "AgLibraryFolder",
    "AgLibraryRootFolder",
    "AgLibraryKeyword",
    "AgLibraryKeywordImage",
    "AgLibraryCollection",
    "AgLibraryCollectionImage",
    "AgLibraryCollectionContent",
    "AgLibraryFolderStack",
    "AgLibraryFolderStackImage",
];

/// An open catalog; a scratch copy, if one was needed, goes when this is dropped.
pub struct Opened {
    pub conn: Connection,
    scratch: Option<PathBuf>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Some(dir) = self.scratch.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// A `file:` URI opening `path` read-only and immutable: no lock is taken or waited for.
fn uri(path: &Path) -> String {
    let mut s = path.to_string_lossy().replace('\\', "/");
    if !s.starts_with('/') {
        s.insert(0, '/');
    }
    let mut out = String::from("file:");
    for c in s.chars() {
        match c {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3f"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out + "?mode=ro&immutable=1"
}

fn wal_of(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push("-wal");
    PathBuf::from(s)
}

/// Changes Lightroom has not checkpointed yet live in `<catalog>-wal`, which an immutable
/// open would not see; then the catalog and its WAL are copied to scratch and read there.
pub fn open(path: &Path) -> Result<Opened> {
    if !path.is_file() {
        bail!("no Lightroom catalog at {}", path.display());
    }
    let wal = wal_of(path);
    let opened = if std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nr-lrcat-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let copy = dir.join("catalog.lrcat");
        let conn = std::fs::copy(path, &copy)
            .and_then(|_| std::fs::copy(&wal, wal_of(&copy)))
            .map_err(anyhow::Error::from)
            .and_then(|_| Ok(Connection::open(&copy)?));
        match conn {
            Ok(conn) => Opened {
                conn,
                scratch: Some(dir),
            },
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e.context(format!("cannot copy {}", path.display())));
            }
        }
    } else {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(uri(path), flags)
            .with_context(|| format!("cannot open {}", path.display()))?;
        Opened {
            conn,
            scratch: None,
        }
    };
    check(&opened.conn)?;
    Ok(opened)
}

fn check(conn: &Connection) -> Result<()> {
    let mut have = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .context("not an SQLite database")?;
    let names: Vec<String> = have
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let missing: Vec<&str> = TABLES
        .iter()
        .copied()
        .filter(|t| !names.iter().any(|n| n.eq_ignore_ascii_case(t)))
        .collect();
    if !missing.is_empty() {
        bail!(
            "not a Lightroom Classic catalog this version can read (missing {})",
            missing.join(", ")
        );
    }
    Ok(())
}
