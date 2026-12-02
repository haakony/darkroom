//! Decoding into the linear working space: sRGB transfer functions, EXIF orientation
//! on float images, and `load_linear` for every supported format.

use crate::raw::{self, Origin, RawDecoder};
use crate::{Format, Rgbf, decode, resample};
use anyhow::Result;
use image::{DynamicImage, RgbImage};
use rayon::prelude::*;
use std::path::Path;
use std::sync::OnceLock;

pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn table8() -> &'static [f32; 256] {
    static T: OnceLock<[f32; 256]> = OnceLock::new();
    T.get_or_init(|| std::array::from_fn(|i| srgb_to_linear(i as f32 / 255.0)))
}

pub fn from_rgb8(img: &RgbImage) -> Rgbf {
    let t = table8();
    let px = img
        .as_raw()
        .par_chunks_exact(3)
        .map(|p| [t[p[0] as usize], t[p[1] as usize], t[p[2] as usize]])
        .collect();
    Rgbf {
        w: img.width(),
        h: img.height(),
        px,
    }
}

/// Linear floats from any decoded bitmap, keeping 16-bit and float precision.
pub fn from_dynamic(img: DynamicImage) -> Rgbf {
    use image::ColorType::*;
    match img.color() {
        L8 | La8 | Rgb8 | Rgba8 => from_rgb8(&img.into_rgb8()),
        _ => {
            let f = img.into_rgb32f();
            let lin = |v: f32| srgb_to_linear(v.clamp(0.0, 1.0));
            let px = f
                .as_raw()
                .par_chunks_exact(3)
                .map(|p| [lin(p[0]), lin(p[1]), lin(p[2])])
                .collect();
            Rgbf {
                w: f.width(),
                h: f.height(),
                px,
            }
        }
    }
}

/// Applies an EXIF orientation (1..8) to a float image.
pub fn orient(img: Rgbf, o: u16) -> Rgbf {
    let (w, h) = (img.w as usize, img.h as usize);
    let swap = matches!(o, 5..=8);
    let (ow, oh) = if swap { (h, w) } else { (w, h) };
    if !(2..=8).contains(&o) {
        return img;
    }
    let mut px = vec![[0.0f32; 3]; w * h];
    px.par_chunks_mut(ow).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let (sx, sy) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            *out = img.px[sy * w + sx];
        }
    });
    Rgbf {
        w: ow as u32,
        h: oh as u32,
        px,
    }
}

/// A decode in the linear working space, upright, plus the full-resolution size it
/// was shrunk from (crop and sharpening are specified against that size).
pub struct Linear {
    pub img: Rgbf,
    pub full: (u32, u32),
    pub origin: Origin,
}

/// Decodes `path` into linear floats with the long edge at most `max_edge`.
pub fn load_linear(
    path: &Path,
    format: Format,
    orientation: u16,
    max_edge: u32,
    raw_dec: &dyn RawDecoder,
) -> Result<Linear> {
    let (img, origin) = match format {
        Format::Jpeg | Format::Png | Format::Tiff => {
            let mut r = image::ImageReader::open(path)?.with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(3 << 30);
            r.limits(limits);
            (from_dynamic(r.decode()?), Origin::Bitmap)
        }
        Format::Heif => (from_dynamic(decode::heif(path)?), Origin::Bitmap),
        Format::Raw(kind) => raw::decode(path, kind, raw_dec)?,
    };
    let full = (img.w, img.h);
    let (w, h) = decode::fit(img.w, img.h, max_edge);
    let img = if (w, h) == (img.w, img.h) {
        img
    } else {
        resample::resize(&img, w, h)
    };
    let img = orient(img, orientation);
    let full = if matches!(orientation, 5..=8) {
        (full.1, full.0)
    } else {
        full
    };
    Ok(Linear { img, full, origin })
}
