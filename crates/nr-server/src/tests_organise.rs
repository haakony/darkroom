use crate::{AppState, api};
use axum::{Router, body::Body, http::Request, http::StatusCode};
use nr_catalog::Catalog;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "testtoken";

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Vec<u8>) {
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
    (status, bytes.to_vec())
}

async fn json(app: &Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (status, bytes) = call(app, method, uri, body).await;
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, StatusCode::OK, "{method} {uri}: {text}");
    serde_json::from_slice(&bytes).unwrap()
}

async fn status(app: &Router, method: &str, uri: &str, body: Value) -> StatusCode {
    call(app, method, uri, Some(body)).await.0
}

/// The ids and the first extra array of a view reply.
async fn view(app: &Router, spec: Value) -> (Vec<u32>, Vec<u32>) {
    let (st, b) = call(app, "POST", "/api/view", Some(spec)).await;
    assert_eq!(st, StatusCode::OK);
    let hl = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let head: Value = serde_json::from_slice(&b[4..4 + hl]).unwrap();
    let n = head["count"].as_u64().unwrap() as usize;
    let words: Vec<u32> = b[4 + hl..]
        .chunks(4)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    let extra = words.get(2 * n..3 * n).map_or(vec![], <[u32]>::to_vec);
    (words[..n].to_vec(), extra)
}

/// Four photos in one folder, one second apart: a burst.
fn app() -> (tempfile::TempDir, Router) {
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
    cat.reload_index().unwrap();
    let st = AppState::new(&cat_dir, cat, TOKEN.into(), 1).unwrap();
    (dir, api::router(st, None))
}

#[tokio::test(flavor = "multi_thread")]
async fn keyword_routes() {
    let (_d, app) = app();
    let body = json!({"path": "places/Norway/Lofoten"});
    let lofoten = json(&app, "POST", "/api/keywords", Some(body)).await["id"].clone();
    let ch = json(
        &app,
        "POST",
        "/api/photos/keywords",
        Some(json!({"ids": [1, 2], "add": ["people/Ada", lofoten]})),
    )
    .await;
    let lofoten = lofoten.as_u64().unwrap() as u32;
    assert_eq!(ch["changed"][0][0], 1);
    assert_eq!(ch["changed"][0][1].as_array().unwrap().len(), 2);
    let list = json(&app, "GET", "/api/keywords", None).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["people", "Ada", "places", "Norway", "Lofoten"]);
    assert_eq!(list[4]["count"], 2);
    let norway = list[3]["id"].as_u64().unwrap();

    let (ids, _) = view(&app, json!({"filter": {"keywords": [norway]}})).await;
    assert_eq!(ids, [1, 2]);
    let (ids, _) = view(&app, json!({"filter": {"text": "ada", "rating_min": 2}})).await;
    assert_eq!(ids, [2]);
    let info = json(&app, "GET", "/api/photos/1", None).await;
    assert_eq!(
        info["keywords"][0],
        json!({"id": lofoten, "path": "places/Norway/Lofoten"})
    );
    assert_eq!(
        (info["albums"].clone(), info["stack"].clone()),
        (json!([]), Value::Null)
    );

    let uri = format!("/api/keywords/{lofoten}");
    json(
        &app,
        "PATCH",
        &uri,
        Some(json!({"name": "Lofotr", "parent": null})),
    )
    .await;
    let info = json(&app, "GET", "/api/photos/1", None).await;
    assert_eq!(info["keywords"][0]["path"], "Lofotr");
    assert_eq!(
        status(&app, "PATCH", &uri, json!({"name": "a/b"})).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(&app, "PATCH", "/api/keywords/99", json!({})).await,
        StatusCode::NOT_FOUND
    );
    let bad = json!({"ids": [1], "add": [99]});
    assert_eq!(
        status(&app, "POST", "/api/photos/keywords", bad).await,
        StatusCode::NOT_FOUND
    );

    let ch = json(
        &app,
        "POST",
        "/api/photos/keywords",
        Some(json!({"ids": [2], "remove": [lofoten]})),
    )
    .await;
    assert_eq!(ch["changed"][0][1].as_array().unwrap().len(), 1);
    let undone = json(&app, "POST", "/api/undo", None).await;
    assert_eq!(undone["kind"], "keywords");
    assert_eq!(undone["changed"][0][0], 2);
    assert_eq!(undone["changed"][0][1].as_array().unwrap().len(), 2);
    let gone = json(&app, "DELETE", &uri, None).await;
    assert_eq!(gone["photos"], 2);
    let (st, _) = call(&app, "DELETE", &uri, None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn album_and_stack_routes() {
    let (_d, app) = app();
    let id = |v: Value| v["id"].as_u64().unwrap();
    let set = id(json(
        &app,
        "POST",
        "/api/albums",
        Some(json!({"name": "Work", "kind": "set"})),
    )
    .await);
    let body = json!({"name": "Picks", "kind": "manual", "parent": set});
    let picks = id(json(&app, "POST", "/api/albums", Some(body)).await);
    let body = json!({"name": "Good", "kind": "smart", "spec": {"rating_min": 3}});
    let good = id(json(&app, "POST", "/api/albums", Some(body)).await);
    let bad = json!({"name": "x", "kind": "manual", "parent": picks});
    assert_eq!(
        status(&app, "POST", "/api/albums", bad).await,
        StatusCode::BAD_REQUEST
    );

    let uri = format!("/api/albums/{picks}/photos");
    let ch = json(&app, "POST", &uri, Some(json!({"add": [4, 2]}))).await;
    assert_eq!(
        ch,
        json!({"album": picks, "changed": [[2, [picks]], [4, [picks]]]})
    );
    json(&app, "POST", &uri, Some(json!({"add": [1], "before": 2}))).await;
    let (ids, _) = view(&app, json!({"filter": {"album": picks}, "sort": "album"})).await;
    assert_eq!(ids, [4, 1, 2]);
    let (ids, _) = view(&app, json!({"filter": {"album": good}})).await;
    assert_eq!(ids, [3, 4]);
    let (ids, _) = view(&app, json!({"filter": {"album": set, "rating_min": 2}})).await;
    assert_eq!(ids, [2, 4]);
    let undone = json(&app, "POST", "/api/undo", None).await;
    assert_eq!(undone, json!({"kind": "album", "changed": [[1, []]]}));
    let list = json(&app, "GET", "/api/albums", None).await;
    let counts: Vec<(Value, Value)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["name"].clone(), a["count"].clone()))
        .collect();
    assert_eq!(
        counts,
        [
            (json!("Good"), json!(2)),
            (json!("Picks"), json!(2)),
            (json!("Work"), json!(2))
        ]
    );
    assert_eq!(list[0]["spec"], json!({"rating_min": 3}));
    assert_eq!(list[1]["parent"], set);

    let edit = json!({"name": "Great", "spec": {"rating_min": 4}});
    json(&app, "PATCH", &format!("/api/albums/{good}"), Some(edit)).await;
    let (ids, _) = view(&app, json!({"filter": {"album": good}})).await;
    assert_eq!(ids, [4]);
    let move_out = json!({"parent": null});
    json(
        &app,
        "PATCH",
        &format!("/api/albums/{picks}"),
        Some(move_out),
    )
    .await;
    json(&app, "DELETE", &format!("/api/albums/{set}"), None).await;
    let info = json(&app, "GET", "/api/photos/4", None).await;
    assert_eq!(info["albums"], json!([picks]));
    let (st, _) = call(&app, "DELETE", &format!("/api/albums/{set}"), None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let stack = id(json(
        &app,
        "POST",
        "/api/stacks",
        Some(json!({"ids": [1, 2], "top": 2})),
    )
    .await);
    let spec = json!({"filter": {"collapse_stacks": true}, "extras": ["stack"]});
    assert_eq!(
        view(&app, spec.clone()).await,
        (vec![2, 3, 4], vec![2, 0, 0])
    );
    json(
        &app,
        "POST",
        &format!("/api/stacks/{stack}/top"),
        Some(json!({"photo": 1})),
    )
    .await;
    let info = json(&app, "GET", "/api/photos/2", None).await;
    assert_eq!(info["stack"], json!({"id": stack, "top": 1, "count": 2}));
    let bad = json!({"photo": 3});
    assert_eq!(
        status(&app, "POST", &format!("/api/stacks/{stack}/top"), bad).await,
        StatusCode::BAD_REQUEST
    );
    json(&app, "DELETE", &format!("/api/stacks/{stack}"), None).await;
    let auto = json(
        &app,
        "POST",
        "/api/stacks/auto",
        Some(json!({"ids": [1, 2, 3, 4], "by": "burst"})),
    )
    .await;
    assert_eq!(auto["ids"].as_array().unwrap().len(), 1);
    assert_eq!(view(&app, spec).await, (vec![1], vec![4]));
    let pair = json!({"ids": [1], "by": "pairs"});
    assert_eq!(
        status(&app, "POST", "/api/stacks/auto", pair).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}
