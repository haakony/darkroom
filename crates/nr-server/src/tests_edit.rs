use crate::tests_develop::{call, event, mean, ok, raw, setup};
use axum::http::StatusCode;
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread")]
async fn edits_render_history_and_thumbnails() {
    let (_dir, st, app, a, b) = setup().await;
    let mut rx = st.events.subscribe();
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{a}/edit"), None).await,
        Value::Null
    );
    let (_, _, before) = raw(&app, "GET", &format!("/api/thumbs/{a}"), None).await;

    let saved = ok(
        &app,
        "PUT",
        &format!("/api/photos/{a}/edit"),
        Some(json!({"doc": {"exposure": 1}})),
    )
    .await;
    assert_eq!(
        (saved["edit_ver"].clone(), saved["label"].clone()),
        (json!(1), json!("Exposure"))
    );
    let ver = saved["thumb_ver"].as_u64().unwrap();
    event(&mut rx, |e| {
        e["type"] == "thumb" && e["id"] == a && e["ver"] == ver
    })
    .await;
    let (_, _, after) = raw(&app, "GET", &format!("/api/thumbs/{a}?v={ver}"), None).await;
    assert!(
        mean(&after) > mean(&before) + 20.0,
        "the thumbnail shows the edit"
    );
    let doc = ok(&app, "GET", &format!("/api/photos/{a}/edit"), None).await;
    assert_eq!(
        (doc["exposure"].clone(), doc["v"].clone()),
        (json!(1.0), json!(1))
    );
    let info = ok(&app, "GET", &format!("/api/photos/{a}"), None).await;
    assert_eq!(
        (info["edit_ver"].clone(), info["master"].clone()),
        (json!(1), Value::Null)
    );

    let (status, headers, jpeg) = raw(
        &app,
        "POST",
        "/api/render",
        Some(json!({"id": a, "doc": {"exposure": 1}, "edge": 32})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/jpeg");
    assert_eq!(headers["x-nr-histogram"].len(), 512);
    assert_eq!(headers["x-nr-size"], "32x24");
    assert!(
        headers["server-timing"]
            .to_str()
            .unwrap()
            .contains("total;dur=")
    );
    let (_, _, plain) = raw(
        &app,
        "POST",
        "/api/render",
        Some(json!({"id": a, "doc": {"exposure": 1}, "before": true, "edge": 32})),
    )
    .await;
    assert!(mean(&jpeg) > mean(&plain) + 20.0);
    let missing = raw(
        &app,
        "POST",
        "/api/render",
        Some(json!({"id": 999, "doc": {}})),
    )
    .await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);
    let bad = call(
        &app,
        "PUT",
        &format!("/api/photos/{a}/edit"),
        Some(json!({"exposure": "x"})),
    )
    .await;
    assert_eq!(bad.0, StatusCode::BAD_REQUEST);

    ok(
        &app,
        "PUT",
        &format!("/api/photos/{a}/edit"),
        Some(json!({"exposure": 1, "contrast": 30})),
    )
    .await;
    let h = ok(&app, "GET", &format!("/api/photos/{a}/history"), None).await;
    let labels: Vec<Value> = h
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["label"].clone())
        .collect();
    assert_eq!(labels, [json!("Exposure"), json!("Contrast")]);
    let r = ok(
        &app,
        "POST",
        &format!("/api/photos/{a}/history/1/restore"),
        None,
    )
    .await;
    assert_eq!(
        (r["doc"]["contrast"].clone(), r["label"].clone()),
        (json!(0.0), json!("Restore: Exposure"))
    );
    let undo = ok(&app, "POST", "/api/undo", None).await;
    assert_eq!(undo["kind"], "edit");
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{a}/edit"), None).await["contrast"],
        json!(30.0)
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("/api/photos/{a}/history/9/restore"),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // Apply merges key by key and reports job progress.
    let job = ok(
        &app,
        "POST",
        "/api/edits/apply",
        Some(json!({"ids": [a, b], "doc": {"vibrance": 20}, "mode": "merge"})),
    )
    .await;
    let n = job["job"].clone();
    event(&mut rx, |e| {
        e["kind"] == "apply" && e["job"] == n && e["done"] == 2 && e["total"] == 2
    })
    .await;
    let da = ok(&app, "GET", &format!("/api/photos/{a}/edit"), None).await;
    let db = ok(&app, "GET", &format!("/api/photos/{b}/edit"), None).await;
    assert_eq!(
        (da["contrast"].clone(), da["vibrance"].clone()),
        (json!(30.0), json!(20.0))
    );
    assert_eq!(
        (db["exposure"].clone(), db["vibrance"].clone()),
        (json!(0.0), json!(20.0))
    );
    ok(
        &app,
        "POST",
        "/api/edits/apply",
        Some(json!({"ids": [b], "doc": {}, "mode": "replace"})),
    )
    .await;
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{b}/edit"), None).await,
        Value::Null
    );

    // Virtual copies share the file and start from the master's edit.
    let v = ok(&app, "POST", &format!("/api/photos/{a}/virtual"), None).await["id"]
        .as_u64()
        .unwrap();
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{v}"), None).await["master"],
        json!(a)
    );
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{v}/edit"), None).await,
        da
    );
    assert_eq!(
        raw(&app, "GET", &format!("/api/thumbs/{v}"), None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "DELETE", &format!("/api/photos/{a}/virtual"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    ok(&app, "DELETE", &format!("/api/photos/{v}/virtual"), None).await;
}
