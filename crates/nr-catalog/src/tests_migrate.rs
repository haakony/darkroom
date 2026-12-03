use super::tests::fixture;
use super::*;
use geo_edit::fill_places;
use rusqlite::{Connection, params};
use std::sync::Mutex;

/// Index and trigger definitions on `photos`, whitespace-normalised, by name.
fn photo_objects(conn: &Connection) -> Vec<(String, String)> {
    let mut stmt = conn
        .prepare(
            "SELECT name, sql FROM sqlite_master WHERE tbl_name = 'photos'
             AND type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY name",
        )
        .unwrap();
    stmt.query_map([], |r| {
        let sql: String = r.get(1)?;
        Ok((
            r.get(0)?,
            sql.split_whitespace().collect::<Vec<_>>().join(" "),
        ))
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

fn photo_columns(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info('photos')")
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// A catalog at schema 7 (before the develop rebuild) with org, geo and lrcat data.
fn version_7(db: &std::path::Path) -> (Vec<(String, String)>, Vec<String>) {
    let conn = Connection::open(db).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    for sql in &schema::MIGRATIONS[..7] {
        conn.execute_batch(sql).unwrap();
    }
    conn.execute_batch(
        "PRAGMA user_version = 7;
         INSERT INTO roots VALUES (1, '/p');
         INSERT INTO folders VALUES (1, 1, NULL, '');
         INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
             added_time, rating, xmp_state, gps_lat, gps_lon)
             VALUES (7, 1, 'a.jpg', 1, 0, 'jpeg', 5, 4, 2, 59.91, 10.75);
         UPDATE photos SET place_city = 'Oslo', place_admin1 = 'Oslo',
             place_country = 'Norway', place_cc = 'NO' WHERE id = 7;
         INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format, added_time)
             VALUES (8, 1, 'b.jpg', 1, 0, 'jpeg', 0), (9, 1, 'c.jpg', 1, 0, 'jpeg', 0),
                    (10, 1, 'd.jpg', 1, 0, 'jpeg', 0);
         INSERT INTO stacks VALUES (1, 8, 'manual');
         UPDATE photos SET stack_id = 1 WHERE id IN (8, 9, 10);
         INSERT INTO keywords VALUES (1, NULL, 'cat');
         INSERT INTO photo_keywords VALUES (7, 1);
         INSERT INTO albums VALUES (1, NULL, 'A', 'manual', NULL, 0);
         INSERT INTO album_photos VALUES (1, 7, 1.0);
         INSERT INTO lrcat_map VALUES ('/lr/c.lrcat', 'photo', '42', 7, 's1');",
    )
    .unwrap();
    (photo_objects(&conn), photo_columns(&conn))
}

#[test]
fn migration_8_rebuild_keeps_every_column_index_trigger_and_link_from_version_7() {
    let dir = tempfile::tempdir().unwrap();
    let (objects, columns) = version_7(&dir.path().join("catalog.db"));
    assert!(columns.iter().any(|c| c == "place_cc"));
    let cat = Catalog::open(dir.path()).unwrap();
    let conn = &cat.conn;
    assert_eq!(
        count(conn, "PRAGMA user_version"),
        schema::MIGRATIONS.len() as i64
    );

    let mut want = columns.clone();
    want.extend(["master_id".to_string(), "edit_ver".to_string()]);
    assert_eq!(photo_columns(conn), want);
    let after = photo_objects(conn);
    for o in &objects {
        assert!(after.contains(o), "{} not recreated as it was", o.0);
    }
    let names: Vec<&str> = after.iter().map(|o| o.0.as_str()).collect();
    for n in [
        "photos_file",
        "photos_master",
        "photos_gps_moved",
        "photos_leave_stack",
    ] {
        assert!(names.contains(&n), "{n} missing: {names:?}");
    }

    let p = cat.photo(7).unwrap().unwrap();
    assert_eq!(
        (p.rating, p.xmp, p.edit_ver, p.master),
        (4, "written", 0, None)
    );
    assert_eq!(p.place.map(|pl| pl.city).as_deref(), Some("Oslo"));
    assert_eq!((p.keywords.len(), p.albums.as_slice()), (1, &[1][..]));
    let s = cat.photo(9).unwrap().unwrap().stack.unwrap();
    assert_eq!((s.id, s.top, s.count), (1, 8, 3));
    assert_eq!(
        count(conn, "SELECT nr_id FROM lrcat_map WHERE lr_id = '42'"),
        7
    );
    assert_eq!(
        count(conn, "SELECT COUNT(*) FROM pragma_foreign_key_check"),
        0
    );
    assert_eq!(count(conn, "PRAGMA foreign_keys"), 1);
    for t in ["photo_keywords", "album_photos", "stacks"] {
        let sql = format!(
            "SELECT COUNT(*) FROM pragma_foreign_key_list('{t}') WHERE \"table\" = 'photos'"
        );
        assert_eq!(count(conn, &sql), 1, "{t} still points at photos");
    }

    // Triggers still fire: a moved location loses its place; a deleted top re-picks.
    conn.execute("UPDATE photos SET gps_lat = 60.39 WHERE id = 7", [])
        .unwrap();
    assert_eq!(
        count(conn, "SELECT place_cc IS NULL FROM photos WHERE id = 7"),
        1
    );
    conn.execute("DELETE FROM photos WHERE id = 8", []).unwrap();
    assert_eq!(count(conn, "SELECT top_photo FROM stacks WHERE id = 1"), 9);
    conn.execute("DELETE FROM photos WHERE id = 7", []).unwrap();
    assert_eq!(count(conn, "SELECT COUNT(*) FROM photo_keywords"), 0);
    assert_eq!(count(conn, "SELECT COUNT(*) FROM album_photos"), 0);

    // Masters stay unique per folder and name; copies may share the file.
    let insert = "INSERT INTO photos (folder_id, file_name, file_size, file_mtime, format,
                      added_time, master_id) VALUES (1, 'c.jpg', 1, 0, 'jpeg', 0, ?1)";
    assert!(conn.execute(insert, params![None::<u32>]).is_err());
    conn.execute(insert, params![9]).unwrap();
}

#[test]
fn fresh_catalog_matches_upgraded_schema() {
    let fresh = tempfile::tempdir().unwrap();
    let old = tempfile::tempdir().unwrap();
    version_7(&old.path().join("catalog.db"));
    let (a, b) = (
        Catalog::open(fresh.path()).unwrap(),
        Catalog::open(old.path()).unwrap(),
    );
    assert_eq!(photo_columns(&a.conn), photo_columns(&b.conn));
    assert_eq!(photo_objects(&a.conn), photo_objects(&b.conn));
}

#[test]
fn virtual_copies_carry_location_and_place() {
    let (_d, cat) = fixture();
    cat.conn
        .execute(
            "UPDATE photos SET gps_lat = 59.9139, gps_lon = 10.7522 WHERE id = 2",
            [],
        )
        .unwrap();
    let cat = Mutex::new(cat);
    cat.lock().unwrap().reload_index().unwrap();
    assert_eq!(fill_places(&cat).unwrap(), 1);
    let mut c = cat.lock().unwrap();
    let v = c.virtual_copy(2).unwrap();
    let (p, q) = (c.photo(2).unwrap().unwrap(), c.photo(v).unwrap().unwrap());
    assert_eq!((q.gps_lat, q.gps_lon), (p.gps_lat, p.gps_lon));
    assert_eq!(
        q.place.as_ref().map(|x| &x.city),
        p.place.as_ref().map(|x| &x.city)
    );
    assert!(q.place.is_some());
    let row = c.index.row_of[&v] as usize;
    assert!(
        c.index.geo.has(row),
        "the copy is on the map without a reload"
    );
    drop(c);
    assert_eq!(fill_places(&cat).unwrap(), 0, "the copy needs no lookup");
}

#[test]
fn migration_10_rescans_photos_recorded_without_faces() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("catalog.db");
    let conn = Connection::open(&db).unwrap();
    for sql in &schema::MIGRATIONS[..9] {
        conn.execute_batch(sql).unwrap();
    }
    conn.execute_batch(
        "PRAGMA user_version = 9;
         INSERT INTO roots VALUES (1, '/p');
         INSERT INTO folders VALUES (1, 1, NULL, '');
         INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format, added_time)
             VALUES (1, 1, 'a.jpg', 1, 0, 'jpeg', 0), (2, 1, 'b.jpg', 1, 0, 'jpeg', 0);
         INSERT INTO faces_done VALUES (1, '1:0', 0), (2, '1:0', 2);",
    )
    .unwrap();
    drop(conn);
    let conn = schema::open(&db).unwrap();
    let left = count(
        &conn,
        "SELECT COUNT(*) * 100 + MIN(photo_id) FROM faces_done",
    );
    assert_eq!(left, 102, "only the photo with faces keeps its done marker");
}
