use crate::people::{self, Analyse};
use crate::{AppState, api};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use image::{Rgb, RgbImage};
use nr_catalog::Catalog;
use nr_catalog::people::NewFace;
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

const TOKEN: &str = "testtoken";

pub(crate) async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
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
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await;
    (status, bytes.unwrap().to_vec())
}

pub(crate) async fn ok(app: &Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (status, b) = call(app, method, uri, body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{method} {uri}: {}",
        String::from_utf8_lossy(&b)
    );
    serde_json::from_slice(&b).unwrap()
}

/// Ids of the photos a filter keeps.
pub(crate) async fn view(app: &Router, filter: Value) -> Vec<u32> {
    let (st, b) = call(app, "POST", "/api/view", Some(json!({ "filter": filter }))).await;
    assert_eq!(st, StatusCode::OK);
    let hl = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let n = serde_json::from_slice::<Value>(&b[4..4 + hl]).unwrap()["count"]
        .as_u64()
        .unwrap();
    let mut ids: Vec<u32> = b[4 + hl..]
        .chunks(4)
        .take(n as usize)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    ids.sort();
    ids
}

fn emb(axis: usize, k: usize) -> Vec<f32> {
    let mut v = vec![0f32; 128];
    (v[axis], v[64 + k]) = (1.0, 0.6);
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter().map(|x| x / n).collect()
}

/// Reads faces off the colour: reddish photos show Ann, bluish ones Bob, green both.
struct Fake;

impl Analyse for Fake {
    fn faces(&self, img: &RgbImage) -> anyhow::Result<Vec<NewFace>> {
        let p = img.get_pixel(img.width() / 2, img.height() / 2).0;
        let face = |x: f32, axis: usize| NewFace {
            x,
            y: 0.3,
            w: 0.2,
            h: 0.3,
            score: 0.9,
            landmarks: [0.5; 10],
            embedding: emb(axis, p[0] as usize % 7 + p[2] as usize % 5),
        };
        Ok(match (p[0] > 150, p[2] > 150, p[1] > 150) {
            (true, _, _) => vec![face(0.2, 0)],
            (_, true, _) => vec![face(0.5, 1)],
            (_, _, true) => vec![face(0.1, 0), face(0.6, 1)],
            _ => vec![],
        })
    }
}

fn solid(path: &std::path::Path, rgb: [u8; 3]) {
    RgbImage::from_pixel(240, 160, Rgb(rgb)).save(path).unwrap();
}

/// A folder with two red photos, one blue, one green and one grey, indexed.
pub(crate) fn app() -> (tempfile::TempDir, Arc<AppState>, Router) {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("pics");
    std::fs::create_dir_all(&photos).unwrap();
    solid(&photos.join("a.jpg"), [200, 40, 40]);
    solid(&photos.join("b.jpg"), [220, 50, 30]);
    solid(&photos.join("c.jpg"), [30, 40, 210]);
    solid(&photos.join("d.jpg"), [20, 200, 30]);
    solid(&photos.join("e.jpg"), [90, 90, 90]);
    let cat_dir = dir.path().join("cat");
    let mut cat = Catalog::open(&cat_dir).unwrap();
    let (root, _) = nr_index::roots::add(&mut cat, &photos.canonicalize().unwrap()).unwrap();
    let st = AppState::with_sidecars(&cat_dir, cat, TOKEN.into(), 1, false).unwrap();
    st.indexer.queue_wait(root).recv().unwrap();
    let app = api::router(st.clone(), None);
    (dir, st, app)
}

pub(crate) fn pass(st: &AppState) -> u64 {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    let load = || -> anyhow::Result<Arc<dyn Analyse>> { Ok(Arc::new(Fake)) };
    people::run_pass(st, &pool, &load).unwrap()
}

pub(crate) fn photo_id(st: &AppState, name: &str) -> u32 {
    let cat = st.cat.lock().unwrap();
    let sql = "SELECT id FROM photos WHERE file_name = ?1";
    cat.conn.query_row(sql, [name], |r| r.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn pass_groups_faces_and_reports_progress() {
    let (_d, st, app) = app();
    st.faces.set_models(None);
    let off = ok(&app, "GET", "/api/people", None).await;
    assert_eq!(
        (off["models"].clone(), off["pass"]["state"].clone()),
        (json!(false), json!("off"))
    );
    assert_eq!(off["fetch"], "tools/fetch-models.sh");
    let mut rx = st.events.subscribe();
    let st2 = st.clone();
    let scanned = tokio::task::spawn_blocking(move || pass(&st2))
        .await
        .unwrap();
    assert_eq!(scanned, 5);
    let mut last = Value::Null;
    while let Ok(m) = rx.try_recv() {
        let v: Value = serde_json::from_str(&m).unwrap();
        if v["kind"] == "faces" {
            last = v;
        }
    }
    assert_eq!(
        last,
        json!({"type": "job", "kind": "faces", "done": 5, "total": 5})
    );
    let list = ok(&app, "GET", "/api/people?min=1", None).await;
    assert_eq!(
        (list["scanned"].clone(), list["faces"].clone()),
        (json!(5), json!(5))
    );
    let counts: Vec<u64> = list["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["count"].as_u64().unwrap())
        .collect();
    assert_eq!(counts, [3, 2], "Ann on a, b, d; Bob on c, d");
    let big = ok(&app, "GET", "/api/people", None).await;
    assert_eq!(big["people"].as_array().unwrap().len(), 2);
    let tiny = ok(&app, "GET", "/api/people?min=3", None).await;
    assert_eq!(tiny["people"].as_array().unwrap().len(), 1);
    // Done markers: a second pass has nothing to do, a changed file is scanned again.
    let st2 = st.clone();
    assert_eq!(
        tokio::task::spawn_blocking(move || pass(&st2))
            .await
            .unwrap(),
        0
    );
    let e = photo_id(&st, "e.jpg");
    st.cat
        .lock()
        .unwrap()
        .conn
        .execute("UPDATE photos SET file_mtime = 5 WHERE id = ?1", [e])
        .unwrap();
    let st2 = st.clone();
    assert_eq!(
        tokio::task::spawn_blocking(move || pass(&st2))
            .await
            .unwrap(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn crops_are_square_jpegs_from_the_unedited_photo() {
    let (_d, st, app) = app();
    let st2 = st.clone();
    tokio::task::spawn_blocking(move || pass(&st2))
        .await
        .unwrap();
    let a = photo_id(&st, "a.jpg");
    let face = ok(&app, "GET", &format!("/api/photos/{a}/faces"), None).await[0]["id"]
        .as_u64()
        .unwrap();
    let (status, jpeg) = call(
        &app,
        "GET",
        &format!("/api/faces/{face}/crop?size=64"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let img = image::load_from_memory(&jpeg).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (64, 64));
    assert!(img.get_pixel(32, 32).0[0] > 150, "cut from the red photo");
    let (again, cached) = call(
        &app,
        "GET",
        &format!("/api/faces/{face}/crop?size=64"),
        None,
    )
    .await;
    assert_eq!((again, cached), (StatusCode::OK, jpeg));
    assert_eq!(
        call(&app, "GET", "/api/faces/9999/crop", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn real_models_run_over_photos_without_faces() {
    let Some(dir) = nr_faces::models::find() else {
        eprintln!(
            "SKIPPED: face models missing; run {}",
            nr_faces::models::FETCH
        );
        return;
    };
    let (_d, st, app) = app();
    st.faces.set_models(Some(dir));
    people::start(&st);
    st.faces.wake();
    for _ in 0..600 {
        let l = ok(&app, "GET", "/api/people", None).await;
        if l["scanned"] == 5 && l["pass"]["state"] == "idle" {
            assert_eq!(
                (l["models"].clone(), l["faces"].clone()),
                (json!(true), json!(0))
            );
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the faces pass did not finish");
}
