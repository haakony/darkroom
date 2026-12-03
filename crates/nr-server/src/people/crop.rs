//! The image faces are found on and cut from: the preview tier of the unedited, upright
//! photo, so boxes stay put when an edit crops or rotates it.

use anyhow::Result;
use image::RgbImage;
use nr_catalog::people::FaceOut;
use nr_image::decode;
use nr_index::{Images, PREVIEW_EDGE, Source};

/// Tier-cache slots: the unedited preview of an edited photo, and face crops by size.
const UNEDITED: u32 = PREVIEW_EDGE + 1;
const CROPS: u32 = 1_000_000;

/// The photo at preview size without its edit; `None` for synthetic or undecodable photos.
pub fn unedited(images: &Images, src: &Source) -> Result<Option<RgbImage>> {
    if src.synthetic {
        return Ok(None);
    }
    if src.edit.is_none() {
        let Some(jpeg) = images.tier(src, PREVIEW_EDGE, 85)? else {
            return Ok(None);
        };
        return Ok(Some(image::load_from_memory(&jpeg)?.to_rgb8()));
    }
    if let Some(jpeg) = images.cache.get(UNEDITED, src.id, src.ver) {
        return Ok(Some(image::load_from_memory(&jpeg)?.to_rgb8()));
    }
    let Some(format) = src.format else {
        return Ok(None);
    };
    let (path, o) = (src.path.clone(), src.orientation);
    let img = match std::panic::catch_unwind(move || decode::load(&path, format, o, PREVIEW_EDGE)) {
        Ok(Ok(img)) => img,
        _ => return Ok(None),
    };
    images
        .cache
        .put(UNEDITED, src.id, src.ver, &decode::encode_jpeg(&img, 85)?)?;
    Ok(Some(img))
}

/// A cache version that changes when the face's box does.
fn version(f: &FaceOut) -> u32 {
    let b = [f.x, f.y, f.w, f.h].map(f32::to_bits);
    b[0] ^ b[1].rotate_left(8) ^ b[2].rotate_left(16) ^ b[3].rotate_left(24)
}

/// The square around a face with a margin, in pixels, kept inside the image.
pub fn square(f: &FaceOut, w: u32, h: u32) -> (u32, u32, u32) {
    let (fw, fh) = (w as f32, h as f32);
    let side = (f.w * fw).max(f.h * fh) * 1.6;
    let side = side.clamp(1.0, fw.min(fh));
    let (cx, cy) = ((f.x + f.w / 2.0) * fw, (f.y + f.h / 2.0) * fh);
    let x = (cx - side / 2.0).clamp(0.0, fw - side);
    let y = (cy - side / 2.0).clamp(0.0, fh - side);
    (
        x.round() as u32,
        y.round() as u32,
        side.round().max(1.0) as u32,
    )
}

/// A `size` x `size` JPEG of the face, from the cache or cut now.
pub fn crop(images: &Images, src: &Source, f: &FaceOut, size: u32) -> Result<Option<Vec<u8>>> {
    let ver = version(f);
    if let Some(j) = images.cache.get(CROPS + size, f.id, ver) {
        return Ok(Some(j));
    }
    let Some(img) = unedited(images, src)? else {
        return Ok(None);
    };
    let (x, y, side) = square(f, img.width(), img.height());
    let side = side.min(img.width() - x).min(img.height() - y);
    let cut = image::imageops::crop_imm(&img, x, y, side, side).to_image();
    let out = image::imageops::resize(&cut, size, size, image::imageops::FilterType::Triangle);
    let jpeg = decode::encode_jpeg(&out, 85)?;
    images.cache.put(CROPS + size, f.id, ver, &jpeg)?;
    Ok(Some(jpeg))
}
