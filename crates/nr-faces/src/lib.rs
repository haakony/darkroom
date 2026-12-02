//! On-device faces: YuNet finds faces and their landmarks, each face is aligned to
//! 112x112 and SFace turns it into a 128-d embedding. Pure Rust inference via tract.

pub mod align;
pub mod models;
pub mod sface;
pub mod yunet;

#[cfg(test)]
mod tests;

use anyhow::Result;
use image::RgbImage;
use std::path::Path;

/// Long edge the detector sees; the input is padded up to a multiple of 32.
pub const DETECT_EDGE: u32 = 640;

/// Faces narrower than this fraction of the image's long edge are left out: their
/// embeddings are too noisy to group (about 20 px at 640).
pub const MIN_FACE: f32 = 0.03;

/// A found face, with box and landmarks as fractions (0..1) of the image's width and height.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
    pub landmarks: [f32; 10],
    /// L2-normalised SFace embedding.
    pub embedding: Vec<f32>,
}

pub struct Engine {
    pub detector: yunet::Detector,
    pub recognizer: sface::Recognizer,
}

impl Engine {
    /// Loads both models from `dir` (see `models::find`).
    pub fn load(dir: &Path) -> Result<Engine> {
        Ok(Engine {
            detector: yunet::Detector::load(&dir.join(models::YUNET))?,
            recognizer: sface::Recognizer::load(&dir.join(models::SFACE))?,
        })
    }

    /// Detects at `DETECT_EDGE`, then aligns and embeds each face from the full image.
    pub fn analyse(&self, img: &RgbImage) -> Result<Vec<Face>> {
        let (w, h) = img.dimensions();
        let long = w.max(h).max(1);
        let k = (DETECT_EDGE as f32 / long as f32).min(1.0);
        let small;
        let det_img = if k < 1.0 {
            let (sw, sh) = ((w as f32 * k).round() as u32, (h as f32 * k).round() as u32);
            small = image::imageops::thumbnail(img, sw.max(1), sh.max(1));
            &small
        } else {
            img
        };
        let found = self.detector.detect(det_img)?;
        let mut out = Vec::with_capacity(found.len());
        for d in found {
            let d = d.scaled(1.0 / k);
            if d.w.min(d.h) < MIN_FACE * long as f32 {
                continue;
            }
            let aligned = align::crop(img, &d.landmarks);
            let embedding = self.recognizer.embed(&aligned)?;
            out.push(to_face(&d, w, h, embedding));
        }
        Ok(out)
    }
}

/// A detection in `w` x `h` pixels as fractions, clamped to the image.
pub fn to_face(d: &yunet::Detection, w: u32, h: u32, embedding: Vec<f32>) -> Face {
    let (fw, fh) = (w as f32, h as f32);
    let (x0, y0) = ((d.x / fw).clamp(0.0, 1.0), (d.y / fh).clamp(0.0, 1.0));
    let (x1, y1) = (
        ((d.x + d.w) / fw).clamp(0.0, 1.0),
        ((d.y + d.h) / fh).clamp(0.0, 1.0),
    );
    let mut landmarks = d.landmarks;
    for (i, v) in landmarks.iter_mut().enumerate() {
        *v = (*v / if i % 2 == 0 { fw } else { fh }).clamp(0.0, 1.0);
    }
    Face {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
        score: d.score,
        landmarks,
        embedding,
    }
}
