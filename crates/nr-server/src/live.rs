//! Roots and the live event stream.

use crate::AppState;
use crate::api::{ApiError, with_cat};
use axum::{
    Json,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::{SinkExt, StreamExt};
use nr_index::roots::{self, BadPath, RootInfo};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

type St = State<Arc<AppState>>;

pub async fn list_roots(State(st): St) -> Result<Json<Vec<RootInfo>>, ApiError> {
    Ok(Json(with_cat(&st, |cat| roots::list(cat)).await?))
}

#[derive(Deserialize)]
pub struct AddRoot {
    path: String,
}

/// Adds a folder read-only and queues it for indexing; 400 with a plain message
/// when the path is not a folder.
pub async fn add_root(State(st): St, Json(body): Json<AddRoot>) -> Result<Response, ApiError> {
    let res = with_cat(&st, move |cat| {
        let path = match roots::canonical(&body.path) {
            Ok(p) => p,
            Err(e) => return Ok(Err(e)),
        };
        Ok(Ok(roots::add(cat, &path)?))
    })
    .await?;
    match res {
        Err(BadPath(msg)) => Ok((StatusCode::BAD_REQUEST, msg).into_response()),
        Ok((id, _new)) => {
            st.indexer.queue(id);
            Ok(Json(serde_json::json!({ "id": id })).into_response())
        }
    }
}

/// `WS /api/events`: pushes job, photos and thumb messages as JSON text frames.
pub async fn events(State(st): St, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if !origin_ok(&headers, st.port) {
        return (StatusCode::FORBIDDEN, "bad origin").into_response();
    }
    let rx = st.events.subscribe();
    ws.on_upgrade(move |socket| pump(socket, rx))
}

/// Browsers always send Origin on WebSocket handshakes; only our own pages may connect.
fn origin_ok(h: &HeaderMap, port: u16) -> bool {
    let Some(origin) = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let host = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}") || dev_origin(host)
}

/// The Vite dev server proxies from its own loopback port.
fn dev_origin(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    name == "127.0.0.1" || name == "localhost"
}

async fn pump(socket: WebSocket, mut rx: tokio::sync::broadcast::Receiver<String>) {
    let (mut tx, mut incoming) = socket.split();
    loop {
        tokio::select! {
            msg = rx.recv() => {
                let text = match msg {
                    Ok(t) => t,
                    // Missed messages: tell the client to refetch everything.
                    Err(RecvError::Lagged(_)) => r#"{"type":"photos","added":0,"changed":0}"#.into(),
                    Err(RecvError::Closed) => break,
                };
                if tx.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            frame = incoming.next() => match frame {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn origin_must_be_loopback() {
        let mut h = HeaderMap::new();
        assert!(origin_ok(&h, 4000));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:4000"),
        );
        assert!(origin_ok(&h, 4000));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://localhost:5174"),
        );
        assert!(origin_ok(&h, 4000));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!origin_ok(&h, 4000));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1.evil.example:4000"),
        );
        assert!(!origin_ok(&h, 4000));
    }
}
