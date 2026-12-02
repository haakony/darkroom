//! Parsers for `.cube` LUT files (1D, 3D, or a 1D shaper followed by a 3D cube) and
//! HaldCLUT images.

use crate::lut::{Lut, Table1, Table3};
use anyhow::{Context, Result, bail};

const MAX_3D: usize = 129;
const MAX_1D: usize = 65536;

fn floats<const N: usize>(parts: &[&str]) -> Result<[f32; N]> {
    if parts.len() != N {
        bail!("expected {N} numbers, found {}", parts.len());
    }
    let mut out = [0.0; N];
    for (o, p) in out.iter_mut().zip(parts) {
        *o = p.parse().with_context(|| format!("not a number: {p}"))?;
    }
    Ok(out)
}

/// Parses a `.cube` file (Adobe/Resolve variants, including `LUT_*_INPUT_RANGE`).
pub fn parse_cube(text: &str) -> Result<Lut> {
    let (mut n1, mut n3) = (0usize, 0usize);
    let (mut min, mut max) = ([0.0f32; 3], [1.0f32; 3]);
    let (mut r1, mut r3) = (None, None);
    let mut title = None;
    let mut rows: Vec<[f32; 3]> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts[0] {
            "TITLE" => {
                title = Some(line[5..].trim().trim_matches('"').to_string());
            }
            "LUT_1D_SIZE" => n1 = floats::<1>(&parts[1..])?[0] as usize,
            "LUT_3D_SIZE" => n3 = floats::<1>(&parts[1..])?[0] as usize,
            "DOMAIN_MIN" => min = floats(&parts[1..])?,
            "DOMAIN_MAX" => max = floats(&parts[1..])?,
            "LUT_1D_INPUT_RANGE" => r1 = Some(floats::<2>(&parts[1..])?),
            "LUT_3D_INPUT_RANGE" => r3 = Some(floats::<2>(&parts[1..])?),
            k if k.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) => {}
            _ => rows.push(floats(&parts)?),
        }
    }
    if n1 == 0 && n3 == 0 {
        bail!("no LUT_1D_SIZE or LUT_3D_SIZE");
    }
    if n1 == 1 || n1 > MAX_1D || n3 == 1 || n3 > MAX_3D {
        bail!("unsupported LUT size");
    }
    if rows.len() != n1 + n3 * n3 * n3 {
        bail!("expected {} rows, found {}", n1 + n3 * n3 * n3, rows.len());
    }
    if (0..3).any(|c| max[c] <= min[c]) {
        bail!("DOMAIN_MAX must exceed DOMAIN_MIN");
    }
    let range = |r: Option<[f32; 2]>| match r {
        Some([lo, hi]) if hi > lo => ([lo; 3], [hi; 3]),
        _ => (min, max),
    };
    let shaper = (n1 > 0).then(|| {
        let (lo, hi) = range(r1);
        Table1 {
            n: n1,
            data: rows[..n1].to_vec(),
            min: lo,
            max: hi,
        }
    });
    let cube = (n3 > 0).then(|| {
        let (lo, hi) = if shaper.is_some() {
            ([0.0; 3], [1.0; 3])
        } else {
            range(r3)
        };
        Table3 {
            n: n3,
            data: rows[n1..].to_vec(),
            min: lo,
            max: hi,
        }
    });
    Ok(Lut {
        title,
        shaper,
        cube,
    })
}

/// Parses a HaldCLUT image: `level`^3 pixels square, a cube of edge `level`^2.
pub fn parse_hald(bytes: &[u8]) -> Result<Lut> {
    let img = image::load_from_memory(bytes).context("not an image")?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let level = (1..=16)
        .find(|l| l * l * l == w)
        .context("not a HaldCLUT size")?;
    if w != h || level < 2 {
        bail!("a HaldCLUT is square with an edge of level^3 pixels");
    }
    let n = level * level;
    let rgb = img.into_rgb32f();
    let data = rgb.pixels().map(|p| p.0).collect::<Vec<_>>();
    if data.len() != n * n * n {
        bail!("HaldCLUT pixel count does not match its level");
    }
    Ok(Lut {
        title: None,
        shaper: None,
        cube: Some(Table3 {
            n,
            data,
            min: [0.0; 3],
            max: [1.0; 3],
        }),
    })
}

/// Parses a LUT file by its name: `.cube` text or a HaldCLUT `.png`/`.tif`.
pub fn parse_file(name: &str, bytes: &[u8]) -> Result<Lut> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".cube") {
        parse_cube(std::str::from_utf8(bytes).context("a .cube file must be text")?)
    } else if lower.ends_with(".png") || lower.ends_with(".tif") || lower.ends_with(".tiff") {
        parse_hald(bytes)
    } else {
        bail!("LUTs are .cube files or HaldCLUT .png images")
    }
}
