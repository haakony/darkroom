use anyhow::{Result, bail};
use rusqlite::Connection;

// Each entry upgrades the schema by one version; never edit a shipped entry.
pub(crate) const MIGRATIONS: &[&str] = &[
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
    r#"
CREATE TABLE keywords (
    id        INTEGER PRIMARY KEY,
    parent_id INTEGER REFERENCES keywords(id),
    name      TEXT NOT NULL
);
CREATE UNIQUE INDEX keywords_name ON keywords(COALESCE(parent_id, 0), name);
CREATE TABLE photo_keywords (
    photo_id   INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
    keyword_id INTEGER NOT NULL REFERENCES keywords(id) ON DELETE CASCADE,
    PRIMARY KEY (photo_id, keyword_id)
) WITHOUT ROWID;
CREATE INDEX photo_keywords_kw ON photo_keywords(keyword_id);
CREATE TABLE albums (
    id        INTEGER PRIMARY KEY,
    parent_id INTEGER REFERENCES albums(id),
    name      TEXT NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN ('set', 'manual', 'smart')),
    spec      TEXT,
    created   INTEGER NOT NULL
);
CREATE TABLE album_photos (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
    position REAL NOT NULL,
    PRIMARY KEY (album_id, photo_id)
) WITHOUT ROWID;
CREATE INDEX album_photos_photo ON album_photos(photo_id);
CREATE TABLE stacks (
    id        INTEGER PRIMARY KEY,
    top_photo INTEGER NOT NULL REFERENCES photos(id),
    kind      TEXT NOT NULL DEFAULT 'manual'
);
ALTER TABLE photos ADD COLUMN stack_id INTEGER REFERENCES stacks(id);
ALTER TABLE photos ADD COLUMN missing INTEGER NOT NULL DEFAULT 0;
ALTER TABLE photos ADD COLUMN xmp_mtime INTEGER;
"#,
    // 4 (org): stack lookups, album order, and stacks that heal when a member row is deleted.
    r#"
CREATE INDEX photos_stack ON photos(stack_id) WHERE stack_id IS NOT NULL;
CREATE INDEX album_photos_order ON album_photos(album_id, position);
CREATE INDEX keywords_parent ON keywords(parent_id);
CREATE INDEX albums_parent ON albums(parent_id);
CREATE TRIGGER photos_leave_stack AFTER DELETE ON photos WHEN OLD.stack_id IS NOT NULL
BEGIN
    UPDATE photos SET stack_id = NULL WHERE stack_id = OLD.stack_id
        AND (SELECT COUNT(*) FROM photos WHERE stack_id = OLD.stack_id) < 2;
    DELETE FROM stacks WHERE id = OLD.stack_id
        AND NOT EXISTS (SELECT 1 FROM photos WHERE stack_id = OLD.stack_id);
    UPDATE stacks SET top_photo = (SELECT MIN(id) FROM photos WHERE stack_id = OLD.stack_id)
        WHERE id = OLD.stack_id AND top_photo = OLD.id;
END;
"#,
    // 5 (files): sidecar sync state.
    r#"
ALTER TABLE photos ADD COLUMN xmp_state INTEGER NOT NULL DEFAULT 0;
ALTER TABLE photos ADD COLUMN xmp_base TEXT;
ALTER TABLE photos ADD COLUMN xmp_dirty INTEGER NOT NULL DEFAULT 0;
CREATE INDEX photos_xmp_dirty ON photos(id) WHERE xmp_dirty = 1;
CREATE INDEX photos_missing ON photos(id) WHERE missing = 1;
"#,
    // 6 (geo): place names; a changed location clears its place until it is looked up again.
    r#"
ALTER TABLE photos ADD COLUMN place_city TEXT;
ALTER TABLE photos ADD COLUMN place_admin1 TEXT;
ALTER TABLE photos ADD COLUMN place_country TEXT;
ALTER TABLE photos ADD COLUMN place_cc TEXT;
CREATE INDEX photos_place_todo ON photos(id)
    WHERE gps_lat IS NOT NULL AND gps_lon IS NOT NULL AND place_cc IS NULL;
CREATE TRIGGER photos_gps_moved AFTER UPDATE OF gps_lat, gps_lon ON photos
    WHEN OLD.gps_lat IS NOT NEW.gps_lat OR OLD.gps_lon IS NOT NEW.gps_lon
BEGIN
    UPDATE photos SET place_city = NULL, place_admin1 = NULL, place_country = NULL,
        place_cc = NULL WHERE id = NEW.id;
END;
"#,
    // 7 (lrcat): what a Lightroom catalog import created, so importing again reuses it.
    r#"
CREATE TABLE lrcat_map (
    catalog TEXT NOT NULL,
    kind    TEXT NOT NULL,
    lr_id   TEXT NOT NULL,
    nr_id   INTEGER NOT NULL,
    stamp   TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (catalog, kind, lr_id)
) WITHOUT ROWID;
"#,
    // 8 (develop): virtual copies share a file, so (folder, name) is unique only for masters.
    r#"
CREATE TABLE photos_new (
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
    aspect       REAL NOT NULL DEFAULT 1.5,
    stack_id     INTEGER REFERENCES stacks(id),
    missing      INTEGER NOT NULL DEFAULT 0,
    xmp_mtime    INTEGER,
    xmp_state    INTEGER NOT NULL DEFAULT 0,
    xmp_base     TEXT,
    xmp_dirty    INTEGER NOT NULL DEFAULT 0,
    place_city   TEXT,
    place_admin1 TEXT,
    place_country TEXT,
    place_cc     TEXT,
    master_id    INTEGER REFERENCES photos(id) ON DELETE CASCADE,
    edit_ver     INTEGER NOT NULL DEFAULT 0
);
INSERT INTO photos_new (id, folder_id, file_name, file_size, file_mtime, format, width, height,
    orientation, capture_time, camera, lens, iso, aperture, shutter, focal, gps_lat, gps_lon,
    rating, flag, label, avg_color, thumb_ver, synthetic, added_time, aspect, stack_id, missing,
    xmp_mtime, xmp_state, xmp_base, xmp_dirty, place_city, place_admin1, place_country, place_cc)
SELECT id, folder_id, file_name, file_size, file_mtime, format, width, height,
    orientation, capture_time, camera, lens, iso, aperture, shutter, focal, gps_lat, gps_lon,
    rating, flag, label, avg_color, thumb_ver, synthetic, added_time, aspect, stack_id, missing,
    xmp_mtime, xmp_state, xmp_base, xmp_dirty, place_city, place_admin1, place_country, place_cc
    FROM photos;
DROP TABLE photos;
ALTER TABLE photos_new RENAME TO photos;
CREATE UNIQUE INDEX photos_file ON photos(folder_id, file_name) WHERE master_id IS NULL;
CREATE INDEX photos_folder ON photos(folder_id);
CREATE INDEX photos_stack ON photos(stack_id) WHERE stack_id IS NOT NULL;
CREATE INDEX photos_xmp_dirty ON photos(id) WHERE xmp_dirty = 1;
CREATE INDEX photos_missing ON photos(id) WHERE missing = 1;
CREATE INDEX photos_master ON photos(master_id) WHERE master_id IS NOT NULL;
CREATE INDEX photos_place_todo ON photos(id)
    WHERE gps_lat IS NOT NULL AND gps_lon IS NOT NULL AND place_cc IS NULL;
CREATE TRIGGER photos_gps_moved AFTER UPDATE OF gps_lat, gps_lon ON photos
    WHEN OLD.gps_lat IS NOT NEW.gps_lat OR OLD.gps_lon IS NOT NEW.gps_lon
BEGIN
    UPDATE photos SET place_city = NULL, place_admin1 = NULL, place_country = NULL,
        place_cc = NULL WHERE id = NEW.id;
END;
CREATE TRIGGER photos_leave_stack AFTER DELETE ON photos WHEN OLD.stack_id IS NOT NULL
BEGIN
    UPDATE photos SET stack_id = NULL WHERE stack_id = OLD.stack_id
        AND (SELECT COUNT(*) FROM photos WHERE stack_id = OLD.stack_id) < 2;
    DELETE FROM stacks WHERE id = OLD.stack_id
        AND NOT EXISTS (SELECT 1 FROM photos WHERE stack_id = OLD.stack_id);
    UPDATE stacks SET top_photo = (SELECT MIN(id) FROM photos WHERE stack_id = OLD.stack_id)
        WHERE id = OLD.stack_id AND top_photo = OLD.id;
END;
CREATE TABLE edits (
    photo_id INTEGER PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
    doc      TEXT NOT NULL,
    time     INTEGER NOT NULL
);
CREATE TABLE edit_history (
    id       INTEGER PRIMARY KEY,
    photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
    n        INTEGER NOT NULL,
    time     INTEGER NOT NULL,
    label    TEXT NOT NULL,
    doc      TEXT,
    UNIQUE (photo_id, n)
);
CREATE TABLE presets (
    id      INTEGER PRIMARY KEY,
    name    TEXT NOT NULL,
    doc     TEXT NOT NULL,
    created INTEGER NOT NULL
);
CREATE TABLE luts (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL,
    kind  TEXT NOT NULL,
    size  INTEGER NOT NULL,
    hash  TEXT UNIQUE,
    data  BLOB,
    added INTEGER NOT NULL
);
INSERT INTO luts (id, name, kind, size, added) VALUES
    (1, 'Warm Film', 'builtin', 33, 0), (2, 'Cool Matte', 'builtin', 33, 0),
    (3, 'Teal & Orange', 'builtin', 33, 0), (4, 'Classic Mono', 'builtin', 33, 0),
    (5, 'Faded Summer', 'builtin', 33, 0), (6, 'Bleach Bypass', 'builtin', 33, 0);
"#,
    // 9 (faces): people are named persons or unnamed groups; boxes are 0..1 of the unedited,
    // upright photo; blobs are little-endian f32 (landmarks 10, embedding and sum 128).
    // A person's sum, count and confirmed (faces the user placed) cover its faces.
    r#"
CREATE TABLE people (
    id         INTEGER PRIMARY KEY,
    name       TEXT,
    cover_face INTEGER,
    sum        BLOB,
    count      INTEGER NOT NULL DEFAULT 0,
    confirmed  INTEGER NOT NULL DEFAULT 0,
    created    INTEGER NOT NULL
);
CREATE UNIQUE INDEX people_name ON people(name COLLATE NOCASE) WHERE name IS NOT NULL;
CREATE TABLE faces (
    id         INTEGER PRIMARY KEY,
    photo_id   INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
    x          REAL NOT NULL,
    y          REAL NOT NULL,
    w          REAL NOT NULL,
    h          REAL NOT NULL,
    score      REAL NOT NULL,
    landmarks  BLOB NOT NULL,
    embedding  BLOB NOT NULL,
    person_id  INTEGER REFERENCES people(id) ON DELETE SET NULL,
    state      TEXT NOT NULL DEFAULT 'auto' CHECK (state IN ('auto', 'confirmed', 'rejected')),
    not_person INTEGER
);
CREATE INDEX faces_photo ON faces(photo_id);
CREATE INDEX faces_person ON faces(person_id, state) WHERE person_id IS NOT NULL;
CREATE INDEX faces_banned ON faces(person_id, not_person) WHERE not_person IS NOT NULL;
CREATE INDEX faces_loose ON faces(id) WHERE person_id IS NULL AND state = 'auto';
CREATE TABLE faces_done (
    photo_id INTEGER PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
    stamp    TEXT NOT NULL,
    found    INTEGER NOT NULL
);
"#,
    // 10: before 0.1.1 the faces pass stored "no faces" for photos whose files were unreachable
    // (an unmounted share); scan every no-face photo once more.
    "DELETE FROM faces_done WHERE found = 0;",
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
    if version == MIGRATIONS.len() {
        return Ok(());
    }
    // Table rebuilds (8) drop a referenced table; cascades must not fire meanwhile.
    conn.execute_batch("PRAGMA foreign_keys = OFF")?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    let broken: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
        r.get(0)
    })?;
    if broken > 0 {
        eprintln!("catalog: {broken} rows reference missing parents after migration");
    }
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    Ok(())
}
