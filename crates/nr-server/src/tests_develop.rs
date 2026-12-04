use crate::{AppState, api};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use nr_catalog::Catalog;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::broadcast::Receiver;
use tower::ServiceExt;

const TOKEN: &str = "testtoken";

pub(crate) async fn raw(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:1")
        .header("x-nr-token", TOKEN)
        .header("content-type", "application/json")
        .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (resp.status(), resp.headers().clone());
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, headers, bytes.to_vec())
}

pub(crate) async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, _, bytes) = raw(app, method, uri, body).await;
    let v = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()));
    (status, v)
}

pub(crate) async fn ok(app: &Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (status, v) = call(app, method, uri, body).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {v}");
    v
}

pub(crate) async fn until<F: Future<Output = bool>>(mut f: impl FnMut() -> F) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if f().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// Waits for an event matching `want` on the event stream.
pub(crate) async fn event(rx: &mut Receiver<String>, want: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if let Ok(Ok(text)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            let v: Value = serde_json::from_str(&text).unwrap();
            if want(&v) {
                return v;
            }
        }
    }
    panic!("no matching event");
}

pub(crate) fn mean(jpeg: &[u8]) -> f64 {
    let img = image::load_from_memory(jpeg).unwrap().to_rgb8();
    img.as_raw().iter().map(|&v| v as f64).sum::<f64>() / img.as_raw().len() as f64
}

pub(crate) async fn setup() -> (
    tempfile::TempDir,
    std::sync::Arc<AppState>,
    Router,
    u64,
    u64,
) {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("Shoot");
    std::fs::create_dir_all(&photos).unwrap();
    image::RgbImage::from_fn(64, 48, |x, y| {
        image::Rgb([x as u8 * 2 + 40, y as u8 * 2 + 40, 90])
    })
    .save(photos.join("a.jpg"))
    .unwrap();
    image::RgbImage::from_fn(40, 40, |_, y| image::Rgb([60, y as u8 * 3, 120]))
        .save(photos.join("b.jpg"))
        .unwrap();
    let cat_dir = dir.path().join("cat");
    let st = AppState::new(&cat_dir, Catalog::open(&cat_dir).unwrap(), TOKEN.into(), 1).unwrap();
    let app = api::router(st.clone(), None);
    ok(&app, "POST", "/api/roots", Some(json!({"path": photos}))).await;
    assert!(
        until(|| async { call(&app, "GET", "/api/roots", None).await.1[0]["photos"] == 2 }).await
    );
    let id = |name: &'static str| {
        let st = st.clone();
        move || {
            let cat = st.cat.lock().unwrap();
            cat.conn
                .query_row("SELECT id FROM photos WHERE file_name = ?1", [name], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap() as u64
        }
    };
    let (a, b) = (id("a.jpg")(), id("b.jpg")());
    (dir, st, app, a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn presets_luts_and_export() {
    let (dir, st, app, a, _b) = setup().await;
    let mut rx = st.events.subscribe();
    let p = ok(
        &app,
        "POST",
        "/api/presets",
        Some(json!({"name": "Warm", "doc": {"wb": {"temp": 30}}})),
    )
    .await;
    let pid = p["id"].as_u64().unwrap();
    ok(
        &app,
        "PATCH",
        &format!("/api/presets/{pid}"),
        Some(json!({"name": "Warmer"})),
    )
    .await;
    assert_eq!(
        ok(&app, "GET", "/api/presets", None).await[0]["name"],
        "Warmer"
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/presets",
            Some(json!({"name": "x", "doc": {"exposure": "no"}}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    ok(&app, "DELETE", &format!("/api/presets/{pid}"), None).await;
    assert_eq!(
        call(&app, "DELETE", &format!("/api/presets/{pid}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let cube = dir.path().join("invert.cube");
    let mut text = String::from("LUT_3D_SIZE 2\n");
    for i in 0..8 {
        let (r, g, b) = (i & 1, (i >> 1) & 1, (i >> 2) & 1);
        text += &format!("{} {} {}\n", 1 - r, 1 - g, 1 - b);
    }
    std::fs::write(&cube, text).unwrap();
    let lut = ok(&app, "POST", "/api/luts", Some(json!({"path": cube}))).await;
    assert_eq!(
        (
            lut["name"].clone(),
            lut["kind"].clone(),
            lut["size"].clone(),
            lut["new"].clone()
        ),
        (json!("invert"), json!("3d"), json!(2), json!(true))
    );
    let again = ok(&app, "POST", "/api/luts", Some(json!({"path": cube}))).await;
    assert_eq!(
        (again["id"].clone(), again["new"].clone()),
        (lut["id"].clone(), json!(false))
    );
    let all = ok(&app, "GET", "/api/luts", None).await;
    assert_eq!(all.as_array().unwrap().len(), 7);
    assert_eq!(all[0]["kind"], "builtin");
    let lid = lut["id"].as_u64().unwrap();
    let (_, _, plain) = raw(
        &app,
        "POST",
        "/api/render",
        Some(json!({"id": a, "doc": {}, "edge": 32})),
    )
    .await;
    let (_, _, inv) = raw(
        &app,
        "POST",
        "/api/render",
        Some(json!({"id": a, "doc": {"lut": {"id": lid}}, "edge": 32})),
    )
    .await;
    assert!(
        (mean(&plain) + mean(&inv) - 255.0).abs() < 4.0,
        "{} {}",
        mean(&plain),
        mean(&inv)
    );
    let (_, _, look) = raw(
        &app,
        "POST",
        "/api/render",
        Some(json!({"id": a, "doc": {"lut": {"id": 4, "strength": 1}}, "edge": 32})),
    )
    .await;
    let mono = image::load_from_memory(&look).unwrap().to_rgb8();
    assert!(
        mono.pixels().all(|p| p.0[0].abs_diff(p.0[2]) <= 6),
        "Classic Mono is grey"
    );
    assert_eq!(
        call(&app, "DELETE", "/api/luts/1", None).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/luts",
            Some(json!({"path": "/no/such.cube"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    // Export: never overwrites, names from tokens, sRGB profile embedded.
    ok(
        &app,
        "PUT",
        &format!("/api/photos/{a}/edit"),
        Some(json!({"lut": {"id": lid}})),
    )
    .await;
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("a.jpg"), b"keep").unwrap();
    let v = ok(&app, "POST", &format!("/api/photos/{a}/virtual"), None).await["id"].clone();
    let req = json!({"ids": [a, v, 999], "format": "jpeg", "quality": 90, "folder": out,
        "name": "{name}", "metadata": "none"});
    let job = ok(&app, "POST", "/api/export", Some(req)).await["job"].clone();
    let end = event(&mut rx, |e| {
        e["type"] == "export" && e["job"] == job && e["done"] == 3
    })
    .await;
    assert_eq!(end["failed"], 1);
    assert_eq!(std::fs::read(out.join("a.jpg")).unwrap(), b"keep");
    let first = std::fs::read(out.join("a-2.jpg")).unwrap();
    assert!(out.join("a-3.jpg").exists());
    assert!(first.windows(11).any(|w| w == b"ICC_PROFILE"));
    let img = image::load_from_memory(&first).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (64, 48));
    assert!(
        img.get_pixel(0, 0).0[0] > 150,
        "the export carries the edit (inverted)"
    );
    ok(&app, "DELETE", &format!("/api/luts/{lid}"), None).await;

    let req = json!({"ids": [a], "format": "tiff", "long_edge": 20, "folder": out,
        "name": "{date}_{seq}"});
    let job = ok(&app, "POST", "/api/export", Some(req)).await["job"].clone();
    event(&mut rx, |e| {
        e["type"] == "export" && e["job"] == job && e["done"] == 1
    })
    .await;
    let tif = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().ends_with("_001.tif"))
        .unwrap();
    let t = image::open(tif.path()).unwrap();
    assert_eq!(
        (t.width(), t.height(), t.color()),
        (20, 15, image::ColorType::Rgb16)
    );

    // Originals: the file byte for byte with its sidecar, once even with its virtual copy.
    let shoot = dir.path().join("Shoot");
    let side = if shoot.join("a.jpg.xmp").exists() {
        "a.jpg.xmp"
    } else {
        std::fs::write(shoot.join("a.xmp"), b"<x:xmpmeta/>").unwrap();
        "a.xmp"
    };
    let orig = dir.path().join("orig");
    let req = json!({"ids": [a, v], "format": "original", "folder": orig});
    let job = ok(&app, "POST", "/api/export", Some(req)).await["job"].clone();
    let end = event(&mut rx, |e| {
        e["type"] == "export" && e["job"] == job && e["done"] == 2
    })
    .await;
    assert_eq!(end["failed"], 0);
    let read = |p: std::path::PathBuf| std::fs::read(p).unwrap();
    assert_eq!(read(orig.join("a.jpg")), read(shoot.join("a.jpg")));
    assert_eq!(read(orig.join(side)), read(shoot.join(side)));
    assert_eq!(std::fs::read_dir(&orig).unwrap().count(), 2);
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/export",
            Some(json!({"ids": [a], "format": "png", "folder": "rel"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}
