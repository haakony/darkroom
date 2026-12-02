//! Five-point alignment to SFace's 112x112 input: the least-squares similarity
//! transform (rotation, uniform scale, shift; no reflection) onto ArcFace's template.

use image::{Rgb, RgbImage};

pub const SIZE: u32 = 112;

/// Where the eyes, nose tip and mouth corners land in the 112x112 crop (OpenCV's values).
pub const TEMPLATE: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

/// `[a, b, tx, ty]` for the map (x, y) -> (a x - b y + tx, b x + a y + ty).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Similarity {
    pub a: f32,
    pub b: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Similarity {
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x - self.b * y + self.tx,
            self.b * x + self.a * y + self.ty,
        )
    }

    pub fn invert(&self, u: f32, v: f32) -> (f32, f32) {
        let det = self.a * self.a + self.b * self.b;
        let (du, dv) = (u - self.tx, v - self.ty);
        (
            (self.a * du + self.b * dv) / det,
            (-self.b * du + self.a * dv) / det,
        )
    }
}

/// The similarity transform taking `src` points onto `dst` with least squared error.
pub fn estimate(src: &[[f32; 2]], dst: &[[f32; 2]]) -> Similarity {
    let n = src.len().min(dst.len()).max(1) as f32;
    let mean = |p: &[[f32; 2]]| {
        let s = p.iter().fold([0f32; 2], |m, q| [m[0] + q[0], m[1] + q[1]]);
        [s[0] / n, s[1] / n]
    };
    let (ms, md) = (mean(src), mean(dst));
    let (mut num_a, mut num_b, mut den) = (0f32, 0f32, 0f32);
    for (p, q) in src.iter().zip(dst) {
        let (px, py) = (p[0] - ms[0], p[1] - ms[1]);
        let (qx, qy) = (q[0] - md[0], q[1] - md[1]);
        num_a += px * qx + py * qy;
        num_b += px * qy - py * qx;
        den += px * px + py * py;
    }
    let den = den.max(1e-9);
    let (a, b) = (num_a / den, num_b / den);
    Similarity {
        a,
        b,
        tx: md[0] - (a * ms[0] - b * ms[1]),
        ty: md[1] - (b * ms[0] + a * ms[1]),
    }
}

/// Bilinear sample at a fractional pixel position; black outside the image.
fn sample(img: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |xi: i64, yi: i64| -> [f32; 3] {
        if xi < 0 || yi < 0 || xi >= w || yi >= h {
            return [0.0; 3];
        }
        img.get_pixel(xi as u32, yi as u32).0.map(f32::from)
    };
    let (p00, p10, p01, p11) = (
        px(x0, y0),
        px(x0 + 1, y0),
        px(x0, y0 + 1),
        px(x0 + 1, y0 + 1),
    );
    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = p00[c] + (p10[c] - p00[c]) * fx;
        let bot = p01[c] + (p11[c] - p01[c]) * fx;
        out[c] = (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgb(out)
}

/// The aligned 112x112 face for `landmarks` (x, y pairs in `img` pixels).
pub fn crop(img: &RgbImage, landmarks: &[f32; 10]) -> RgbImage {
    let src: Vec<[f32; 2]> = landmarks.chunks(2).map(|p| [p[0], p[1]]).collect();
    let t = estimate(&src, &TEMPLATE);
    RgbImage::from_fn(SIZE, SIZE, |u, v| {
        let (x, y) = t.invert(u as f32, v as f32);
        sample(img, x, y)
    })
}
