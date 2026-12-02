use anyhow::{Result, bail};
use rusqlite::Connection;

// Each entry upgrades the schema by one version; never edit a shipped entry.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE roots (
    id    INTEGER PRIMARY KEY,
    path  TEXT NOT NULL UNIQUE
);
CREATE TABLE folders (
    id        INTEGER PRIMARY KEY,
    root_id   INTEGER NOT NULL REFERENCES roots(id),
    parent_id INTEGER REFERENCES folders(id),
    rel_path  TEXT NOT NULL,
    UNIQUE (root_id, rel_path)
);
CREATE INDEX folders_parent ON folders(parent_id);
CREATE TABLE photos (
    id           INTEGER PRIMARY KEY,
    folder_id    INTEGER NOT NULL REFERENCES folders(id),
    file_name    TEXT NOT NULL,
    file_size    INTEGER NOT NULL,
    file_mtime   INTEGER NOT NULL,
    format       TEXT NOT NULL,
    width        INTEGER,
    height       INTEGER,
    orientation  INTEGER NOT NULL DEFAULT 1,
    capture_time INTEGER,
    camera       TEXT,
    lens         TEXT,
    iso          INTEGER,
    aperture     REAL,
    shutter      REAL,
    focal        REAL,
    gps_lat      REAL,
    gps_lon      REAL,
    rating       INTEGER NOT NULL DEFAULT 0,
    flag         INTEGER NOT NULL DEFAULT 0,
    label        INTEGER NOT NULL DEFAULT 0,
    avg_color    INTEGER NOT NULL DEFAULT 8421504,
    thumb_ver    INTEGER NOT NULL DEFAULT 0,
    synthetic    INTEGER NOT NULL DEFAULT 0,
    added_time   INTEGER NOT NULL,
    UNIQUE (folder_id, file_name)
);
CREATE INDEX photos_folder ON photos(folder_id);
CREATE TABLE ops (
    id      INTEGER PRIMARY KEY,
    time    INTEGER NOT NULL,
    kind    TEXT NOT NULL,
    payload TEXT NOT NULL
);
"#,
    r#"
ALTER TABLE photos ADD COLUMN aspect REAL NOT NULL DEFAULT 1.5;
ALTER TABLE ops ADD COLUMN undone INTEGER NOT NULL DEFAULT 0;
"#,
];

pub fn open(path: &std::path::Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    // The indexer writes through its own connection; wait for its short batches.
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA cache_size = -65536;
         PRAGMA mmap_size = 1073741824;",
    )?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> Result<()> {
    let version = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if version > MIGRATIONS.len() {
        bail!("catalog is from a newer version of Negative Room (schema {version})");
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
