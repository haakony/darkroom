//! Decodes any supported photo to an upright RGB image no larger than a given edge.

use crate::{Format, RawKind, preview};
use anyhow::{Context, Result, anyhow};
use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, RgbImage, metadata::Orientation};
use std::path::Path;

/// Decodes `path`, shrinks it so its long edge is at most `max_edge` (never enlarging)
/// and applies `orientation`, the EXIF value still owed by the decoder.
pub fn load(path: &Path, format: Format, orientation: u16, max_edge: u32) -> Result<RgbImage> {
    let img = match format {
        Format::Jpeg | Format::Png | Format::Tiff => {
            let mut r = image::ImageReader::open(path)?.with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(3 << 30);
            r.limits(limits);
            r.decode()?
        }
        Format::Heif => heif(path)?,
        Format::Raw(kind) => raw(path, kind)?,
    };
    let mut img = DynamicImage::ImageRgb8(shrink(to_rgb8(img), max_edge)?);
    if let Some(o) = Orientation::from_exif(orientation as u8) {
        img.apply_orientation(o);
    }
    Ok(img.into_rgb8())
}

fn to_rgb8(img: DynamicImage) -> RgbImage {
    match img {
        DynamicImage::ImageRgb8(i) => i,
        other => other.to_rgb8(),
    }
}

/// Embedded previews smaller than this are not used; the sensor data is developed instead.
pub const MIN_PREVIEW_EDGE: u32 = 384;

/// The embedded preview when it is at least thumbnail size, otherwise a full
/// development of the sensor data (slow, but some phone DNGs carry no usable preview).
fn raw(path: &Path, kind: RawKind) -> Result<DynamicImage> {
    if let Some((e, jpeg)) = preview::largest(path, kind)?
        && e.long_edge() >= MIN_PREVIEW_EDGE
    {
        return Ok(image::load_from_memory_with_format(
            &jpeg,
            image::ImageFormat::Jpeg,
        )?);
    }
    rawler::analyze::raw_to_srgb(path, &rawler::decoders::RawDecodeParams::default())
        .map_err(|e| anyhow!("no usable preview, and RAW decode failed: {e}"))
}

#[cfg(feature = "heif")]
pub fn heif(path: &Path) -> Result<DynamicImage> {
    use libheif_rs::{ColorSpace, HeifContext, LibHeif, RgbChroma};
    let mut ctx = HeifContext::read_from_file(path.to_str().context("path is not UTF-8")?)?;
    // libheif would start a thread per core for every image; callers already run in parallel.
    ctx.set_max_decoding_threads(2);
    let handle = ctx.primary_image_handle()?;
    let decoded = LibHeif::new().decode(&handle, ColorSpace::Rgb(RgbChroma::Rgb), None)?;
    let plane = decoded
        .planes()
        .interleaved
        .context("HEIF decoder gave no RGB plane")?;
    let (w, h) = (plane.width, plane.height);
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for row in plane.data.chunks(plane.stride).take(h as usize) {
        out.extend_from_slice(&row[..(w * 3) as usize]);
    }
    let img = RgbImage::from_raw(w, h, out).context("HEIF plane size mismatch")?;
    Ok(DynamicImage::ImageRgb8(img))
}

#[cfg(not(feature = "heif"))]
pub fn heif(_: &Path) -> Result<DynamicImage> {
    anyhow::bail!("this build has no HEIF support")
}

/// Pixel size with the long edge at most `edge`, keeping the aspect.
pub fn fit(w: u32, h: u32, edge: u32) -> (u32, u32) {
    if w.max(h) <= edge {
        return (w, h);
    }
    let s = edge as f64 / w.max(h) as f64;
    (
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
    )
}

pub fn shrink(img: RgbImage, edge: u32) -> Result<RgbImage> {
    let (w, h) = fit(img.width(), img.height(), edge);
    if (w, h) == img.dimensions() {
        return Ok(img);
    }
    let src = DynamicImage::ImageRgb8(img);
    let mut dst = DynamicImage::ImageRgb8(RgbImage::new(w, h));
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    Resizer::new().resize(&src, &mut dst, &opts)?;
    Ok(dst.into_rgb8())
}

/// Mean colour as 0xRRGGBB.
pub fn average_color(img: &RgbImage) -> u32 {
    let mut sum = [0u64; 3];
    for p in img.pixels() {
        for (s, &v) in sum.iter_mut().zip(&p.0) {
            *s += v as u64;
        }
    }
    let n = (img.width() as u64 * img.height() as u64).max(1);
    let [r, g, b] = sum.map(|s| (s / n) as u32);
    (r << 16) | (g << 8) | b
}

pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity((img.width() * img.height() / 6) as usize);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(img)?;
    Ok(out)
}
