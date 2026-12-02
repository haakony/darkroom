//! Separable Lanczos-3 resampling of float images, widened when shrinking so it
//! antialiases; regions may be fractional and reach past the edges (edges repeat).

use crate::Rgbf;
use rayon::prelude::*;

fn lanczos3(x: f64) -> f64 {
    let x = x.abs();
    if x < 1e-9 {
        1.0
    } else if x < 3.0 {
        let px = std::f64::consts::PI * x;
        3.0 * px.sin() * (px / 3.0).sin() / (px * px)
    } else {
        0.0
    }
}

/// Per output sample: the source indices it reads and their normalised weights.
struct Taps {
    idx: Vec<u32>,
    w: Vec<f32>,
    /// Offsets into `idx`/`w` for each output sample (len = out + 1).
    at: Vec<usize>,
}

fn taps(len: u32, start: f64, end: f64, out: u32) -> Taps {
    let scale = (end - start) / out as f64;
    let fs = scale.max(1.0);
    let radius = 3.0 * fs;
    let mut t = Taps {
        idx: Vec::new(),
        w: Vec::new(),
        at: vec![0],
    };
    for i in 0..out {
        let c = start + (i as f64 + 0.5) * scale;
        let (lo, hi) = ((c - radius).floor() as i64, (c + radius).ceil() as i64);
        let first = t.w.len();
        let mut sum = 0.0;
        for j in lo..=hi {
            let wt = lanczos3((j as f64 + 0.5 - c) / fs);
            if wt == 0.0 {
                continue;
            }
            t.idx.push(j.clamp(0, len as i64 - 1) as u32);
            t.w.push(wt as f32);
            sum += wt;
        }
        if sum.abs() > 1e-12 {
            for w in &mut t.w[first..] {
                *w /= sum as f32;
            }
        }
        t.at.push(t.w.len());
    }
    t
}

/// Resamples the source region `[x0, x1) x [y0, y1)` (pixel units) to `w` x `h`.
#[allow(clippy::too_many_arguments)]
pub fn region(src: &Rgbf, x0: f64, y0: f64, x1: f64, y1: f64, w: u32, h: u32) -> Rgbf {
    let (w, h) = (w.max(1), h.max(1));
    let tx = taps(src.w, x0, x1, w);
    let ty = taps(src.h, y0, y1, h);
    let rows_lo = *ty.idx.iter().min().unwrap_or(&0) as usize;
    let rows_hi = *ty.idx.iter().max().unwrap_or(&0) as usize;
    let sw = src.w as usize;
    // Horizontal pass over only the source rows the vertical pass reads.
    let mut tmp = vec![[0.0f32; 3]; (rows_hi - rows_lo + 1) * w as usize];
    tmp.par_chunks_mut(w as usize)
        .enumerate()
        .for_each(|(r, out)| {
            let row = &src.px[(rows_lo + r) * sw..(rows_lo + r + 1) * sw];
            for (i, o) in out.iter_mut().enumerate() {
                let mut acc = [0.0f32; 3];
                for k in tx.at[i]..tx.at[i + 1] {
                    let p = row[tx.idx[k] as usize];
                    let wt = tx.w[k];
                    acc[0] += p[0] * wt;
                    acc[1] += p[1] * wt;
                    acc[2] += p[2] * wt;
                }
                *o = acc;
            }
        });
    let mut px = vec![[0.0f32; 3]; w as usize * h as usize];
    px.par_chunks_mut(w as usize)
        .enumerate()
        .for_each(|(y, out)| {
            for k in ty.at[y]..ty.at[y + 1] {
                let r = (ty.idx[k] as usize - rows_lo) * w as usize;
                let wt = ty.w[k];
                for (o, p) in out.iter_mut().zip(&tmp[r..r + w as usize]) {
                    o[0] += p[0] * wt;
                    o[1] += p[1] * wt;
                    o[2] += p[2] * wt;
                }
            }
            for o in out.iter_mut() {
                *o = o.map(|v| v.max(0.0));
            }
        });
    Rgbf { w, h, px }
}

pub fn resize(src: &Rgbf, w: u32, h: u32) -> Rgbf {
    region(src, 0.0, 0.0, src.w as f64, src.h as f64, w, h)
}

/// Bilinear sample at a pixel-centre coordinate (edges repeat).
pub fn bilinear(src: &Rgbf, x: f32, y: f32) -> [f32; 3] {
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (ax, ay) = (fx - x0, fy - y0);
    let cx = |v: f32| (v as i64).clamp(0, src.w as i64 - 1) as u32;
    let cy = |v: f32| (v as i64).clamp(0, src.h as i64 - 1) as u32;
    let (xa, xb, ya, yb) = (cx(x0), cx(x0 + 1.0), cy(y0), cy(y0 + 1.0));
    let (p00, p10, p01, p11) = (
        src.at(xa, ya),
        src.at(xb, ya),
        src.at(xa, yb),
        src.at(xb, yb),
    );
    std::array::from_fn(|c| {
        let top = p00[c] + (p10[c] - p00[c]) * ax;
        let bot = p01[c] + (p11[c] - p01[c]) * ax;
        top + (bot - top) * ay
    })
}
