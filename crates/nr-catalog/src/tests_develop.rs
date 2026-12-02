use super::tests::fixture;
use super::*;
use serde_json::json;
use std::sync::{Arc, Mutex};

#[test]
fn migration_6_keeps_rows_and_links_from_version_5() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("catalog.db");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        for sql in &schema::MIGRATIONS[..5] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 5;
             INSERT INTO roots VALUES (1, '/p');
             INSERT INTO folders VALUES (1, 1, NULL, '');
             INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
                 added_time, rating, xmp_state) VALUES (7, 1, 'a.jpg', 1, 0, 'jpeg', 5, 4, 2);
             INSERT INTO keywords VALUES (1, NULL, 'cat');
             INSERT INTO photo_keywords VALUES (7, 1);
             INSERT INTO albums VALUES (1, NULL, 'A', 'manual', NULL, 0);
             INSERT INTO album_photos VALUES (1, 7, 1.0);",
        )
        .unwrap();
    }
    let cat = Catalog::open(dir.path()).unwrap();
    let p = cat.photo(7).unwrap().unwrap();
    assert_eq!(
        (p.rating, p.xmp, p.edit_ver, p.master),
        (4, "written", 0, None)
    );
    assert_eq!(p.keywords.len(), 1);
    assert_eq!(p.albums, [1]);
    let fk: bool = cat
        .conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert!(fk);
    let dup = cat.conn.execute(
        "INSERT INTO photos (folder_id, file_name, file_size, file_mtime, format, added_time)
         VALUES (1, 'a.jpg', 1, 0, 'jpeg', 0)",
        [],
    );
    assert!(dup.is_err(), "masters stay unique per folder and name");
}

#[test]
fn edits_history_undo_and_coalescing() {
    let (_d, mut cat) = fixture();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    cat.edits_changed.push(Box::new(move |ids: &[u32]| {
        s.lock().unwrap().extend_from_slice(ids)
    }));
    assert_eq!(cat.edit(1).unwrap(), None);
    let a = r#"{"exposure":1}"#.to_string();
    let b = r#"{"exposure":1.5}"#.to_string();
    let c = r#"{"exposure":1.5,"contrast":20}"#.to_string();
    assert_eq!(
        cat.set_edits(&[(1, Some(a.clone()))], "Exposure").unwrap(),
        [(1, 1)]
    );
    assert_eq!(
        cat.set_edits(&[(1, Some(b.clone()))], "Exposure").unwrap(),
        [(1, 2)]
    );
    assert_eq!(
        cat.set_edits(&[(1, Some(c.clone()))], "Contrast").unwrap(),
        [(1, 3)]
    );
    assert!(
        cat.set_edits(&[(1, Some(c.clone()))], "Contrast")
            .unwrap()
            .is_empty()
    );
    let h = cat.edit_history(1).unwrap();
    let labels: Vec<_> = h.iter().map(|e| (e.n, e.label.as_str())).collect();
    assert_eq!(labels, [(1, "Exposure"), (2, "Contrast")]);
    assert_eq!(cat.history_doc(1, 1).unwrap(), Some(Some(b.clone())));
    assert_eq!(cat.history_doc(1, 9).unwrap(), None);
    assert_eq!(cat.photo(1).unwrap().unwrap().edit_ver, 3);

    let u = cat.undo().unwrap().unwrap();
    assert_eq!((u.kind(), cat.edit(1).unwrap()), ("edit", Some(b.clone())));
    let u = cat.undo().unwrap().unwrap();
    assert_eq!(serde_json::to_value(&u).unwrap(), json!([[1, 5]]));
    assert_eq!(
        cat.edit(1).unwrap(),
        None,
        "the coalesced drag undoes in one step"
    );
    cat.redo().unwrap();
    assert_eq!(cat.edit(1).unwrap(), Some(b));
    assert_eq!(seen.lock().unwrap().len(), 6);
    assert!(cat.set_edits(&[(99, None)], "x").is_err());
}

#[test]
fn batch_edits_undo_together() {
    let (_d, mut cat) = fixture();
    let d = r#"{"vibrance":30}"#.to_string();
    cat.set_edits(&[(2, Some("{}".into()))], "Paste").unwrap();
    let ch = cat
        .set_edits(&[(2, Some(d.clone())), (3, Some(d.clone()))], "Paste")
        .unwrap();
    assert_eq!(ch.len(), 2);
    cat.undo().unwrap();
    assert_eq!(cat.edit(2).unwrap().as_deref(), Some("{}"));
    assert_eq!(cat.edit(3).unwrap(), None);
}

#[test]
fn virtual_copies_share_the_file_but_not_marks_or_edits() {
    let (_d, mut cat) = fixture();
    cat.set_edits(&[(2, Some(r#"{"exposure":1}"#.into()))], "Exposure")
        .unwrap();
    let v = cat.virtual_copy(2).unwrap();
    let (p, c) = (
        cat.photo(2).unwrap().unwrap(),
        cat.photo(v).unwrap().unwrap(),
    );
    assert_eq!((c.path, c.master, c.rating), (p.path, Some(2), 0));
    assert_eq!(cat.edit(v).unwrap(), cat.edit(2).unwrap());
    let vv = cat.virtual_copy(v).unwrap();
    assert_eq!(cat.photo(vv).unwrap().unwrap().master, Some(2));
    assert!(cat.index.row_of.contains_key(&v));
    cat.set_edits(&[(v, None)], "Reset").unwrap();
    assert!(cat.edit(2).unwrap().is_some());
    assert!(cat.remove_virtual(2).is_err());
    cat.remove_virtual(v).unwrap();
    assert!(cat.photo(v).unwrap().is_none() && !cat.index.row_of.contains_key(&v));
}

#[test]
fn presets_and_luts() {
    let (_d, mut cat) = fixture();
    let p = cat
        .create_preset(" Warm ", &json!({"wb": {"temp": 20}}))
        .unwrap();
    assert_eq!(p.name, "Warm");
    assert!(cat.create_preset("", &json!({})).is_err());
    assert!(cat.create_preset("x", &json!(3)).is_err());
    let p2 = cat.update_preset(p.id, Some("Warmer"), None).unwrap();
    assert_eq!(
        (p2.name.as_str(), &p2.doc),
        ("Warmer", &json!({"wb": {"temp": 20}}))
    );
    assert_eq!(cat.presets().unwrap().len(), 1);
    cat.delete_preset(p.id).unwrap();
    assert!(cat.delete_preset(p.id).is_err());

    let luts = cat.luts().unwrap();
    assert_eq!(luts.len(), 6);
    assert!(luts.iter().all(|l| l.kind == "builtin"));
    let (l, new) = cat.add_lut("Mine", "3d", 17, "abc", b"data").unwrap();
    assert!(new && l.id > 6);
    let (again, new) = cat.add_lut("Other name", "3d", 17, "abc", b"data").unwrap();
    assert_eq!((again.id, new), (l.id, false));
    assert_eq!(cat.lut_data(l.id).unwrap().unwrap().data.unwrap(), b"data");
    assert!(cat.delete_lut(1).is_err());
    cat.delete_lut(l.id).unwrap();
    assert!(cat.lut_data(l.id).unwrap().is_none());
}
