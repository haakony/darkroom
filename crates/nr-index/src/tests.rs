use super::*;
use crate::fixtures::*;
use std::fs;
use std::path::Path;

fn write(dir: &Path, rel: &str, data: &[u8]) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

#[test]
fn formats_from_extensions() {
    assert_eq!(
        Format::from_path(Path::new("a/IMG.JPG")),
        Some(Format::Jpeg)
    );
    assert_eq!(Format::from_path(Path::new("x.HEIC")), Some(Format::Heif));
    assert_eq!(
        Format::from_path(Path::new("x.arw")),
        Some(Format::Raw(RawKind::Tiff))
    );
    assert_eq!(
        Format::from_path(Path::new("x.CR3")),
        Some(Format::Raw(RawKind::Cr3))
    );
    assert_eq!(Format::from_path(Path::new("x.mov")), None);
    assert_eq!(
        Format::from_db("raw", "a.RAF"),
        Some(Format::Raw(RawKind::Raf))
    );
    assert_eq!(Format::from_db("raw", "a.jpg"), None);
}

#[test]
fn scan_finds_photos_and_diff_sees_changes() {
    let d = tempfile::tempdir().unwrap();
    let j = jpeg(&marked(8, 8));
    write(d.path(), "a.jpg", &j);
    write(d.path(), "trip/day 1/b.PNG", &png(&marked(8, 8)));
    write(d.path(), "trip/c.arw", b"not really");
    write(d.path(), ".hidden/d.jpg", &j);
    write(d.path(), "trip/._e.jpg", &j);
    write(d.path(), "notes.txt", b"x");
    write(d.path(), "other root/f.jpg", &j);
    let skip = [d.path().join("other root")];
    let mut found = scan::walk(d.path(), &skip, |_| {});
    found.sort_by(|a, b| (&a.rel_dir, &a.name).cmp(&(&b.rel_dir, &b.name)));
    let names: Vec<_> = found
        .iter()
        .map(|f| (f.rel_dir.as_str(), f.name.as_str()))
        .collect();
    assert_eq!(
        names,
        [("", "a.jpg"), ("trip", "c.arw"), ("trip/day 1", "b.PNG")]
    );
    assert_eq!(found[0].size, j.len() as u64);

    let mut known = scan::Known::new();
    let key = |f: &scan::Found| (f.rel_dir.clone(), f.name.clone());
    known.insert(key(&found[0]), (1, found[0].size, found[0].mtime));
    known.insert(key(&found[1]), (2, found[1].size + 1, found[1].mtime));
    known.insert(("gone".into(), "x.jpg".into()), (3, 1, 1));
    let diff = scan::diff(found, known);
    assert_eq!(diff.new.len(), 1);
    assert_eq!(diff.new[0].name, "b.PNG");
    assert_eq!(diff.changed.len(), 1);
    assert_eq!(diff.changed[0].0, 2);
    assert_eq!(diff.removed, [3]);
}

#[test]
fn metadata_from_exif_with_orientation() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("rot.jpg");
    fs::write(&file, with_exif(&jpeg(&marked(40, 20)), &camera_fields(6))).unwrap();
    let m = meta::read(&file, Format::Jpeg).unwrap();
    assert_eq!((m.width, m.height, m.orientation), (Some(20), Some(40), 6));
    assert_eq!(m.aspect(), 0.5);
    assert_eq!(m.camera.as_deref(), Some("SONY ILCE-7M4"));
    assert_eq!(m.lens.as_deref(), Some("FE 50mm F2.8"));
    let day = meta::days_from_civil(2024, 5, 6);
    assert_eq!(m.capture_time, Some(day * 86_400 + 7 * 3600 + 8 * 60 + 9));
    assert_eq!(
        (m.iso, m.aperture, m.shutter, m.focal),
        (Some(400), Some(2.8), Some(0.004), Some(50.0))
    );
    assert_eq!(m.gps_lat, Some(-33.5));
    assert!((m.gps_lon.unwrap() - 151.21).abs() < 1e-9);
    assert_eq!(meta::days_from_civil(1970, 1, 1), 0);
    assert_eq!(nr_catalog::view::civil_from_days(day), (2024, 5, 6));
}

#[test]
fn metadata_without_exif_still_has_size() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("plain.png");
    fs::write(&file, png(&marked(30, 10))).unwrap();
    let m = meta::read(&file, Format::Png).unwrap();
    assert_eq!((m.width, m.height, m.orientation), (Some(30), Some(10), 1));
    assert_eq!(
        (m.capture_time, m.camera.clone(), m.iso),
        (None, None, None)
    );
    assert_eq!(m.aspect(), 3.0);
    let broken = d.path().join("broken.jpg");
    fs::write(&broken, b"\xFF\xD8garbage").unwrap();
    assert!(decode::load(&broken, Format::Jpeg, 1, THUMB_EDGE).is_err());
}

#[test]
fn decode_applies_orientation_and_shrinks() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("rot.jpg");
    fs::write(
        &file,
        with_exif(&jpeg(&marked(800, 400)), &camera_fields(6)),
    )
    .unwrap();
    let img = decode::load(&file, Format::Jpeg, 6, THUMB_EDGE).unwrap();
    assert_eq!(img.dimensions(), (192, 384));
    // Rotating 90 degrees clockwise moves the red top-left quadrant to the top right.
    assert!(img.get_pixel(150, 40).0[0] > 180);
    assert!(img.get_pixel(40, 40).0[0] < 140);
    let small = decode::load(&file, Format::Jpeg, 1, 2048).unwrap();
    assert_eq!(small.dimensions(), (800, 400));
    assert_eq!(decode::fit(6000, 4000, 384), (384, 256));
}

#[test]
fn raw_preview_found_in_tiff_structure() {
    let d = tempfile::tempdir().unwrap();
    let preview = jpeg(&marked(600, 400));
    let file = d.path().join("fake.arw");
    fs::write(&file, tiff(&camera_fields(8), Some(&preview))).unwrap();
    let (e, bytes) = preview::largest(&file, RawKind::Tiff).unwrap().unwrap();
    assert_eq!((e.width, e.height), (600, 400));
    assert_eq!(bytes, preview);
    let m = meta::read(&file, Format::Raw(RawKind::Tiff)).unwrap();
    assert_eq!(m.orientation, 8);
    assert_eq!(m.camera.as_deref(), Some("SONY ILCE-7M4"));
    let img = decode::load(&file, Format::Raw(RawKind::Tiff), 8, THUMB_EDGE).unwrap();
    assert_eq!(img.dimensions(), (256, 384));
    // Rotating 90 degrees counter-clockwise moves the top-left quadrant to the bottom left.
    assert!(img.get_pixel(40, 340).0[0] > 180);
}

#[test]
fn jpeg_scan_skips_lossless_frames() {
    let baseline = jpeg(&marked(64, 32));
    assert_eq!(preview::jpeg_size(&baseline), Some((64, 32)));
    let mut lossless = baseline.clone();
    let sof = lossless.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    lossless[sof + 1] = 0xC3;
    assert_eq!(preview::jpeg_size(&lossless), None);
    let mut blob = vec![0u8; 100];
    blob.extend_from_slice(&lossless);
    blob.extend_from_slice(&baseline);
    let found = preview::scan_for_jpegs(&blob);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].offset as usize, 100 + lossless.len());
}

#[test]
fn jpeg_scan_skips_chance_headers_in_raw_data() {
    // As in a CR3's raw data: FF D8 FF then a "frame" of 56-bit samples, 11313x4700.
    let fake = [
        0xFF, 0xD8, 0xFF, 0xC1, 0x00, 0x11, 56, 0x12, 0x5C, 0x2C, 0x31, 225, 0, 0, 0,
    ];
    assert_eq!(preview::jpeg_size(&fake), None);
    let mut wrong_len = jpeg(&marked(64, 32));
    let sof = wrong_len
        .windows(2)
        .position(|w| w == [0xFF, 0xC0])
        .unwrap();
    wrong_len[sof + 3] += 1;
    assert_eq!(
        preview::jpeg_size(&wrong_len),
        None,
        "frame length must fit"
    );
    let real = jpeg(&marked(64, 32));
    let blob = [&fake[..], &real].concat();
    let found = preview::scan_for_jpegs(&blob);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].offset, found[0].width), (fake.len() as u64, 64));
}

#[test]
fn thumb_store_keeps_versions_and_failures() {
    let d = tempfile::tempdir().unwrap();
    let s = store::ThumbStore::open(d.path()).unwrap();
    assert_eq!(s.get(5).unwrap(), None);
    s.put(5, 0, Some(b"jpeg0")).unwrap();
    s.put(5, 1, Some(b"jpeg1")).unwrap();
    s.put(22, 0, None).unwrap();
    assert_eq!(s.get(5).unwrap(), Some((1, Some(b"jpeg1".to_vec()))));
    assert_eq!(s.get(22).unwrap(), Some((0, None)));
    let v = s.versions().unwrap();
    assert_eq!((v.len(), v[&5], v[&22]), (2, 1, 0));
    s.remove(&[5]).unwrap();
    assert_eq!(s.get(5).unwrap(), None);
    drop(s);
    let again = store::ThumbStore::open(d.path()).unwrap();
    assert_eq!(again.get(22).unwrap(), Some((0, None)));
}

#[test]
fn tier_cache_evicts_oldest_beyond_cap() {
    let d = tempfile::tempdir().unwrap();
    let c = cache::TierCache::open(d.path(), 1000).unwrap();
    c.put(2048, 1, 0, &[1; 400]).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let p = d.path().join("2048/01/1_0.jpg");
    fs::File::options()
        .append(true)
        .open(&p)
        .unwrap()
        .set_modified(old)
        .unwrap();
    c.put(2048, 2, 0, &[2; 400]).unwrap();
    assert_eq!(c.get(2048, 1, 0).map(|v| v.len()), Some(400));
    let p2 = d.path().join("2048/02/2_0.jpg");
    fs::File::options()
        .append(true)
        .open(&p2)
        .unwrap()
        .set_modified(old)
        .unwrap();
    c.put(3000, 3, 0, &[3; 400]).unwrap();
    assert!(c.used() <= 800);
    assert_eq!(c.get(2048, 2, 0), None);
    assert!(c.get(2048, 1, 0).is_some() && c.get(3000, 3, 0).is_some());
    assert_eq!(c.get(2048, 1, 1), None);
}
