//! Builds small `.lrcat` files for tests, with the Lightroom Classic tables and columns the
//! reader uses (names and declared types as Lightroom creates them; other columns left out).

use rusqlite::{Connection, params};
use std::path::Path;

const SCHEMA: &str = r#"
CREATE TABLE Adobe_variablesTable (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    name, type, value NOT NULL DEFAULT '');
CREATE TABLE AgLibraryRootFolder (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    absolutePath UNIQUE NOT NULL DEFAULT '', name NOT NULL DEFAULT '', relativePathFromCatalog);
CREATE TABLE AgLibraryFolder (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    parentId INTEGER, pathFromRoot NOT NULL DEFAULT '', rootFolder INTEGER NOT NULL DEFAULT 0,
    visibility INTEGER);
CREATE TABLE AgLibraryFile (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    baseName NOT NULL DEFAULT '', extension NOT NULL DEFAULT '', folder INTEGER NOT NULL DEFAULT 0,
    idx_filename NOT NULL DEFAULT '', lc_idx_filename NOT NULL DEFAULT '',
    originalFilename NOT NULL DEFAULT '', sidecarExtensions);
CREATE TABLE Adobe_images (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    captureTime, colorLabels NOT NULL DEFAULT '', copyName, fileFormat NOT NULL DEFAULT 'unset',
    fileHeight, fileWidth, masterImage INTEGER, orientation, pick NOT NULL DEFAULT 0, rating,
    rootFile INTEGER NOT NULL DEFAULT 0);
CREATE TABLE AgLibraryKeyword (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    dateCreated NOT NULL DEFAULT '', genealogy NOT NULL DEFAULT '', keywordType, lc_name, name,
    parent INTEGER);
CREATE TABLE AgLibraryKeywordImage (id_local INTEGER PRIMARY KEY,
    image INTEGER NOT NULL DEFAULT 0, tag INTEGER NOT NULL DEFAULT 0);
CREATE TABLE AgLibraryCollection (id_local INTEGER PRIMARY KEY, creationId NOT NULL DEFAULT '',
    genealogy NOT NULL DEFAULT '', imageCount, name NOT NULL DEFAULT '', parent INTEGER,
    systemOnly NOT NULL DEFAULT '');
CREATE TABLE AgLibraryCollectionImage (id_local INTEGER PRIMARY KEY,
    collection INTEGER NOT NULL DEFAULT 0, image INTEGER NOT NULL DEFAULT 0,
    pick NOT NULL DEFAULT 0, positionInCollection);
CREATE TABLE AgLibraryCollectionContent (id_local INTEGER PRIMARY KEY,
    collection INTEGER NOT NULL DEFAULT 0, content, owningModule);
CREATE TABLE AgLibraryFolderStack (id_local INTEGER PRIMARY KEY, id_global UNIQUE NOT NULL,
    collapsed INTEGER NOT NULL DEFAULT 0, text NOT NULL DEFAULT '');
CREATE TABLE AgLibraryFolderStackImage (id_local INTEGER PRIMARY KEY,
    collapsed INTEGER NOT NULL DEFAULT 0, image INTEGER NOT NULL DEFAULT 0,
    position NOT NULL DEFAULT '', stack INTEGER NOT NULL DEFAULT 0);
"#;

/// Marks and file facts of one fixture image.
#[derive(Clone, Default)]
pub struct Img<'a> {
    pub rating: Option<u8>,
    pub pick: i8,
    pub label: &'a str,
    pub capture: Option<&'a str>,
}

pub struct Fixture {
    pub conn: Connection,
    next: i64,
    root_keyword: i64,
}

impl Fixture {
    /// A new catalog at `path` reporting `Adobe_DBVersion` `version`.
    pub fn create(path: &Path, version: &str) -> Fixture {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let mut f = Fixture {
            conn,
            next: 1,
            root_keyword: 0,
        };
        f.var("Adobe_DBVersion", version);
        f.root_keyword = f.insert(
            "INSERT INTO AgLibraryKeyword (id_local, id_global, name, parent) VALUES (?1, ?2, NULL, NULL)",
            &[],
        );
        let root = f.root_keyword.to_string();
        f.var("AgLibraryKeyword_rootTagID", &root);
        f
    }

    /// Inserts with `?1` = a fresh id_local and `?2` = a fresh id_global, then `rest`.
    fn insert(&mut self, sql: &str, rest: &[&dyn rusqlite::ToSql]) -> i64 {
        let id = self.next;
        self.next += 1;
        let uuid = format!("00000000-0000-4000-8000-{id:012}");
        let mut p: Vec<&dyn rusqlite::ToSql> = vec![&id, &uuid];
        p.extend_from_slice(rest);
        let n = sql
            .split('?')
            .skip(1)
            .filter_map(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
            .max()
            .unwrap_or(0usize);
        self.conn.execute(sql, &p[..n]).unwrap();
        id
    }

    fn var(&mut self, name: &str, value: &str) {
        self.insert(
            "INSERT INTO Adobe_variablesTable (id_local, id_global, name, value) VALUES (?1, ?2, ?3, ?4)",
            &[&name, &value],
        );
    }

    /// `abs` as Lightroom writes it: forward slashes, trailing slash.
    pub fn root(&mut self, abs: &str) -> i64 {
        let abs = format!("{}/", abs.replace('\\', "/").trim_end_matches('/'));
        let name = abs
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_owned();
        self.insert(
            "INSERT INTO AgLibraryRootFolder (id_local, id_global, absolutePath, name) VALUES (?1, ?2, ?3, ?4)",
            &[&abs, &name],
        )
    }

    /// `rel` like "2019/Trip" (stored as "2019/Trip/"); "" is the root itself.
    pub fn folder(&mut self, root: i64, rel: &str) -> i64 {
        let rel = if rel.is_empty() {
            String::new()
        } else {
            format!("{rel}/")
        };
        self.insert(
            "INSERT INTO AgLibraryFolder (id_local, id_global, pathFromRoot, rootFolder) VALUES (?1, ?2, ?3, ?4)",
            &[&rel, &root],
        )
    }

    pub fn image(&mut self, folder: i64, file: &str, m: Img) -> i64 {
        let (base, ext) = file.rsplit_once('.').unwrap_or((file, ""));
        let f = self.insert(
            "INSERT INTO AgLibraryFile (id_local, id_global, baseName, extension, folder, idx_filename,
                 lc_idx_filename, originalFilename) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6)",
            &[&base, &ext, &folder, &file, &file.to_lowercase()],
        );
        self.image_row(f, None, None, m)
    }

    /// A virtual copy of `master`, sharing its file.
    pub fn copy(&mut self, master: i64, name: &str, m: Img) -> i64 {
        let file: i64 = self
            .conn
            .query_row(
                "SELECT rootFile FROM Adobe_images WHERE id_local = ?1",
                [master],
                |r| r.get(0),
            )
            .unwrap();
        self.image_row(file, Some(master), Some(name), m)
    }

    fn image_row(&mut self, file: i64, master: Option<i64>, copy: Option<&str>, m: Img) -> i64 {
        let rating = m.rating.map(f64::from);
        let pick = f64::from(m.pick);
        self.insert(
            "INSERT INTO Adobe_images (id_local, id_global, captureTime, colorLabels, copyName,
                 fileFormat, fileHeight, fileWidth, masterImage, orientation, pick, rating, rootFile)
             VALUES (?1, ?2, ?3, ?4, ?5, 'JPG', 600, 900, ?6, 'AB', ?7, ?8, ?9)",
            &[&m.capture, &m.label, &copy, &master, &pick, &rating, &file],
        )
    }

    /// A keyword under `parent`, or at the top level below the hidden root keyword.
    pub fn keyword(&mut self, parent: Option<i64>, name: &str) -> i64 {
        let parent = parent.unwrap_or(self.root_keyword);
        let lc = name.to_lowercase();
        self.insert(
            "INSERT INTO AgLibraryKeyword (id_local, id_global, name, lc_name, parent) VALUES (?1, ?2, ?3, ?4, ?5)",
            &[&name, &lc, &parent],
        )
    }

    pub fn tag(&mut self, image: i64, keyword: i64) {
        self.conn
            .execute(
                "INSERT INTO AgLibraryKeywordImage (image, tag) VALUES (?1, ?2)",
                params![image, keyword],
            )
            .unwrap();
    }

    /// `kind` is "group" (a set), "collection" or "smart_collection".
    pub fn collection(&mut self, name: &str, kind: &str, parent: Option<i64>) -> i64 {
        let id = self.next;
        self.next += 1;
        let creation = format!("com.adobe.ag.library.{kind}");
        self.conn
            .execute(
                "INSERT INTO AgLibraryCollection (id_local, creationId, name, parent, systemOnly)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![id, creation, name, parent],
            )
            .unwrap();
        id
    }

    pub fn smart(&mut self, name: &str, parent: Option<i64>, rules: &str) -> i64 {
        let id = self.collection(name, "smart_collection", parent);
        self.conn
            .execute(
                "INSERT INTO AgLibraryCollectionContent (collection, content, owningModule)
                 VALUES (?1, ?2, 'ag.library.smart_collection')",
                params![id, format!("s = {rules}")],
            )
            .unwrap();
        id
    }

    pub fn add(&mut self, collection: i64, image: i64, position: f64) {
        self.conn
            .execute(
                "INSERT INTO AgLibraryCollectionImage (collection, image, positionInCollection)
                 VALUES (?1, ?2, ?3)",
                params![collection, image, position],
            )
            .unwrap();
    }

    /// A folder stack; `members` are (image, position), position 1 on top.
    pub fn stack(&mut self, members: &[(i64, f64)], collapsed: bool) -> i64 {
        let id = self.insert(
            "INSERT INTO AgLibraryFolderStack (id_local, id_global, collapsed) VALUES (?1, ?2, ?3)",
            &[&collapsed],
        );
        for (image, pos) in members {
            self.conn
                .execute(
                    "INSERT INTO AgLibraryFolderStackImage (collapsed, image, position, stack)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![collapsed, image, pos, id],
                )
                .unwrap();
        }
        id
    }
}
