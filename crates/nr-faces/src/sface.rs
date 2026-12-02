//! SFace recognition: an aligned 112x112 RGB face (0..255, the model normalises
//! internally) to a 128-d embedding, L2-normalised so cosine similarity is a dot product.

use anyhow::{Context, Result, bail};
use image::RgbImage;
use std::path::Path;
use tract_onnx::prelude::*;

pub const DIM: usize = 128;

/// OpenCV's documented cosine threshold for "same person" with SFace.
pub const SAME_PERSON: f32 = 0.363;

pub struct Recognizer {
    plan: std::sync::Arc<TypedSimplePlan>,
}

impl Recognizer {
    pub fn load(path: &Path) -> Result<Recognizer> {
        let plan = tract_onnx::onnx()
            .model_for_path(path)
            .with_context(|| format!("loading {}", path.display()))?
            .with_input_fact(0, f32::fact([1, 3, 112, 112]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Recognizer { plan })
    }

    pub fn embed(&self, face: &RgbImage) -> Result<Vec<f32>> {
        if face.dimensions() != (112, 112) {
            bail!("SFace needs a 112x112 face, got {:?}", face.dimensions());
        }
        let input = tract_ndarray::Array4::from_shape_fn((1, 3, 112, 112), |(_, c, y, x)| {
            face.get_pixel(x as u32, y as u32).0[c] as f32
        });
        let out = self.plan.run(tvec!(Tensor::from(input).into()))?;
        let v = crate::yunet::floats(&out[0])?;
        if v.len() != DIM {
            bail!("SFace returned {} values, expected {DIM}", v.len());
        }
        Ok(normalize(v.to_vec()))
    }
}

pub fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
