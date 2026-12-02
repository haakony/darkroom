//! Output: quantising rendered floats, the histogram header, and encoders that embed
//! an sRGB ICC profile (and EXIF where the format allows).

use crate::Rgbf;
use anyhow::Result;
use image::{ExtendedColorType, ImageBuffer, ImageEncoder, Rgb, RgbImage};
use rayon::prelude::*;
use std::sync::OnceLock;

pub fn to_rgb8(img: &Rgbf) -> RgbImage {
    let mut raw = crate::scratch::BYTES.take(img.px.len() * 3);
    raw.par_chunks_mut(3).zip(&img.px).for_each(|(o, p)| {
        for (o, v) in o.iter_mut().zip(p) {
            *o = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    RgbImage::from_raw(img.w, img.h, raw).expect("size matches")
}

/// Hands the buffers of a finished render back for reuse.
pub fn recycle(img: Option<Rgbf>, rgb: Option<RgbImage>) {
    if let Some(i) = img {
        crate::scratch::PIXELS.give(i.px);
    }
    if let Some(r) = rgb {
        crate::scratch::BYTES.give(r.into_raw());
    }
}

pub fn to_rgb16(img: &Rgbf) -> ImageBuffer<Rgb<u16>, Vec<u16>> {
    let raw: Vec<u16> = img
        .px
        .par_iter()
        .flat_map_iter(|p| p.map(|v| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16))
        .collect();
    ImageBuffer::from_raw(img.w, img.h, raw).expect("size matches")
}

/// 64 bins per channel (R, G, B), scaled so the fullest bin is 65535, as u16 LE.
pub fn histogram(img: &RgbImage) -> Vec<u8> {
    let mut bins = [[0u32; 64]; 3];
    for p in img.pixels() {
        for c in 0..3 {
            bins[c][(p.0[c] >> 2) as usize] += 1;
        }
    }
    let max = bins.iter().flatten().copied().max().unwrap_or(1).max(1) as u64;
    let mut out = Vec::with_capacity(384);
    for v in bins.iter().flatten() {
        let s = (*v as u64 * 65535 / max) as u16;
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// An ICC v4 sRGB profile, built once.
pub fn srgb_icc() -> &'static [u8] {
    static ICC: OnceLock<Vec<u8>> = OnceLock::new();
    ICC.get_or_init(|| {
        moxcms::ColorProfile::new_srgb()
            .encode()
            .unwrap_or_default()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OutFormat {
    Jpeg,
    Tiff,
    Png,
}

impl OutFormat {
    pub fn ext(self) -> &'static str {
        match self {
            OutFormat::Jpeg => "jpg",
            OutFormat::Tiff => "tif",
            OutFormat::Png => "png",
        }
    }
}

/// JPEG through `jpeg-encoder` (SIMD; several times faster than the `image` encoder).
pub fn encode_jpeg(
    img: &RgbImage,
    quality: u8,
    icc: bool,
    exif: Option<Vec<u8>>,
) -> Result<Vec<u8>> {
    let (w, h) = (u16::try_from(img.width())?, u16::try_from(img.height())?);
    let mut out = Vec::with_capacity((img.width() * img.height() / 5) as usize);
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100));
    if icc {
        enc.add_icc_profile(srgb_icc())?;
    }
    if let Some(e) = exif {
        enc.add_exif_metadata(&e)?;
    }
    enc.encode(img.as_raw(), w, h, jpeg_encoder::ColorType::Rgb)?;
    Ok(out)
}

/// Encodes a rendered image for export: JPEG and PNG at 8 bits, TIFF at 16 bits; all
/// carry the sRGB profile, JPEG and PNG also the EXIF block when given.
pub fn encode(
    img: &Rgbf,
    format: OutFormat,
    quality: u8,
    exif: Option<Vec<u8>>,
) -> Result<Vec<u8>> {
    match format {
        OutFormat::Jpeg => encode_jpeg(&to_rgb8(img), quality, true, exif),
        OutFormat::Png => {
            let rgb = to_rgb8(img);
            let mut out = Vec::new();
            let mut enc = image::codecs::png::PngEncoder::new(&mut out);
            enc.set_icc_profile(srgb_icc().to_vec())?;
            if let Some(e) = exif {
                enc.set_exif_metadata(e)?;
            }
            enc.write_image(rgb.as_raw(), img.w, img.h, ExtendedColorType::Rgb8)?;
            Ok(out)
        }
        OutFormat::Tiff => {
            let rgb = to_rgb16(img);
            let mut out = std::io::Cursor::new(Vec::new());
            let mut enc = image::codecs::tiff::TiffEncoder::new(&mut out);
            enc.set_icc_profile(srgb_icc().to_vec())?;
            let bytes: Vec<u8> = rgb.as_raw().iter().flat_map(|v| v.to_ne_bytes()).collect();
            enc.write_image(&bytes, img.w, img.h, ExtendedColorType::Rgb16)?;
            Ok(out.into_inner())
        }
    }
}
