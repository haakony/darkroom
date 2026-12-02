//! `POST /api/render`: a JPEG of a photo with a document applied, from the cached proxy,
//! with the histogram and timings in headers.

use super::{DevError, blocking};
use crate::AppState;
use axum::{
    Json,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use nr_image::doc::Crop;
use nr_image::render::{Params, finish, geometry};
use nr_image::{EditDoc, Rgbf, output, tone::Base};
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const MAX_EDGE: u32 = 2048;
const KEEP: usize = 8;

/// Recent geometry results (crop + resample of a proxy), so slider drags that leave the
/// crop alone only redo the per-pixel stages.
#[derive(Default)]
pub struct GeomCache(Mutex<Vec<(GeomKey, Geom)>>);

/// A resampled crop and its output pixels per full-resolution pixel.
type Geom = Arc<(Rgbf, f32)>;

/// Holds its proxy so the pointer compared below cannot be reused by another decode.
#[derive(Clone)]
struct GeomKey {
    proxy: Arc<nr_image::Proxy>,
    crop: Option<Crop>,
    edge: u32,
}

impl PartialEq for GeomKey {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.proxy, &o.proxy) && self.crop == o.crop && self.edge == o.edge
    }
}

impl GeomCache {
    fn get(&self, key: &GeomKey, make: impl FnOnce() -> (Rgbf, f32)) -> Arc<(Rgbf, f32)> {
        if let Some(hit) = self.0.lock().unwrap().iter().find(|e| e.0 == *key) {
            return hit.1.clone();
        }
        let v = Arc::new(make());
        let mut list = self.0.lock().unwrap();
        list.insert(0, (key.clone(), v.clone()));
        list.truncate(KEEP);
        v
    }
}

#[derive(Deserialize)]
pub struct RenderIn {
    id: u32,
    #[serde(default)]
    doc: Value,
    #[serde(default)]
    edge: Option<u32>,
    #[serde(default)]
    before: bool,
}

pub async fn render(
    State(st): State<Arc<AppState>>,
    Json(req): Json<RenderIn>,
) -> Result<Response, DevError> {
    let doc = if req.before {
        EditDoc::default()
    } else {
        match EditDoc::parse(&req.doc) {
            Ok(d) => d,
            Err(e) => return Ok((StatusCode::BAD_REQUEST, format!("{e:#}")).into_response()),
        }
    };
    let edge = req.edge.unwrap_or(1600).clamp(16, MAX_EDGE);
    let images = st.images.clone();
    let id = req.id;
    let Some(src) = blocking(move || images.source(id)).await? else {
        return Ok((StatusCode::NOT_FOUND, format!("no photo with id {id}")).into_response());
    };
    if src.synthetic {
        return Ok((StatusCode::NOT_FOUND, "synthetic photos have no file").into_response());
    }
    let dev = st.develop.clone();
    let out = blocking(move || {
        let t0 = Instant::now();
        let proxy = dev.proxy(&src)?;
        let t1 = Instant::now();
        let key = GeomKey {
            proxy: proxy.clone(),
            crop: doc.crop,
            edge,
        };
        let g = dev
            .geom
            .get(&key, || geometry(&proxy.img, proxy.full, &doc, Some(edge)));
        let t2 = Instant::now();
        let lut = doc.lut.and_then(|l| dev.lut(l.id));
        let p = Params {
            doc: &doc,
            lut: lut.as_deref(),
            base: Base::for_origin(proxy.origin),
            edge: Some(edge),
        };
        let out = finish(g.0.pooled_clone(), g.1, &p);
        let img = output::to_rgb8(&out);
        let t3 = Instant::now();
        let hist = output::base64(&output::histogram(&img));
        let jpeg = output::encode_jpeg(&img, 88, false, None)?;
        let dims = img.dimensions();
        output::recycle(Some(out), Some(img));
        let t4 = Instant::now();
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.0;
        let timing = format!(
            "proxy;dur={:.1}, geom;dur={:.1}, develop;dur={:.1}, encode;dur={:.1}, total;dur={:.1}",
            ms(t0, t1),
            ms(t1, t2),
            ms(t2, t3),
            ms(t3, t4),
            ms(t0, t4)
        );
        Ok((jpeg, hist, timing, dims))
    })
    .await?;
    let (jpeg, hist, timing, (w, h)) = out;
    let mut resp = (
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        jpeg,
    )
        .into_response();
    let hs = resp.headers_mut();
    hs.insert("x-nr-histogram", HeaderValue::from_str(&hist)?);
    hs.insert("server-timing", HeaderValue::from_str(&timing)?);
    hs.insert("x-nr-size", HeaderValue::from_str(&format!("{w}x{h}"))?);
    Ok(resp)
}
