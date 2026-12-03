use crate::{AppState, api};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use nr_catalog::Catalog;
use nr_catalog::view::{Filter, SortKey, ViewSpec};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tower::ServiceExt;

const TOKEN: &str = "testtoken";

pub(crate) async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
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

/// Starts an import and waits up to 30 s for it to finish; returns the job.
async fn import(app: &Router, lrcat: &std::path::Path, dry_run: bool) -> Value {
    let body = json!({"path": lrcat, "dry_run": dry_run});
    let (status, started) = call(app, "POST", "/api/import/lrcat", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let uri = format!("/api/import/lrcat/{}", started["job"]);
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let (_, job) = call(app, "GET", &uri, None).await;
        if job["state"] != "running" {
            assert_eq!(job["state"], "done", "{job}");
            return job;
        }
        assert!(Instant::now() < end, "import did not finish: {job}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn photo(st: &AppState, name: &str) -> nr_catalog::PhotoInfo {
    let cat = st.cat.lock().unwrap();
    let id: u32 = cat
        .conn
        .query_row("SELECT id FROM photos WHERE file_name = ?1", [name], |r| {
            r.get(0)
        })
        .unwrap();
    cat.photo(id).unwrap().unwrap()
}

fn sidecars(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |rd| {
        rd.flatten()
            .map(|e| match e.path() {
                p if p.is_dir() => sidecars(&p),
                p => p.extension().is_some_and(|x| x == "xmp") as usize,
            })
            .sum()
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn lightroom_import_dry_run_import_and_again() {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("Photos");
    let trip = photos.join("2019/Trip");
    std::fs::create_dir_all(&trip).unwrap();
    for (i, p) in [
        "2019/Trip/a.jpg",
        "2019/Trip/b.jpg",
        "2019/Trip/c.jpg",
        "d.jpg",
    ]
    .iter()
    .enumerate()
    {
        image::RgbImage::from_fn(24, 16, |x, _| image::Rgb([x as u8 * 9, i as u8 * 60, 90]))
            .save(photos.join(p))
            .unwrap();
    }
    std::fs::write(trip.join("clip.mov"), b"not a photo").unwrap();
    let lrcat = dir.path().join("LR/Lightroom Catalog.lrcat");
    std::fs::create_dir_all(lrcat.parent().unwrap()).unwrap();
    nr_lrcat::sample::build(&lrcat, &photos, &dir.path().join("Gone"));

    let cat_dir = dir.path().join("cat");
    let st = AppState::new(&cat_dir, Catalog::open(&cat_dir).unwrap(), TOKEN.into(), 1).unwrap();
    // Imports follow the sidecar auto-write setting; this test keeps it off.
    st.cat.lock().unwrap().photos_changed.clear();
    let app = api::router(st.clone(), None);
    let mut events = st.events.subscribe();

    let bad = json!({"path": photos.join("d.jpg")});
    let (status, msg) = call(&app, "POST", "/api/import/lrcat", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{msg}");

    let dry = import(&app, &lrcat, true).await;
    let s = &dry["summary"];
    assert_eq!(s["dry_run"], true);
    assert_eq!(s["files"]["to_index"], 4);
    assert_eq!(
        (
            s["files"]["missing"].clone(),
            s["files"]["unsupported"].clone()
        ),
        (json!(1), json!(1))
    );
    assert_eq!(s["roots"][0]["status"], "new");
    assert_eq!(s["unknown_labels"], json!([{"text": "Teal", "count": 1}]));
    assert_eq!(call(&app, "GET", "/api/roots", None).await.1, json!([]));
    assert_eq!(call(&app, "GET", "/api/albums", None).await.1, json!([]));

    let job = import(&app, &lrcat, false).await;
    let s = &job["summary"];
    assert_eq!(
        (s["files"]["matched"].clone(), s["files"]["missing"].clone()),
        (json!(4), json!(1))
    );
    let roots: Vec<(Value, Value)> = s["roots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["status"].clone(), r["on_disk"].clone()))
        .collect();
    assert_eq!(
        roots,
        [
            (json!("added"), json!(true)),
            (json!("added"), json!(false))
        ]
    );
    let (_, listed) = call(&app, "GET", "/api/roots", None).await;
    assert_eq!(listed[0]["photos"], 4);
    let a = photo(&st, "a.jpg");
    assert_eq!((a.rating, a.label, a.missing), (3, 1, false));
    assert_eq!(a.keywords[0].path, "Places/Norway/Lofoten");
    let (b, c, x) = (
        photo(&st, "b.jpg"),
        photo(&st, "c.jpg"),
        photo(&st, "x.jpg"),
    );
    assert!(x.missing && x.rating == 4);
    assert_eq!(a.stack.as_ref().unwrap().top, b.id, "Lightroom's stack top");
    let (_, albums) = call(&app, "GET", "/api/albums", None).await;
    let norway = albums
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "Norway 2019")
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32;
    let spec = ViewSpec {
        filter: Filter {
            album: Some(norway),
            ..Default::default()
        },
        sort: SortKey::Album,
        ..Default::default()
    };
    assert_eq!(st.cat.lock().unwrap().view(&spec).ids, [c.id, a.id, x.id]);
    let skipped: Vec<&str> = s["smart_skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["name"].as_str().unwrap())
        .collect();
    assert_eq!(skipped, ["Recent"], "\"any of\" Mixed is translated");
    assert_eq!(s["virtual_copies"]["names"], json!(["a.jpg (Copy 1)"]));

    let (kw, al) = (
        call(&app, "GET", "/api/keywords", None).await.1,
        albums.clone(),
    );
    let again = import(&app, &lrcat, false).await;
    assert_eq!(again["summary"]["albums"]["created"], 0);
    assert_eq!(call(&app, "GET", "/api/keywords", None).await.1, kw);
    assert_eq!(call(&app, "GET", "/api/albums", None).await.1, al);
    assert_eq!(
        sidecars(&photos),
        0,
        "no sidecars written with auto-write off"
    );

    let mut kinds = Vec::new();
    while let Ok(m) = events.try_recv() {
        let v: Value = serde_json::from_str(&m).unwrap();
        if v["kind"] == "import" {
            kinds.push(v["phase"].as_str().unwrap().to_owned());
        }
    }
    for phase in ["read", "roots", "index", "apply", "done"] {
        assert!(
            kinds.iter().any(|k| k == phase),
            "no {phase} event in {kinds:?}"
        );
    }
}
