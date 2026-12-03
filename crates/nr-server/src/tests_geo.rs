use crate::{AppState, api, geo};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use nr_catalog::Catalog;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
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
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, v)
}

async fn ok(app: &Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (status, v) = call(app, method, uri, body).await;
    assert_eq!(status, StatusCode::OK, "{method} {uri}");
    v
}

/// Four photos rated 1 to 4; photo 3 sits in Tokyo with no place name yet.
fn app() -> (tempfile::TempDir, Arc<AppState>, Router) {
    let dir = tempfile::tempdir().unwrap();
    let cat_dir = dir.path().join("cat");
    let mut cat = Catalog::open(&cat_dir).unwrap();
    cat.conn
        .execute_batch(
            "INSERT INTO roots VALUES (1, '/nowhere');
             INSERT INTO folders VALUES (1, 1, NULL, '');",
        )
        .unwrap();
    for id in 1..=4 {
        cat.conn
            .execute(
                "INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
                     capture_time, rating, added_time, synthetic)
                 VALUES (?1, 1, 'IMG_' || ?1 || '.jpg', 1, 0, 'jpeg', 1700000000 + ?1, ?1, 0, 1)",
                [id],
            )
            .unwrap();
    }
    cat.conn
        .execute(
            "UPDATE photos SET gps_lat = 35.69, gps_lon = 139.69 WHERE id = 3",
            [],
        )
        .unwrap();
    cat.reload_index().unwrap();
    let st = AppState::new(&cat_dir, cat, TOKEN.into(), 1).unwrap();
    let app = api::router(st.clone(), None);
    (dir, st, app)
}

async fn photos_event(rx: &mut Receiver<String>) -> Value {
    let msg = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("an event")
        .unwrap();
    let v: Value = serde_json::from_str(&msg).unwrap();
    assert_eq!(v["type"], "photos", "{msg}");
    v
}

#[tokio::test(flavor = "multi_thread")]
async fn backfill_names_existing_photos() {
    let (_d, st, app) = app();
    assert_eq!(
        ok(&app, "GET", "/api/photos/3", None).await["place"],
        Value::Null
    );
    let mut rx = st.events.subscribe();
    geo::start_backfill(&st);
    assert_eq!(photos_event(&mut rx).await["changed"], 1);
    let p = ok(&app, "GET", "/api/photos/3", None).await;
    assert_eq!(p["place"]["country"], "Japan");
    assert_eq!(p["place"]["cc"], "JP");
}

#[tokio::test(flavor = "multi_thread")]
async fn place_cluster_and_undo_routes() {
    let (_d, st, app) = app();
    let mut rx = st.events.subscribe();
    let body = json!({ "ids": [1, 2], "lat": 59.9139, "lon": 10.7522 });
    let placed = ok(&app, "POST", "/api/geo/place", Some(body)).await;
    assert_eq!(placed["changed"][1]["id"], 2);
    assert_eq!(placed["changed"][1]["place"]["city"], "Oslo");
    assert_eq!(placed["changed"][1]["place"]["admin1"], "Oslo");
    assert_eq!(photos_event(&mut rx).await["changed"], 2);
    let info = ok(&app, "GET", "/api/photos/1", None).await;
    assert_eq!(
        (info["gps_lat"].clone(), info["place"]["country"].clone()),
        (json!(59.9139), json!("Norway"))
    );

    let all = ok(&app, "POST", "/api/geo/clusters", Some(json!({ "z": 2 }))).await;
    assert_eq!(
        (all["total"].clone(), all["unplaced"].clone()),
        (json!(3), json!(1))
    );
    let counts: Vec<u64> = all["clusters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["count"].as_u64().unwrap())
        .collect();
    assert_eq!(counts.iter().sum::<u64>(), 3);
    let rated = json!({ "z": 10, "bbox": [0, 50, 20, 70], "filter": { "rating_min": 2 } });
    let one = ok(&app, "POST", "/api/geo/clusters", Some(rated)).await;
    assert_eq!(
        one["clusters"],
        json!([{ "lat": one["clusters"][0]["lat"], "lon": one["clusters"][0]["lon"],
        "count": 1, "id": 2, "sample": 2, "bbox": one["clusters"][0]["bbox"] }])
    );
    assert!((one["clusters"][0]["lat"].as_f64().unwrap() - 59.9139).abs() < 1e-4);
    let wrap = json!({ "z": 3, "bbox": [170, -10, 140, 80] });
    assert_eq!(
        ok(&app, "POST", "/api/geo/clusters", Some(wrap)).await["total"],
        3
    );
    let east = json!({ "z": 3, "bbox": [100, -10, -170, 80] });
    assert_eq!(
        ok(&app, "POST", "/api/geo/clusters", Some(east)).await["total"],
        1
    );

    let undo = ok(&app, "POST", "/api/undo", None).await;
    assert_eq!(undo["kind"], "gps");
    assert_eq!(
        undo["changed"][0],
        json!({ "id": 1, "lat": null, "lon": null, "place": null })
    );
    assert_eq!(photos_event(&mut rx).await["changed"], 2);
    assert_eq!(ok(&app, "POST", "/api/redo", None).await["kind"], "gps");
    let gone = json!({ "ids": [2], "lat": null, "lon": null });
    assert_eq!(
        ok(&app, "POST", "/api/geo/place", Some(gone)).await["changed"][0]["place"],
        Value::Null
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lookup_and_refusals() {
    let (_d, _st, app) = app();
    let bergen = ok(&app, "GET", "/api/geo/lookup?lat=60.39&lon=5.33", None).await;
    assert_eq!(
        (bergen["city"].clone(), bergen["cc"].clone()),
        (json!("Bergen"), json!("NO"))
    );
    assert_eq!(
        ok(&app, "GET", "/api/geo/lookup?lat=0&lon=-150", None).await,
        Value::Null
    );
    assert_eq!(
        call(&app, "GET", "/api/geo/lookup?lat=95&lon=0", None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let half = json!({ "ids": [1], "lat": 10.0 });
    assert_eq!(
        call(&app, "POST", "/api/geo/place", Some(half)).await.0,
        StatusCode::BAD_REQUEST
    );
    let far = json!({ "ids": [1], "lat": 91.0, "lon": 0.0 });
    assert_eq!(
        call(&app, "POST", "/api/geo/place", Some(far)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, "POST", "/api/geo/clusters", Some(json!({})))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn routes_survive_a_poisoned_catalog_lock() {
    let (_d, st, app) = app();
    let cat = st.cat.clone();
    let _ = std::thread::spawn(move || {
        let _held = cat.lock().unwrap();
        panic!("poison the catalog lock");
    })
    .join();
    assert!(st.cat.is_poisoned());
    let wide = json!({ "z": 1.14, "bbox": [-229.5, -1.65, 120.3, 5.185] });
    ok(&app, "POST", "/api/geo/clusters", Some(wide)).await;
    ok(&app, "GET", "/api/settings", None).await;
}
