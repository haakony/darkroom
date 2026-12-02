//! Crop and straighten: one resample from the decoded image straight to the output size,
//! with the straighten angle applied about the crop centre (positive = clockwise).

use crate::doc::Crop;
use crate::{Rgbf, decode, resample};
use rayon::prelude::*;

/// Output size for a crop of a `full`-sized image, long edge at most `edge`.
pub fn output_size(full: (u32, u32), crop: Option<Crop>, edge: Option<u32>) -> (u32, u32) {
    let c = crop.unwrap_or_default();
    let cw = ((c.w as f64 * full.0 as f64).round() as u32).max(1);
    let ch = ((c.h as f64 * full.1 as f64).round() as u32).max(1);
    match edge {
        Some(e) => decode::fit(cw, ch, e.max(1)),
        None => (cw, ch),
    }
}

/// Resamples `src` to `out` pixels showing the crop rectangle, its content turned by
/// `crop.angle` degrees; areas the rotation brings in from outside repeat the edge.
pub fn apply(src: &Rgbf, crop: Option<Crop>, out: (u32, u32)) -> Rgbf {
    let c = crop.unwrap_or_default();
    let (sw, sh) = (src.w as f64, src.h as f64);
    let (x0, y0, cw, ch) = (
        c.x as f64 * sw,
        c.y as f64 * sh,
        c.w as f64 * sw,
        c.h as f64 * sh,
    );
    if c.angle.abs() < 1e-3 {
        return resample::region(src, x0, y0, x0 + cw, y0 + ch, out.0, out.1);
    }
    let s = out.0 as f64 / cw;
    let (cx, cy) = (x0 + cw / 2.0, y0 + ch / 2.0);
    let a = (c.angle as f64).to_radians();
    let (sin, cos) = a.sin_cos();
    let ex = cos.abs() * cw / 2.0 + sin.abs() * ch / 2.0;
    let ey = sin.abs() * cw / 2.0 + cos.abs() * ch / 2.0;
    let pad = 2.0 / s;
    let (bx0, by0) = (cx - ex - pad, cy - ey - pad);
    let iw = ((2.0 * (ex + pad)) * s).ceil().max(1.0) as u32;
    let ih = ((2.0 * (ey + pad)) * s).ceil().max(1.0) as u32;
    let tmp = resample::region(
        src,
        bx0,
        by0,
        bx0 + iw as f64 / s,
        by0 + ih as f64 / s,
        iw,
        ih,
    );
    let (tcx, tcy) = (((cx - bx0) * s) as f32, ((cy - by0) * s) as f32);
    let (sin, cos) = (sin as f32, cos as f32);
    let (hw, hh) = (out.0 as f32 / 2.0, out.1 as f32 / 2.0);
    let mut px = vec![[0.0f32; 3]; out.0 as usize * out.1 as usize];
    px.par_chunks_mut(out.0 as usize)
        .enumerate()
        .for_each(|(v, row)| {
            let dv = v as f32 + 0.5 - hh;
            for (u, o) in row.iter_mut().enumerate() {
                let du = u as f32 + 0.5 - hw;
                let sx = cos * du + sin * dv;
                let sy = -sin * du + cos * dv;
                *o = resample::bilinear(&tmp, tcx + sx, tcy + sy);
            }
        });
    Rgbf {
        w: out.0,
        h: out.1,
        px,
    }
}
