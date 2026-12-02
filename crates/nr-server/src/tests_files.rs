use crate::{AppState, api};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use nr_catalog::Catalog;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tower::ServiceExt;

const TOKEN: &str = "testtoken";

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:1")
        .header("x-nr-token", TOKEN)
        .header("content-type", "application/json")
        .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let v = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()));
    (status, v)
}

async fn photo(app: &Router, id: u64) -> Value {
    call(app, "GET", &format!("/api/photos/{id}"), None).await.1
}

/// Polls `f` every 50 ms for up to 20 s.
async fn until<F: Future<Output = bool>>(mut f: impl FnMut() -> F) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if f().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

async fn first_id(app: &Router, text: &str) -> u64 {
    let req = json!({"filter": {"text": text}});
    let r = Request::builder()
        .method("POST")
        .uri("/api/view")
        .header("host", "127.0.0.1:1")
        .header("x-nr-token", TOKEN)
        .header("content-type", "application/json")
        .body(Body::from(req.to_string()))
        .unwrap();
    let bytes = axum::body::to_bytes(
        app.clone().oneshot(r).await.unwrap().into_body(),
        usize::MAX,
    )
    .await
    .unwrap();
    let hl = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    u32::from_le_bytes(bytes[4 + hl..8 + hl].try_into().unwrap()) as u64
}

#[tokio::test(flavor = "multi_thread")]
async fn sidecars_missing_relink_and_forget() {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("Shoot");
    std::fs::create_dir_all(photos.join("sub")).unwrap();
    let img = image::RgbImage::from_fn(32, 16, |x, _| image::Rgb([x as u8 * 8, 90, 160]));
    img.save(photos.join("a.jpg")).unwrap();
    image::RgbImage::from_fn(20, 20, |_, y| image::Rgb([9, y as u8 * 9, 9]))
        .save(photos.join("b.jpg"))
        .unwrap();
    let cat_dir = dir.path().join("cat");
    // Sidecar writing is on here whatever `NR_XMP_WRITE` says.
    let cat = Catalog::open(&cat_dir).unwrap();
    let st = AppState::with_sidecars(&cat_dir, cat, TOKEN.into(), 1, true).unwrap();
    let app = api::router(st.clone(), None);
    let (_, added) = call(&app, "POST", "/api/roots", Some(json!({"path": photos}))).await;
    let root = added["id"].as_u64().unwrap();
    assert!(
        until(|| async { call(&app, "GET", "/api/roots", None).await.1[0]["photos"] == 2 }).await
    );
    let (a, b) = (first_id(&app, "a.jpg").await, first_id(&app, "b.jpg").await);
    assert_eq!(photo(&app, a).await["xmp"], "none");

    // A mark writes the sidecar automatically.
    let marks = json!({"ids": [a], "change": {"rating": 3}});
    assert_eq!(
        call(&app, "POST", "/api/marks", Some(marks)).await.0,
        StatusCode::OK
    );
    assert!(until(|| async { photo(&app, a).await["xmp"] == "written" }).await);
    let text = std::fs::read_to_string(photos.join("a.jpg.xmp")).unwrap();
    assert_eq!(nr_xmp::read(&text).unwrap().rating, Some(3));

    // A deleted file shows as missing (through the watcher), then is relinked.
    let b_bytes = std::fs::read(photos.join("b.jpg")).unwrap();
    std::fs::remove_file(photos.join("b.jpg")).unwrap();
    assert!(until(|| async { photo(&app, b).await["missing"] == true }).await);
    std::fs::write(photos.join("sub/b renamed.jpg"), &b_bytes).unwrap();
    let bad = json!({"id": b, "path": dir.path().join("nope.jpg")});
    let (status, msg) = call(&app, "POST", "/api/photos/relink", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{msg}");
    let good = json!({"id": b, "path": photos.join("sub/b renamed.jpg")});
    assert_eq!(
        call(&app, "POST", "/api/photos/relink", Some(good)).await.1,
        json!({"id": b})
    );
    let info = photo(&app, b).await;
    assert_eq!(
        (info["missing"].clone(), info["file_name"].clone()),
        (json!(false), json!("b renamed.jpg"))
    );

    // Forget: only missing photos go, with their virtual copies, which go missing too.
    let uri = format!("/api/photos/{b}/virtual");
    let copy = call(&app, "POST", &uri, None).await.1["id"]
        .as_u64()
        .unwrap();
    std::fs::remove_file(photos.join("sub/b renamed.jpg")).unwrap();
    assert!(until(|| async { photo(&app, b).await["missing"] == true }).await);
    assert_eq!(photo(&app, copy).await["missing"], true);
    let (_, out) = call(
        &app,
        "POST",
        "/api/photos/forget-missing",
        Some(json!({"ids": [a, b]})),
    )
    .await;
    assert_eq!(out, json!({"removed": [b, copy]}));
    for id in [b, copy] {
        let uri = format!("/api/photos/{id}");
        assert_eq!(call(&app, "GET", &uri, None).await.0, StatusCode::NOT_FOUND);
    }

    // The whole folder moves; relinking the root brings its photos back.
    let moved = dir.path().join("Shoot moved");
    std::fs::rename(&photos, &moved).unwrap();
    assert!(until(|| async { photo(&app, a).await["missing"] == true }).await);
    let uri = format!("/api/roots/{root}/relink");
    let (status, _) = call(&app, "POST", &uri, Some(json!({"path": "/no/such"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        call(&app, "POST", &uri, Some(json!({"path": moved})))
            .await
            .0,
        StatusCode::OK
    );
    assert!(until(|| async { photo(&app, a).await["missing"] == false }).await);
    let info = photo(&app, a).await;
    assert!(info["path"].as_str().unwrap().contains("Shoot moved"));
    assert_eq!(info["rating"], 3);
}
