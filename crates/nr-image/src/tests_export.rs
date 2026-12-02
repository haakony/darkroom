use crate::Rgbf;
use crate::export::{Metadata, create_new, date, exif_block, file_stem};
use crate::output::{OutFormat, base64, encode, encode_jpeg, histogram, srgb_icc};
use exif::{Field, In, Tag, Value};
use image::{Rgb, RgbImage};

#[test]
fn naming_tokens_expand_and_sanitise() {
    assert_eq!(file_stem("{name}", "IMG_1", 1, 5, "2024-05-01"), "IMG_1");
    assert_eq!(file_stem("{name}_{seq}", "IMG_1", 7, 5, ""), "IMG_1_007");
    assert_eq!(
        file_stem("{date}_{seq}", "x", 12, 1500, "2024-05-01"),
        "2024-05-01_0012"
    );
    assert_eq!(file_stem("trip/{name}:*", "a", 1, 1, ""), "trip_a__");
    assert_eq!(file_stem("..", "a", 3, 1, ""), "export_003");
    assert_eq!(file_stem("../../{name}", "evil", 1, 1, ""), "_.._evil");
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(1_717_243_200), "2024-06-01");
}

#[test]
fn create_new_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.jpg"), b"keep").unwrap();
    let (p2, _) = create_new(dir.path(), "a", "jpg").unwrap();
    let (p3, _) = create_new(dir.path(), "a", "jpg").unwrap();
    assert_eq!(p2.file_name().unwrap(), "a-2.jpg");
    assert_eq!(p3.file_name().unwrap(), "a-3.jpg");
    assert_eq!(std::fs::read(dir.path().join("a.jpg")).unwrap(), b"keep");
    let (p1, _) = create_new(dir.path(), "b", "png").unwrap();
    assert_eq!(p1.file_name().unwrap(), "b.png");
}

fn exif_with(fields: &[Field]) -> Vec<u8> {
    let mut w = exif::experimental::Writer::new();
    for f in fields {
        w.push_field(f);
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    w.write(&mut buf, false).unwrap();
    buf.into_inner()
}

fn ascii(tag: Tag, s: &str) -> Field {
    Field {
        tag,
        ifd_num: In::PRIMARY,
        value: Value::Ascii(vec![s.as_bytes().to_vec()]),
    }
}

#[test]
fn exports_embed_the_profile_and_chosen_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let img = RgbImage::from_pixel(8, 6, Rgb([10, 200, 30]));
    let src_exif = exif_with(&[
        ascii(Tag::Make, "Cam"),
        ascii(Tag::Copyright, "Me"),
        Field {
            tag: Tag::Orientation,
            ifd_num: In::PRIMARY,
            value: Value::Short(vec![6]),
        },
    ]);
    let src = dir.path().join("src.jpg");
    std::fs::write(&src, encode_jpeg(&img, 90, false, Some(src_exif)).unwrap()).unwrap();

    let read = |bytes: &[u8]| {
        exif::Reader::new()
            .read_from_container(&mut std::io::Cursor::new(bytes))
            .ok()
    };
    let all = exif_block(&src, Metadata::All).unwrap();
    let rgbf = Rgbf {
        w: 8,
        h: 6,
        px: img
            .pixels()
            .map(|p| p.0.map(|v| v as f32 / 255.0))
            .collect(),
    };
    let jpeg = encode(&rgbf, OutFormat::Jpeg, 90, Some(all)).unwrap();
    let ex = read(&jpeg).unwrap();
    assert!(ex.get_field(Tag::Make, In::PRIMARY).is_some());
    assert!(ex.get_field(Tag::Orientation, In::PRIMARY).is_none());
    assert!(memchr::memmem::find(&jpeg, b"ICC_PROFILE").is_some());

    let cr = exif_block(&src, Metadata::Copyright).unwrap();
    let png = encode(&rgbf, OutFormat::Png, 90, Some(cr)).unwrap();
    let ex = read(&png).unwrap();
    assert!(ex.get_field(Tag::Copyright, In::PRIMARY).is_some());
    assert!(ex.get_field(Tag::Make, In::PRIMARY).is_none());
    assert!(memchr::memmem::find(&png, b"iCCP").is_some());
    assert!(exif_block(&src, Metadata::None).is_none());

    let tiff = encode(&rgbf, OutFormat::Tiff, 90, None).unwrap();
    let back = image::load_from_memory(&tiff).unwrap();
    assert_eq!(back.color(), image::ColorType::Rgb16);
    assert_eq!(back.to_rgb8().get_pixel(3, 3), &Rgb([10, 200, 30]));
    assert!(srgb_icc().len() > 200);
}

#[test]
fn histogram_and_base64() {
    let img = RgbImage::from_fn(4, 4, |x, _| Rgb([if x < 2 { 0 } else { 255 }, 128, 0]));
    let h = histogram(&img);
    assert_eq!(h.len(), 384);
    let bin =
        |c: usize, i: usize| u16::from_le_bytes([h[(c * 64 + i) * 2], h[(c * 64 + i) * 2 + 1]]);
    assert_eq!((bin(0, 0), bin(0, 63)), (32767, 32767));
    assert_eq!((bin(1, 32), bin(2, 0)), (65535, 65535));
    assert_eq!(base64(b"Man"), "TWFu");
    assert_eq!(base64(b"Ma"), "TWE=");
    assert_eq!(base64(b"M"), "TQ==");
}
