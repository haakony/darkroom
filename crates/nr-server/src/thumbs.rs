use crate::AppState;
use crate::api::ApiError;
use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
pub use nr_index::{FULL_EDGE, PREVIEW_EDGE, THUMB_EDGE};
use std::sync::Arc;

type St = State<Arc<AppState>>;

pub async fn thumb(st: St, id: Path<u32>) -> Result<Response, ApiError> {
    image_tier(st, id, THUMB_EDGE, 78).await
}

pub async fn preview(st: St, id: Path<u32>) -> Result<Response, ApiError> {
    image_tier(st, id, PREVIEW_EDGE, 85).await
}

pub async fn full(st: St, id: Path<u32>) -> Result<Response, ApiError> {
    image_tier(st, id, FULL_EDGE, 90).await
}

/// Serves one tier: synthetic photos are drawn, real ones come from the thumbnail
/// store or tier cache, or are decoded now (bounded by `renders`).
async fn image_tier(
    State(st): St,
    Path(id): Path<u32>,
    edge: u32,
    q: u8,
) -> Result<Response, ApiError> {
    let images = st.images.clone();
    let src = tokio::task::spawn_blocking(move || images.source(id)).await??;
    let Some(src) = src else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    if src.synthetic {
        let (w, h) = fit(src.aspect, edge);
        let jpeg =
            tokio::task::spawn_blocking(move || synthetic_jpeg(id, src.color, w, h, q)).await??;
        return Ok(jpeg_response(jpeg));
    }
    let _permit = st.renders.acquire().await?;
    let images = st.images.clone();
    let jpeg = tokio::task::spawn_blocking(move || {
        if edge == THUMB_EDGE {
            images.thumb(&src)
        } else {
            images.tier(&src, edge, q)
        }
    })
    .await??;
    Ok(match jpeg {
        Some(j) => jpeg_response(j),
        None => (StatusCode::NOT_FOUND, "cannot decode this file").into_response(),
    })
}

pub fn jpeg_response(jpeg: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        jpeg,
    )
        .into_response()
}

/// Pixel size with the given aspect whose long edge is `edge`.
pub fn fit(aspect: f64, edge: u32) -> (u32, u32) {
    let a = aspect.clamp(0.1, 10.0);
    if a >= 1.0 {
        (edge, ((edge as f64 / a).round() as u32).max(1))
    } else {
        (((edge as f64 * a).round() as u32).max(1), edge)
    }
}

/// A stand-in landscape for synthetic catalogs: sky, sun and ground tinted by the
/// photo's average colour, varied by id so neighbouring cells look different.
fn synthetic_jpeg(id: u32, color: u32, w: u32, h: u32, q: u8) -> anyhow::Result<Vec<u8>> {
    let hash = id.wrapping_mul(2_654_435_761);
    let base = [
        (color >> 16) as f32,
        ((color >> 8) & 255) as f32,
        (color & 255) as f32,
    ];
    let s = w.min(h) as f32 / 213.0;
    let horizon = h as f32 * (0.45 + (hash & 63) as f32 / 300.0);
    let sun = (
        ((hash >> 6) % 1000) as f32 / 1000.0 * w as f32,
        (30 + (hash >> 16) % 60) as f32 * s,
        (10.0 + ((hash >> 24) % 18) as f32) * s,
    );
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let hill = horizon + 12.0 * s * ((fx / (37.0 * s)) + (hash % 7) as f32).sin();
        let shade = if fy < hill {
            1.25 - 0.4 * fy / hill
        } else {
            0.55 - 0.25 * (fy - hill) / (h as f32)
        };
        let mut px = base.map(|c| c * shade);
        if fy < hill && ((fx - sun.0).powi(2) + (fy - sun.1).powi(2)).sqrt() < sun.2 {
            px = [255.0, 244.0, 214.0];
        }
        image::Rgb(px.map(|c| c.clamp(0.0, 255.0) as u8))
    });
    let mut out = Vec::with_capacity((w * h / 8) as usize);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q).encode_image(&img)?;
    Ok(out)
}
