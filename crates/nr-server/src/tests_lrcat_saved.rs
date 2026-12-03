//! The Lightroom window's saved catalogs, and folder choices sent with an import.

use crate::tests_lrcat::call;
use crate::{AppState, api};
use axum::{Router, http::StatusCode};
use nr_catalog::Catalog;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

async fn run(app: &Router, body: Value) -> Value {
    let (status, started) = call(app, "POST", "/api/import/lrcat", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let uri = format!("/api/import/lrcat/{}", started["job"]);
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let (_, job) = call(app, "GET", &uri, None).await;
        if job["state"] != "running" {
            assert_eq!(job["state"], "done", "{job}");
            return job["summary"].clone();
        }
        assert!(Instant::now() < end, "import did not finish: {job}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_catalogs_and_folder_choices() {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("Photos");
    std::fs::create_dir_all(&photos).unwrap();
    image::RgbImage::new(24, 16)
        .save(photos.join("d.jpg"))
        .unwrap();
    let lrcat = dir.path().join("LR/Lightroom Catalog.lrcat");
    std::fs::create_dir_all(lrcat.parent().unwrap()).unwrap();
    nr_lrcat::sample::build(&lrcat, &photos, &dir.path().join("Gone"));
    let cat_dir = dir.path().join("cat");
    let st = AppState::new(
        &cat_dir,
        Catalog::open(&cat_dir).unwrap(),
        "testtoken".into(),
        1,
    );
    let st = st.unwrap();
    st.cat.lock().unwrap().photos_changed.clear();
    let app = api::router(st.clone(), None);

    let uri = "/api/import/catalogs";
    let bad = json!({"path": photos.join("d.jpg")});
    assert_eq!(
        call(&app, "POST", uri, Some(bad)).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, list) = call(&app, "POST", uri, Some(json!({"path": lrcat}))).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let saved = &list[0];
    assert_eq!(
        (saved["images"].clone(), saved["rated"].clone()),
        (json!(6), json!(5))
    );
    assert_eq!(
        (saved["exists"].clone(), saved["imported"].clone()),
        (json!(true), Value::Null)
    );

    let gone = nr_lrcat::paths::key(&dir.path().join("Gone").to_string_lossy(), false);
    let trip = nr_lrcat::paths::key(&photos.join("2019/Trip").to_string_lossy(), false);
    let choices = json!({ gone.clone(): null, trip: photos });
    let body = json!({"path": lrcat, "dry_run": false, "keep_missing": false, "choices": choices});
    let s = run(&app, body).await;
    assert_eq!(
        (s["files"]["skipped"].clone(), s["files"]["matched"].clone()),
        (json!(1), json!(1))
    );
    let rows = s["folders"].as_array().unwrap();
    let skipped = rows.iter().find(|f| f["lr"] == gone.as_str()).unwrap();
    assert_eq!(skipped["how"], "skipped");

    let (_, list) = call(&app, "GET", uri, None).await;
    assert!(list[0]["imported"].is_i64(), "{list}");
    assert_eq!(
        list[0]["changed"], 1,
        "d.jpg got its purple label and rating"
    );
    let (_, list) = call(&app, "DELETE", uri, Some(json!({"path": lrcat}))).await;
    assert_eq!(list, json!([]));
}
