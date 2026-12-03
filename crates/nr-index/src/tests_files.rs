use crate::fixtures::*;
use crate::relink;
use crate::tests_rig::*;
use nr_catalog::MarkChange;
use nr_catalog::index::Flag;
use std::fs;

const LR_SIDECAR: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   xmp:Rating="4"
   xmp:Label="Green"
   crs:Exposure2012="+0.50">
   <dc:subject><rdf:Bag><rdf:li>Norway</rdf:li><rdf:li>places</rdf:li></rdf:Bag></dc:subject>
   <lr:hierarchicalSubject><rdf:Bag><rdf:li>places|Norway</rdf:li></rdf:Bag></lr:hierarchicalSubject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;

const DT_SIDECAR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
   xmp:Rating="-1">
   <dc:subject><rdf:Bag><rdf:li>cat</rdf:li></rdf:Bag></dc:subject>
   <lr:hierarchicalSubject><rdf:Bag><rdf:li>animals|cat</rdf:li></rdf:Bag></lr:hierarchicalSubject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;

#[test]
fn import_reads_lightroom_and_darktable_sidecars() {
    let r = rig(false, None);
    r.put("IMG_1.ARW", &raw());
    r.put("IMG_1.JPG", &jpeg(&marked(30, 20)));
    let lr = r.put("IMG_1.xmp", LR_SIDECAR.as_bytes());
    r.put("IMG_1.JPG.xmp", DT_SIDECAR.as_bytes());
    r.put("plain.jpg", &jpeg(&marked(10, 10)));
    r.index();

    let arw = r.info(r.id("IMG_1.ARW"));
    assert_eq!(
        (arw.rating, arw.label, arw.flag, arw.xmp),
        (4, 3, Flag::None, "read")
    );
    assert_eq!(r.keywords(arw.id), ["places|Norway"]);
    let jpg = r.info(r.id("IMG_1.JPG"));
    assert_eq!((jpg.flag, jpg.rating, jpg.xmp), (Flag::Reject, 0, "read"));
    assert_eq!(r.keywords(jpg.id), ["animals|cat"]);
    let plain = r.info(r.id("plain"));
    assert_eq!((plain.rating, plain.xmp), (0, "none"));

    // Another app edits the sidecar later; a rescan takes its change.
    fs::write(
        &lr,
        LR_SIDECAR.replace("xmp:Rating=\"4\"", "xmp:Rating=\"2\""),
    )
    .unwrap();
    touch(&lr, 5);
    r.index();
    let arw = r.info(arw.id);
    assert_eq!((arw.rating, arw.label), (2, 3));
    let row = r.cat.lock().unwrap().index.row_of[&arw.id] as usize;
    assert_eq!(r.cat.lock().unwrap().index.marks[row].rating(), 2);
    assert_eq!(
        files(&r.photos, ".xmp"),
        ["IMG_1.JPG.xmp", "IMG_1.xmp"],
        "reading never writes"
    );
}

#[test]
fn missing_files_keep_their_rows_and_moves_reattach() {
    let r = rig(false, None);
    let a = r.put("2024/a.jpg", &dated_jpeg(40));
    r.put("2024/b.jpg", &jpeg(&marked(20, 20)));
    r.index();
    let id = r.id("a.jpg");
    let five = MarkChange {
        rating: Some(5),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[id], &five).unwrap();
    r.tag(id, "trips|Oslo");

    fs::remove_file(&a).unwrap();
    r.index();
    let info = r.info(id);
    assert!(info.missing);
    assert_eq!(info.rating, 5);
    assert_eq!(r.ids("", Some(true)), [id]);
    assert_eq!(r.ids("", Some(false)).len(), 1);
    assert_eq!(r.ids("", None).len(), 2);

    // The same file turns up in another folder: same row, marks and keywords kept.
    r.put("moved here/a.jpg", &dated_jpeg(40));
    r.index();
    let info = r.info(id);
    assert!(!info.missing);
    let moved = std::path::Path::new(&info.path);
    assert!(moved.ends_with("moved here/a.jpg"), "{}", info.path);
    assert_eq!(info.rating, 5);
    assert_eq!(r.keywords(id), ["trips|Oslo"]);
    assert_eq!(r.ids("", None).len(), 2);
    assert!(r.ids("", Some(true)).is_empty());
    assert_eq!(
        r.ids("moved here", None),
        [id],
        "the index knows the new folder"
    );

    // Gone and back in the same place.
    let b = r.photos.join("2024/b.jpg");
    let bytes = fs::read(&b).unwrap();
    fs::remove_file(&b).unwrap();
    r.index();
    assert!(r.info(r.id("b.jpg")).missing);
    fs::write(&b, bytes).unwrap();
    r.index();
    assert!(!r.info(r.id("b.jpg")).missing);
}

#[test]
fn a_vanished_root_marks_its_photos_missing_until_relinked() {
    let r = rig(false, None);
    r.put("a.jpg", &dated_jpeg(40));
    r.put("sub/b.jpg", &jpeg(&marked(20, 20)));
    r.index();
    let id = r.id("a.jpg");
    let two = MarkChange {
        rating: Some(2),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[id], &two).unwrap();
    let moved = r.dir.path().join("elsewhere");
    fs::rename(&r.photos, &moved).unwrap();
    r.index();
    assert_eq!(r.ids("", Some(true)).len(), 2);

    let mut cat = r.cat.lock().unwrap();
    let bad = relink::relink_root(&mut cat, r.root, "/no/such/place").unwrap();
    assert!(bad.is_err());
    let p = relink::relink_root(&mut cat, r.root, moved.to_str().unwrap())
        .unwrap()
        .unwrap();
    assert!(p.ends_with("elsewhere"));
    drop(cat);
    r.index();
    assert!(r.ids("", Some(true)).is_empty());
    let info = r.info(id);
    assert_eq!((info.rating, info.missing), (2, false));
    assert!(info.path.contains("elsewhere"));
}

#[test]
fn relink_one_photo_and_forget_missing() {
    let r = rig(false, None);
    let a = r.put("a.jpg", &jpeg(&marked(20, 20)));
    r.put("b.jpg", &jpeg(&marked(30, 20)));
    let c = r.put("c.jpg", &jpeg(&marked(40, 20)));
    r.index();
    let (ia, ib, ic) = (r.id("a.jpg"), r.id("b.jpg"), r.id("c.jpg"));
    fs::rename(&a, r.photos.join("renamed.jpg")).unwrap();
    fs::remove_file(&c).unwrap();
    r.index();
    let mut missing = r.ids("", Some(true));
    missing.sort();
    let mut want = [ia, ic];
    want.sort();
    assert_eq!(missing, want);

    let outside = r.dir.path().join("outside.jpg");
    fs::write(&outside, jpeg(&marked(8, 8))).unwrap();
    let new_photo = r.id("renamed.jpg");
    let mut cat = r.cat.lock().unwrap();
    for (path, msg) in [
        (
            outside.to_str().unwrap().to_owned(),
            "not inside a library folder",
        ),
        ("/no/such.jpg".to_owned(), "file not found"),
        (
            r.photos.join("renamed.jpg").to_string_lossy().into_owned(),
            "already in the catalog",
        ),
    ] {
        let e = relink::relink_photo(&mut cat, ia, &path)
            .unwrap()
            .unwrap_err();
        assert!(e.0.contains(msg), "{e}");
    }
    let target = r.photos.join("sub/again.jpg");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, jpeg(&marked(20, 20))).unwrap();
    let (root, rel) = relink::relink_photo(&mut cat, ia, target.to_str().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!((root, rel.as_str()), (r.root, "sub"));
    drop(cat);
    let info = r.info(ia);
    assert_eq!(
        (info.file_name.as_str(), info.missing, info.thumb_ver),
        ("again.jpg", false, 1)
    );
    assert_eq!(r.ids("again", None), [ia]);

    // Forgetting: only missing rows go; a stack topped by one gets a new top.
    let cat = r.cat.lock().unwrap();
    cat.conn
        .execute_batch(&format!(
            "INSERT INTO stacks (id, top_photo) VALUES (1, {ic});
             UPDATE photos SET stack_id = 1 WHERE id IN ({ic}, {ib}, {new_photo});"
        ))
        .unwrap();
    drop(cat);
    let gone = relink::forget_missing(&mut r.cat.lock().unwrap(), &r.images, &[ib, ic, new_photo])
        .unwrap();
    assert_eq!(gone, [ic]);
    assert_eq!(r.ids("", None).len(), 3);
    let top: u32 = r
        .cat
        .lock()
        .unwrap()
        .conn
        .query_row("SELECT top_photo FROM stacks", [], |x| x.get(0))
        .unwrap();
    assert_eq!(top, ib);

    // A stack left with one photo dissolves (org's photos_leave_stack trigger).
    fs::remove_file(r.photos.join("b.jpg")).unwrap();
    r.index();
    let gone = relink::forget_missing(&mut r.cat.lock().unwrap(), &r.images, &[ib]).unwrap();
    assert_eq!(gone, [ib]);
    let stacks: i64 = r
        .cat
        .lock()
        .unwrap()
        .conn
        .query_row("SELECT COUNT(*) FROM stacks", [], |x| x.get(0))
        .unwrap();
    assert_eq!(stacks, 0);
}
