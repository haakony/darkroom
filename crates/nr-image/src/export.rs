//! Export helpers: file names from tokens, never-overwrite file creation, and the EXIF
//! block copied from the source.

use anyhow::{Context, Result};
use exif::{Field, In, Tag};
use std::fs::File;
use std::path::{Path, PathBuf};

/// Expands `{name}`, `{seq}` and `{date}` in `template`; the result is safe as one
/// file name (no separators or reserved characters) and never empty.
pub fn file_stem(template: &str, name: &str, seq: usize, total: usize, date: &str) -> String {
    let width = total.to_string().len().max(3);
    let s = template
        .replace("{name}", name)
        .replace("{seq}", &format!("{seq:0width$}"))
        .replace("{date}", date);
    let clean: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let clean = clean.trim().trim_matches('.').trim().to_string();
    if clean.is_empty() {
        format!("export_{seq:0width$}")
    } else {
        clean.chars().take(200).collect()
    }
}

/// `YYYY-MM-DD` of a Unix time (UTC; capture times are stored as local wall time).
pub fn date(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Creates `folder/stem.ext`, or `stem-2.ext`, `stem-3.ext`... when taken; never
/// replaces an existing file.
pub fn create_new(folder: &Path, stem: &str, ext: &str) -> Result<(PathBuf, File)> {
    for n in 1..100_000 {
        let name = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let path = folder.join(name);
        match File::options().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("cannot create {}", path.display())),
        }
    }
    anyhow::bail!("no free file name for {stem}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Metadata {
    All,
    Copyright,
    None,
}

/// The source's EXIF as a TIFF block for the exported file: everything (`All`) or just
/// artist and copyright; orientation is reset since pixels are written upright.
pub fn exif_block(src: &Path, mode: Metadata) -> Option<Vec<u8>> {
    if mode == Metadata::None {
        return None;
    }
    let file = File::open(src).ok()?;
    let ex = exif::Reader::new()
        .read_from_container(&mut std::io::BufReader::new(file))
        .ok()?;
    let skip = [
        Tag::Orientation,
        Tag::MakerNote,
        Tag::PixelXDimension,
        Tag::PixelYDimension,
        Tag::ImageWidth,
        Tag::ImageLength,
        Tag::Compression,
        Tag::StripOffsets,
        Tag::StripByteCounts,
        Tag::RowsPerStrip,
        Tag::BitsPerSample,
        Tag::SamplesPerPixel,
        Tag::PhotometricInterpretation,
        Tag::PlanarConfiguration,
        Tag::ColorSpace,
        Tag::InteroperabilityIndex,
    ];
    // NewSubfileType and SubfileType have no named constant.
    let sub = |t: Tag| matches!(t.number(), 0xFE | 0xFF);
    let keep = |f: &&Field| {
        f.ifd_num == In::PRIMARY
            && match mode {
                Metadata::Copyright => matches!(f.tag, Tag::Artist | Tag::Copyright),
                _ => !skip.contains(&f.tag) && !sub(f.tag) && f.tag.number() < 0xC000,
            }
    };
    let fields: Vec<&Field> = ex.fields().filter(keep).collect();
    if fields.is_empty() {
        return None;
    }
    let mut w = exif::experimental::Writer::new();
    for f in &fields {
        w.push_field(f);
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    w.write(&mut buf, false).ok()?;
    Some(buf.into_inner())
}
