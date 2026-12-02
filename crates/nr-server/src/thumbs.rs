use crate::AppState;
use crate::api::{ApiError, with_cat};
use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use rusqlite::OptionalExtension;
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 213;

pub async fn thumb(
    State(st): State<Arc<AppState>>,
    Path(id): Path<u32>,
) -> Result<Response, ApiError> {
    let row = with_cat(&st, move |cat| {
        Ok(cat
            .conn
            .query_row(
                "SELECT synthetic, avg_color FROM photos WHERE id = ?1",
                [id],
                |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, u32>(1)?)),
            )
            .optional()?)
    })
    .await?;
    let Some((true, color)) = row else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    let jpeg = tokio::task::spawn_blocking(move || synthetic_jpeg(id, color)).await??;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        jpeg,
    )
        .into_response())
}

/// A stand-in landscape for synthetic catalogs: sky, sun and ground tinted by the
/// photo's average colour, varied by id so neighbouring cells look different.
fn synthetic_jpeg(id: u32, color: u32) -> anyhow::Result<Vec<u8>> {
    let h = id.wrapping_mul(2_654_435_761);
    let base = [
        (color >> 16) as f32,
        ((color >> 8) & 255) as f32,
        (color & 255) as f32,
    ];
    let horizon = H as f32 * (0.45 + (h & 63) as f32 / 300.0);
    let (sx, sy, sr) = (
        (h >> 6) % W,
        30 + (h >> 16) % 60,
        10.0 + ((h >> 24) % 18) as f32,
    );
    let img = image::RgbImage::from_fn(W, H, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let hill = horizon + 12.0 * ((fx / 37.0) + (h % 7) as f32).sin();
        let shade = if fy < hill {
            1.25 - 0.4 * fy / hill
        } else {
            0.55 - 0.25 * (fy - hill) / (H as f32)
        };
        let mut px = base.map(|c| c * shade);
        let d = ((fx - sx as f32).powi(2) + (fy - sy as f32).powi(2)).sqrt();
        if fy < hill && d < sr {
            px = [255.0, 244.0, 214.0];
        }
        image::Rgb(px.map(|c| c.clamp(0.0, 255.0) as u8))
    });
    let mut out = Vec::with_capacity(12_000);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 78).encode_image(&img)?;
    Ok(out)
}
