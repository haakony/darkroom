//! White balance and exposure as one linear 3x3 matrix, and the global tone stage
//! (blacks, shadows, highlights, whites, contrast, curve) as a 1D table.

use crate::curve::Spline;
use crate::doc::EditDoc;

pub type M3 = [[f32; 3]; 3];

/// Display-encoded headroom: linear values up to `ln`-extended 2.0 (about 9.7) keep
/// their detail until the tone stage maps them back under white.
pub const XMAX: f32 = 2.0;
const SLOPE1: f32 = 1.055 / 2.4;

/// sRGB encoding, continued logarithmically above 1 so highlights stay recoverable.
pub fn encode(v: f32) -> f32 {
    if v <= 1.0 {
        crate::linear::linear_to_srgb(v.max(0.0))
    } else {
        1.0 + SLOPE1 * v.ln()
    }
}

/// Adjustments a decode brings with it: camera RAW data gets a default look so an
/// unedited RAW is not flat and dark; bitmaps get none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Base {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
}

impl Base {
    pub const RAW: Base = Base {
        exposure: 0.7,
        contrast: 15.0,
        highlights: -35.0,
    };

    pub fn for_origin(o: crate::raw::Origin) -> Base {
        match o {
            crate::raw::Origin::Sensor => Base::RAW,
            _ => Base::default(),
        }
    }
}

fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

pub fn apply(m: &M3, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2])
}

fn inv(m: &M3) -> M3 {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    let r = 1.0 / det;
    [
        [
            (e * i - f * h) * r,
            (c * h - b * i) * r,
            (b * f - c * e) * r,
        ],
        [
            (f * g - d * i) * r,
            (a * i - c * g) * r,
            (c * d - a * f) * r,
        ],
        [
            (d * h - e * g) * r,
            (b * g - a * h) * r,
            (a * e - b * d) * r,
        ],
    ]
}

const RGB2XYZ: M3 = [
    [0.412_456_4, 0.357_576_1, 0.180_437_5],
    [0.212_672_9, 0.715_152_2, 0.072_175],
    [0.019_333_9, 0.119_192, 0.950_304_1],
];
const BRADFORD: M3 = [
    [0.8951, 0.2664, -0.1614],
    [-0.7502, 1.7135, 0.0367],
    [0.0389, -0.0685, 1.0296],
];

/// XYZ (Y = 1) of the Planckian locus at `t` kelvin (Kim et al. cubic fit).
fn planck_xyz(t: f32) -> [f32; 3] {
    let t = t.clamp(1667.0, 25000.0) as f64;
    let (t2, t3) = (t * t, t * t * t);
    let x = if t <= 4000.0 {
        -0.266_123_9e9 / t3 - 0.234_358_9e6 / t2 + 0.877_695_6e3 / t + 0.179_910
    } else {
        -3.025_846_9e9 / t3 + 2.107_037_9e6 / t2 + 0.222_634_7e3 / t + 0.240_390
    };
    let y = if t <= 2222.0 {
        -1.106_381_4 * x * x * x - 1.348_110_2 * x * x + 2.185_558_32 * x - 0.202_196_83
    } else if t <= 4000.0 {
        -0.954_947_6 * x * x * x - 1.374_185_93 * x * x + 2.091_370_15 * x - 0.167_488_67
    } else {
        3.081_758 * x * x * x - 5.873_386_7 * x * x + 3.751_129_97 * x - 0.370_014_83
    };
    [(x / y) as f32, 1.0, ((1.0 - x - y) / y) as f32]
}

/// White balance (relative temp/tint, -100..100) and exposure as one matrix on linear RGB.
/// Positive temp warms, positive tint adds magenta; neutral grey keeps its luminance.
pub fn wb_matrix(temp: f32, tint: f32, exposure: f32) -> M3 {
    let src = planck_xyz(6500.0 * 2f32.powf(temp / 100.0));
    let dst = planck_xyz(6500.0);
    let (ls, ld) = (apply(&BRADFORD, src), apply(&BRADFORD, dst));
    let d: M3 = [
        [ld[0] / ls[0], 0.0, 0.0],
        [0.0, ld[1] / ls[1], 0.0],
        [0.0, 0.0, ld[2] / ls[2]],
    ];
    let adapt = mul(&inv(&BRADFORD), &mul(&d, &BRADFORD));
    let mut m = mul(&inv(&RGB2XYZ), &mul(&adapt, &RGB2XYZ));
    let g = 2f32.powf(-0.5 * tint / 100.0);
    for v in &mut m[1] {
        *v *= g;
    }
    let grey = apply(&m, [1.0; 3]);
    let y = 0.2126 * grey[0] + 0.7152 * grey[1] + 0.0722 * grey[2];
    let k = 2f32.powf(exposure) / y;
    m.map(|r| r.map(|v| v * k))
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The tone function on display-encoded values before the point curve.
fn tone(x: f32, d: &EditDoc, base: Base) -> f32 {
    let b = d.blacks / 100.0;
    let s = d.shadows / 100.0;
    let h = ((d.highlights + base.highlights) / 100.0).clamp(-1.0, 1.0);
    let w = d.whites / 100.0;
    let c = ((d.contrast + base.contrast) / 100.0).clamp(-1.0, 1.0);
    let mut y = x;
    if y < 0.5 {
        y += b * 0.08 * (1.0 - y / 0.5).powi(3);
    }
    let u = x / 0.22;
    y += s * 0.12 * (u * (1.0 - u).exp()).powi(2);
    if h < 0.0 && y > 0.5 {
        let shoulder = 0.5 + 0.5 * ((y - 0.5) / 0.5).tanh();
        y += -h * smoothstep(0.35, 0.9, y) * (shoulder - y);
    } else if h > 0.0 && y > 0.4 && y < 1.1 {
        y += h * 0.12 * (std::f32::consts::PI * (y - 0.4) / 0.7).sin().powi(2);
    }
    y *= 1.0 + w * 0.25 * smoothstep(0.4, 1.1, y);
    const P: f32 = 0.46;
    if c > 0.0 {
        let k = 1.0 + 1.2 * c;
        y = if y <= 0.0 {
            y
        } else if y < P {
            P * (y / P).powf(k)
        } else if y < 1.0 {
            1.0 - (1.0 - P) * ((1.0 - y) / (1.0 - P)).powf(k)
        } else {
            1.0
        };
    } else if c < 0.0 {
        y = P + (y - P) * (1.0 + 0.45 * c);
    }
    y
}

/// The tone stage sampled over `0..XMAX`, monotone non-decreasing, output in 0..1.
pub struct ToneLut {
    t: Vec<f32>,
    identity: bool,
}

const N: usize = 4096;

impl ToneLut {
    pub fn new(d: &EditDoc, base: Base) -> ToneLut {
        let flat = d.curve.iter().all(|p| (p[0] - p[1]).abs() < 1e-4);
        let sliders = [d.blacks, d.shadows, d.highlights, d.whites, d.contrast] == [0.0; 5];
        let identity = flat && sliders && base.contrast == 0.0 && base.highlights == 0.0;
        let spline = Spline::new(&d.curve);
        let mut t = Vec::with_capacity(N);
        let mut prev = f32::MIN;
        for i in 0..N {
            let x = i as f32 / (N - 1) as f32 * XMAX;
            let y = spline.eval(tone(x, d, base).clamp(0.0, 1.0)).max(prev);
            prev = y;
            t.push(y);
        }
        ToneLut { t, identity }
    }

    pub fn is_identity(&self) -> bool {
        self.identity
    }

    pub fn eval(&self, x: f32) -> f32 {
        if self.identity {
            return x.clamp(0.0, 1.0);
        }
        let f = (x.clamp(0.0, XMAX) / XMAX) * (N - 1) as f32;
        let i = (f as usize).min(N - 2);
        let a = f - i as f32;
        self.t[i] + (self.t[i + 1] - self.t[i]) * a
    }

    pub fn table(&self) -> &[f32] {
        &self.t
    }
}
