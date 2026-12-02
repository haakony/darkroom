//! Capture metadata from EXIF, whatever container it sits in.

use crate::{Format, RawKind, preview};
use anyhow::Result;
use exif::{Context, In, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// Pixel size as displayed, after orientation.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// EXIF orientation still to apply when decoding (HEIF decoders apply their own).
    pub orientation: u16,
    /// Camera-local wall-clock seconds stored as if UTC.
    pub capture_time: Option<i64>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub aperture: Option<f64>,
    pub shutter: Option<f64>,
    pub focal: Option<f64>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
}

impl Meta {
    /// Width over height as displayed; 1.5 when the size is unknown.
    pub fn aspect(&self) -> f32 {
        match (self.width, self.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => w as f32 / h as f32,
            _ => 1.5,
        }
    }
}

/// EXIF values by (is GPS, tag number), gathered from one or more TIFF blocks.
#[derive(Default)]
pub struct Tags(HashMap<(bool, u16), Value>);

impl Tags {
    fn add(&mut self, exif: &exif::Exif, all_gps: bool) {
        for f in exif.fields().filter(|f| f.ifd_num == In::PRIMARY) {
            let gps = all_gps || f.tag.context() == Context::Gps;
            self.0
                .entry((gps, f.tag.number()))
                .or_insert_with(|| f.value.clone());
        }
    }
    fn uint(&self, tag: u16) -> Option<u32> {
        self.0.get(&(false, tag))?.get_uint(0)
    }
    fn real(&self, tag: u16) -> Option<f64> {
        let v = match self.0.get(&(false, tag))? {
            Value::Rational(r) => r.first()?.to_f64(),
            Value::SRational(r) => r.first()?.to_f64(),
            v => v.get_uint(0)? as f64,
        };
        (v.is_finite() && v > 0.0).then_some(v)
    }
    fn text(&self, tag: u16) -> Option<String> {
        let Value::Ascii(v) = self.0.get(&(false, tag))? else {
            return None;
        };
        let s = String::from_utf8_lossy(v.first()?);
        let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        (!s.is_empty()).then(|| s.to_owned())
    }
    fn gps(&self, value: u16, sign: u16, negative: u8) -> Option<f64> {
        let Value::Rational(r) = self.0.get(&(true, value))? else {
            return None;
        };
        let d = r
            .iter()
            .take(3)
            .zip([1.0, 60.0, 3600.0])
            .map(|(r, s)| r.to_f64() / s)
            .sum::<f64>();
        let neg = matches!(self.0.get(&(true, sign)), Some(Value::Ascii(a))
            if a.first().and_then(|s| s.first()) == Some(&negative));
        (d.is_finite() && d.abs() <= 180.0).then_some(if neg { -d } else { d })
    }

    fn to_meta(&self, stored_size: Option<(u32, u32)>, apply_orientation: bool) -> Meta {
        let orientation = match self.uint(0x0112) {
            Some(o @ 1..=8) if apply_orientation => o as u16,
            _ => 1,
        };
        let exif_size = self.uint(0xA002).zip(self.uint(0xA003));
        let (w, h) = match stored_size.or(exif_size) {
            Some((w, h)) if orientation >= 5 => (Some(h), Some(w)),
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let time = [0x9003, 0x9004, 0x0132]
            .into_iter()
            .find_map(|t| match self.0.get(&(false, t)) {
                Some(Value::Ascii(a)) => exif::DateTime::from_ascii(a.first()?).ok(),
                _ => None,
            })
            .map(|d| {
                days_from_civil(d.year as i64, d.month as u32, d.day as u32) * 86_400
                    + d.hour as i64 * 3600
                    + d.minute as i64 * 60
                    + d.second as i64
            });
        Meta {
            width: w,
            height: h,
            orientation,
            capture_time: time,
            camera: camera(self.text(0x010F), self.text(0x0110)),
            lens: self.text(0xA434),
            iso: self.uint(0x8827).filter(|&i| i > 0),
            aperture: self.real(0x829D),
            shutter: self.real(0x829A),
            focal: self.real(0x920A),
            gps_lat: self.gps(2, 1, b'S'),
            gps_lon: self.gps(4, 3, b'W'),
        }
    }
}

/// "Make Model", unless the model already starts with the make's first word.
fn camera(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model)) => {
            let first = make.split_whitespace().next().unwrap_or("").to_lowercase();
            if model.to_lowercase().starts_with(&first) {
                Some(model)
            } else {
                Some(format!("{make} {model}"))
            }
        }
        (make, model) => model.or(make),
    }
}

/// Reads metadata; files without EXIF still get their pixel size where it is cheap.
pub fn read(path: &Path, format: Format) -> Result<Meta> {
    let mut tags = Tags::default();
    let stored = match format {
        Format::Jpeg | Format::Png | Format::Tiff => image::ImageReader::open(path)?
            .with_guessed_format()?
            .into_dimensions()
            .ok(),
        _ => None,
    };
    let exif = exif::Reader::new();
    match format {
        Format::Jpeg | Format::Png | Format::Heif => {
            let mut r = BufReader::new(File::open(path)?);
            if let Ok(e) = exif.read_from_container(&mut r) {
                tags.add(&e, false);
            }
        }
        Format::Tiff | Format::Raw(RawKind::Tiff) => {
            if let Some(e) = read_tiff_exif(path)? {
                tags.add(&e, false);
            }
        }
        Format::Raw(RawKind::Cr3) => read_cr3(path, &mut tags)?,
        Format::Raw(RawKind::Raf) => {}
    }
    if matches!(format, Format::Raw(_))
        && tags.0.is_empty()
        && let Some((_, jpeg)) = preview::largest(path, raw_kind(format))?
        && let Ok(e) = exif.read_from_container(&mut Cursor::new(jpeg))
    {
        tags.add(&e, false);
    }
    let mut meta = tags.to_meta(stored, format != Format::Heif);
    if format == Format::Heif {
        heif_size(path, &mut meta);
    }
    Ok(meta)
}

fn raw_kind(f: Format) -> RawKind {
    match f {
        Format::Raw(k) => k,
        _ => RawKind::Tiff,
    }
}

#[cfg(feature = "heif")]
fn heif_size(path: &Path, meta: &mut Meta) {
    let Some(p) = path.to_str() else { return };
    if let Ok(h) = libheif_rs::HeifContext::read_from_file(p).and_then(|c| c.primary_image_handle())
    {
        (meta.width, meta.height) = (Some(h.width()), Some(h.height()));
    }
}

#[cfg(not(feature = "heif"))]
fn heif_size(_: &Path, _: &mut Meta) {}

/// Bytes of a TIFF-structured file read for its EXIF; IFDs nearly always come first.
const TIFF_HEAD: u64 = 2 << 20;

/// EXIF from TIFF-structured files, accepting the RW2 and ORF header variants.
fn read_tiff_exif(path: &Path) -> Result<Option<exif::Exif>> {
    let mut buf = Vec::new();
    File::open(path)?.take(TIFF_HEAD).read_to_end(&mut buf)?;
    if buf.len() < 8 {
        return Ok(None);
    }
    match &buf[..2] {
        b"II" => buf[2..4].copy_from_slice(&[42, 0]),
        b"MM" => buf[2..4].copy_from_slice(&[0, 42]),
        _ => return Ok(None),
    }
    let mut r = exif::Reader::new();
    r.continue_on_error(true);
    Ok(match r.read_raw(buf) {
        Ok(e) => Some(e),
        Err(exif::Error::PartialResult(p)) => Some(p.into_inner().0),
        Err(_) => None,
    })
}

/// Canon CR3 keeps IFD0, the EXIF IFD and the GPS IFD as separate TIFF blocks
/// in boxes named CMT1, CMT2 and CMT4 near the start of the file.
fn read_cr3(path: &Path, tags: &mut Tags) -> Result<()> {
    let mut head = Vec::new();
    File::open(path)?.take(1 << 20).read_to_end(&mut head)?;
    for (name, gps) in [(b"CMT1", false), (b"CMT2", false), (b"CMT4", true)] {
        let Some(at) = memchr::memmem::find(&head, name) else {
            continue;
        };
        let Some(size) = at.checked_sub(4).map(|s| &head[s..at]) else {
            continue;
        };
        let size = u32::from_be_bytes(size.try_into()?) as usize;
        let (start, end) = (at + 4, (at - 4 + size).min(head.len()));
        if start < end
            && let Ok(e) = exif::Reader::new().read_raw(head[start..end].to_vec())
        {
            tags.add(&e, gps);
        }
    }
    Ok(())
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
