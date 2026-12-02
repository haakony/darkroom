//! Tiny photos generated in code for tests: JPEGs with and without EXIF, and a
//! TIFF-structured fake RAW holding an embedded preview.

use exif::{Field, In, Rational, Tag, Value};
use image::{Rgb, RgbImage};
use std::io::Cursor;

pub const RED: Rgb<u8> = Rgb([220, 20, 20]);
pub const GREY: Rgb<u8> = Rgb([100, 100, 100]);

/// A `w`x`h` image, grey with a red top-left quadrant, so rotations are visible.
pub fn marked(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| if x < w / 2 && y < h / 2 { RED } else { GREY })
}

pub fn jpeg(img: &RgbImage) -> Vec<u8> {
    crate::decode::encode_jpeg(img, 95).unwrap()
}

pub fn png(img: &RgbImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn ascii(tag: Tag, s: &str) -> Field {
    field(tag, Value::Ascii(vec![s.as_bytes().to_vec()]))
}

fn field(tag: Tag, value: Value) -> Field {
    Field {
        tag,
        ifd_num: In::PRIMARY,
        value,
    }
}

fn rat(parts: &[(u32, u32)]) -> Value {
    Value::Rational(
        parts
            .iter()
            .map(|&(num, denom)| Rational { num, denom })
            .collect(),
    )
}

/// Camera fields as a Sony body would write them, with the given orientation.
pub fn camera_fields(orientation: u16) -> Vec<Field> {
    vec![
        ascii(Tag::Make, "SONY"),
        ascii(Tag::Model, "ILCE-7M4"),
        field(Tag::Orientation, Value::Short(vec![orientation])),
        ascii(Tag::DateTimeOriginal, "2024:05:06 07:08:09"),
        field(Tag::ExposureTime, rat(&[(1, 250)])),
        field(Tag::FNumber, rat(&[(28, 10)])),
        field(Tag::PhotographicSensitivity, Value::Short(vec![400])),
        field(Tag::FocalLength, rat(&[(50, 1)])),
        ascii(Tag::LensModel, "FE 50mm F2.8"),
        ascii(Tag::GPSLatitudeRef, "S"),
        field(Tag::GPSLatitude, rat(&[(33, 1), (30, 1), (0, 1)])),
        ascii(Tag::GPSLongitudeRef, "E"),
        field(Tag::GPSLongitude, rat(&[(151, 1), (12, 1), (36, 1)])),
    ]
}

/// A TIFF file with `fields` in IFD0 and, if given, `preview` as its JPEG.
pub fn tiff(fields: &[Field], preview: Option<&[u8]>) -> Vec<u8> {
    let mut w = exif::experimental::Writer::new();
    for f in fields {
        w.push_field(f);
    }
    if let Some(p) = preview {
        w.set_jpeg(p, In::PRIMARY);
    }
    let mut out = Cursor::new(Vec::new());
    w.write(&mut out, true).unwrap();
    out.into_inner()
}

/// `jpeg` with an EXIF APP1 segment holding `fields`.
pub fn with_exif(jpeg: &[u8], fields: &[Field]) -> Vec<u8> {
    let blob = tiff(fields, None);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((blob.len() + 8) as u16).to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&blob);
    out.extend_from_slice(&jpeg[2..]);
    out
}
