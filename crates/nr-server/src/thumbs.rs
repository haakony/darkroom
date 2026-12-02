use crate::AppState;
use crate::api::{ApiError, with_cat};
use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use rusqlite::OptionalExtension;
use std::sync::Arc;

/// Long-edge sizes for the three image tiers.
pub const THUMB_EDGE: u32 = 384;
pub const PREVIEW_EDGE: u32 = 2048;
pub const FULL_EDGE: u32 = 3000;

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

async fn image_tier(
    State(st): St,
    Path(id): Path<u32>,
    edge: u32,
    q: u8,
) -> Result<Response, ApiError> {
    let row = with_cat(&st, move |cat| {
        Ok(cat
            .conn
            .query_row(
                "SELECT synthetic, avg_color, aspect FROM photos WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)? != 0,
                        r.get::<_, u32>(1)?,
                        r.get::<_, f64>(2)?,
                    ))
                },
            )
            .optional()?)
    })
    .await?;
    let Some((true, color, aspect)) = row else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let (w, h) = fit(aspect, edge);
    let jpeg = tokio::task::spawn_blocking(move || synthetic_jpeg(id, color, w, h, q)).await??;
    Ok(jpeg_response(jpeg))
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
