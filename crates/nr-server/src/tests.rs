use crate::{AppState, api};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use nr_catalog::Catalog;
use serde_json::Value;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tower::ServiceExt;

const TOKEN: &str = "testtoken";

async fn call(
    app: &Router,
    port: u16,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("127.0.0.1:{port}"))
        .header("x-nr-token", TOKEN)
        .header("content-type", "application/json")
        .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

async fn json(app: &Router, port: u16, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (status, bytes) = call(app, port, method, uri, body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{uri}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

/// Opens `WS /api/events` by hand and returns the stream after the 101 reply.
async fn open_ws(port: u16, token: Option<&str>) -> (TcpStream, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let auth = token.map_or(String::new(), |t| format!("x-nr-token: {t}\r\n"));
    let req = format!(
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n{auth}\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(s.read_u8().await.unwrap());
    }
    (s, String::from_utf8_lossy(&head).into_owned())
}

/// Reads one unmasked server text frame.
async fn next_text(s: &mut TcpStream) -> Value {
    let (b0, b1) = (s.read_u8().await.unwrap(), s.read_u8().await.unwrap());
    assert_eq!(b0 & 0x0f, 1, "text frame");
    let len = match b1 & 0x7f {
        126 => s.read_u16().await.unwrap() as usize,
        127 => s.read_u64().await.unwrap() as usize,
        n => n as usize,
    };
    let mut buf = vec![0; len];
    s.read_exact(&mut buf).await.unwrap();
    serde_json::from_slice(&buf).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn roots_events_photos_and_tiers() {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("Holiday");
    std::fs::create_dir_all(photos.join("day 1")).unwrap();
    let img = image::RgbImage::from_fn(64, 32, |x, _| image::Rgb([x as u8 * 4, 90, 160]));
    img.save(photos.join("day 1/a.jpg")).unwrap();
    img.save(photos.join("b.png")).unwrap();
    let cat_dir = dir.path().join("cat");
    let cat = Catalog::open(&cat_dir).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let st = AppState::new(&cat_dir, cat, TOKEN.into(), port).unwrap();
    let app = api::router(st.clone(), None);
    tokio::spawn(axum::serve(listener, app.clone()).into_future());

    let (_, head) = open_ws(port, None).await;
    assert!(head.starts_with("HTTP/1.1 401"), "{head}");
    let (mut ws, head) = open_ws(port, Some(TOKEN)).await;
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");

    let (status, body) = call(
        &app,
        port,
        "POST",
        "/api/roots",
        Some(serde_json::json!({"path": "/no/such/dir"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        String::from_utf8_lossy(&body),
        "folder not found: /no/such/dir"
    );
    let path = photos.to_string_lossy();
    let added = json(
        &app,
        port,
        "POST",
        "/api/roots",
        Some(serde_json::json!({"path": path})),
    )
    .await;
    let root = added["id"].as_u64().unwrap();
    let inner = photos.join("day 1").to_string_lossy().into_owned();
    let again = json(
        &app,
        port,
        "POST",
        "/api/roots",
        Some(serde_json::json!({"path": inner})),
    )
    .await;
    assert_eq!(again["id"].as_u64(), Some(root));

    let mut kinds = Vec::new();
    loop {
        let m = tokio::time::timeout(Duration::from_secs(30), next_text(&mut ws))
            .await
            .unwrap();
        kinds.push(m["type"].as_str().unwrap().to_owned());
        if m["type"] == "job" && m["phase"] == "done" {
            assert_eq!(
                (m["root"].as_u64(), m["done"].as_u64()),
                (Some(root), Some(2))
            );
            break;
        }
    }
    assert!(kinds.contains(&"photos".to_owned()) && kinds.contains(&"thumb".to_owned()));

    let roots = json(&app, port, "GET", "/api/roots", None).await;
    assert_eq!(roots[0]["photos"], 2);
    assert!(roots[0]["path"].as_str().unwrap().ends_with("Holiday"));
    let folders = json(&app, port, "GET", "/api/folders", None).await;
    let top = folders
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["parent"].is_null())
        .unwrap();
    assert_eq!(
        (top["name"].as_str(), top["root"].as_u64()),
        (Some("Holiday"), Some(root))
    );

    let (status, view) = call(
        &app,
        port,
        "POST",
        "/api/view",
        Some(serde_json::json!({"filter": {"text": "DAY 1"}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let hl = u32::from_le_bytes(view[..4].try_into().unwrap()) as usize;
    let head: Value = serde_json::from_slice(&view[4..4 + hl]).unwrap();
    assert_eq!(head["count"], 1);
    let id = u32::from_le_bytes(view[4 + hl..8 + hl].try_into().unwrap());
    let info = json(&app, port, "GET", &format!("/api/photos/{id}"), None).await;
    assert_eq!(info["file_name"], "a.jpg");
    for key in ["iso", "aperture", "shutter", "focal", "gps_lat", "gps_lon"] {
        assert!(info[key].is_null(), "{key} present and null");
    }
    for tier in ["thumbs", "previews", "full"] {
        let (status, jpeg) = call(&app, port, "GET", &format!("/api/{tier}/{id}?v=0"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 64);
    }
    let (status, _) = call(&app, port, "GET", "/api/thumbs/999", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
