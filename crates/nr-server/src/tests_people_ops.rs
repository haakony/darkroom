use crate::tests_people::{app, call, ok, pass, photo_id, view};
use axum::http::StatusCode;
use serde_json::{Value, json};

#[tokio::test(flavor = "multi_thread")]
async fn people_routes_name_merge_move_reject_and_undo() {
    let (_d, st, app) = app();
    let st2 = st.clone();
    tokio::task::spawn_blocking(move || pass(&st2))
        .await
        .unwrap();
    let (a, c, d) = (
        photo_id(&st, "a.jpg"),
        photo_id(&st, "c.jpg"),
        photo_id(&st, "d.jpg"),
    );
    let on_d = ok(&app, "GET", &format!("/api/photos/{d}/faces"), None).await;
    assert_eq!(on_d.as_array().unwrap().len(), 2);
    let (ann_face, bob_face) = (on_d[0].clone(), on_d[1].clone());
    let (ann, bob) = (
        ann_face["person"].as_u64().unwrap(),
        bob_face["person"].as_u64().unwrap(),
    );
    assert_eq!(
        (ann_face["state"].as_str(), ann_face["name"].clone()),
        (Some("auto"), Value::Null)
    );
    let faces = ok(&app, "GET", &format!("/api/people/{ann}/faces"), None).await;
    assert_eq!(faces.as_array().unwrap().len(), 3);
    assert_eq!(view(&app, json!({ "person": ann })).await.len(), 3);

    let named = ok(
        &app,
        "PATCH",
        &format!("/api/people/{ann}"),
        Some(json!({"name": "Ann"})),
    )
    .await;
    assert_eq!(named["person"].as_u64(), Some(ann));
    let info = ok(&app, "GET", &format!("/api/photos/{a}"), None).await;
    assert_eq!(info["people"], json!([{"id": ann, "name": "Ann"}]));
    let undo = ok(&app, "POST", "/api/undo", None).await;
    assert_eq!(undo["kind"], "people");
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{a}"), None).await["people"],
        json!([])
    );
    ok(&app, "POST", "/api/redo", None).await;

    let bob_named = ok(
        &app,
        "POST",
        "/api/people",
        Some(json!({"name": "Bob", "faces": [bob_face["id"]]})),
    )
    .await;
    let bob2 = bob_named["person"].as_u64().unwrap();
    assert_ne!(bob2, bob);
    let merged = ok(
        &app,
        "POST",
        &format!("/api/people/{bob}/merge"),
        Some(json!({"into": bob2})),
    )
    .await;
    assert_eq!(merged["person"].as_u64(), Some(bob2));
    let mut both = [c, d];
    both.sort();
    assert_eq!(view(&app, json!({ "person": bob2 })).await, both);
    let moved = ok(
        &app,
        "POST",
        "/api/faces/move",
        Some(json!({"faces": [bob_face["id"]], "person": ann})),
    )
    .await;
    assert_eq!(moved["photos"], json!([d]));
    let rejected = ok(
        &app,
        "POST",
        "/api/faces/reject",
        Some(json!({"faces": [ann_face["id"]], "reason": "not_face"})),
    )
    .await;
    assert_eq!(rejected["person"], Value::Null);
    assert_eq!(
        ok(&app, "GET", &format!("/api/photos/{d}/faces"), None)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let bad = |m: &'static str, u: String, b: Value| {
        let app = app.clone();
        async move { call(&app, m, &u, Some(b)).await.0 }
    };
    assert_eq!(
        bad("PATCH", "/api/people/9999".into(), json!({"name": "X"})).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        bad("PATCH", format!("/api/people/{ann}"), json!({"name": null})).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        bad(
            "POST",
            format!("/api/people/{ann}/merge"),
            json!({"into": ann})
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        bad(
            "POST",
            "/api/faces/reject".into(),
            json!({"faces": [1], "reason": "maybe"})
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(&app, "GET", "/api/people/9999/faces", None).await.0,
        StatusCode::NOT_FOUND
    );
}
