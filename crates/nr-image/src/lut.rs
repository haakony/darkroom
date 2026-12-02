//! Colour lookup tables: an optional 1D shaper and an optional 3D cube, applied with
//! linear (1D) and tetrahedral (3D) interpolation.

#[derive(Clone, Debug, PartialEq)]
pub struct Table1 {
    pub n: usize,
    pub data: Vec<[f32; 3]>,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// A cube of `n`^3 entries, red changing fastest (the `.cube` order).
#[derive(Clone, Debug, PartialEq)]
pub struct Table3 {
    pub n: usize,
    pub data: Vec<[f32; 3]>,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lut {
    pub title: Option<String>,
    pub shaper: Option<Table1>,
    pub cube: Option<Table3>,
}

impl Table1 {
    pub fn eval(&self, p: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|c| {
            let t = (p[c] - self.min[c]) / (self.max[c] - self.min[c]);
            let f = t.clamp(0.0, 1.0) * (self.n - 1) as f32;
            let i = (f as usize).min(self.n - 2);
            let a = f - i as f32;
            self.data[i][c] + (self.data[i + 1][c] - self.data[i][c]) * a
        })
    }
}

impl Table3 {
    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        self.data[r + self.n * (g + self.n * b)]
    }

    /// Tetrahedral interpolation: the unit cell is split into six tetrahedra by the
    /// order of the fractional coordinates.
    pub fn eval(&self, p: [f32; 3]) -> [f32; 3] {
        let n1 = (self.n - 1) as f32;
        let f: [f32; 3] = std::array::from_fn(|c| {
            ((p[c] - self.min[c]) / (self.max[c] - self.min[c])).clamp(0.0, 1.0) * n1
        });
        let i: [usize; 3] = std::array::from_fn(|c| (f[c] as usize).min(self.n - 2));
        let [fr, fg, fb] = std::array::from_fn::<f32, 3, _>(|c| f[c] - i[c] as f32);
        let [r, g, b] = i;
        let c000 = self.at(r, g, b);
        let c111 = self.at(r + 1, g + 1, b + 1);
        let (w, a, bb) = if fr >= fg {
            if fg >= fb {
                ((fr, fg, fb), self.at(r + 1, g, b), self.at(r + 1, g + 1, b))
            } else if fr >= fb {
                ((fr, fb, fg), self.at(r + 1, g, b), self.at(r + 1, g, b + 1))
            } else {
                ((fb, fr, fg), self.at(r, g, b + 1), self.at(r + 1, g, b + 1))
            }
        } else if fb > fg {
            ((fb, fg, fr), self.at(r, g, b + 1), self.at(r, g + 1, b + 1))
        } else if fb > fr {
            ((fg, fb, fr), self.at(r, g + 1, b), self.at(r, g + 1, b + 1))
        } else {
            ((fg, fr, fb), self.at(r, g + 1, b), self.at(r + 1, g + 1, b))
        };
        let (t1, t2, t3) = w;
        std::array::from_fn(|c| {
            c000[c] + t1 * (a[c] - c000[c]) + t2 * (bb[c] - a[c]) + t3 * (c111[c] - bb[c])
        })
    }
}

impl Lut {
    pub fn eval(&self, mut p: [f32; 3]) -> [f32; 3] {
        if let Some(s) = &self.shaper {
            p = s.eval(p);
        }
        if let Some(c) = &self.cube {
            p = c.eval(p);
        }
        p
    }

    /// `"1d"`, `"3d"` or `"1d+3d"`.
    pub fn kind(&self) -> &'static str {
        match (&self.shaper, &self.cube) {
            (Some(_), Some(_)) => "1d+3d",
            (Some(_), None) => "1d",
            _ => "3d",
        }
    }

    /// The cube edge, or the 1D length when there is no cube.
    pub fn size(&self) -> usize {
        self.cube
            .as_ref()
            .map(|c| c.n)
            .or(self.shaper.as_ref().map(|s| s.n))
            .unwrap_or(0)
    }

    /// A cube sampled from `f` on display-encoded 0..1 values.
    pub fn from_fn(n: usize, f: impl Fn([f32; 3]) -> [f32; 3]) -> Lut {
        let n1 = (n - 1) as f32;
        let mut data = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    data.push(f([r as f32 / n1, g as f32 / n1, b as f32 / n1]));
                }
            }
        }
        Lut {
            title: None,
            shaper: None,
            cube: Some(Table3 {
                n,
                data,
                min: [0.0; 3],
                max: [1.0; 3],
            }),
        }
    }
}
