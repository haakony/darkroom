use crate::smart::{SmartCtx, translate};
use serde_json::json;

fn ctx_run(rules: &str) -> Result<serde_json::Value, String> {
    let keywords = vec![
        (1, "Norway".to_owned()),
        (2, "Norwegian Sea".to_owned()),
        (3, "People".to_owned()),
    ];
    let folders = vec![(7, "/photos/2019".to_owned()), (8, "/photos".to_owned())];
    let ctx = SmartCtx {
        keywords: &keywords,
        folders: &folders,
        fold_case: false,
    };
    translate(&format!("s = {{ {rules} }}"), &ctx)
}

fn rule(c: &str, op: &str, v: &str) -> String {
    format!("{{ criteria = \"{c}\", operation = \"{op}\", value = {v}, }},")
}

fn all(rules: &[String]) -> Result<serde_json::Value, String> {
    ctx_run(&format!("{} combine = \"intersect\",", rules.concat()))
}

#[test]
fn translates_what_our_filter_can_say() {
    let r = all(&[rule("rating", ">", "2"), rule("rating", "<=", "4")]);
    assert_eq!(r, Ok(json!({"rating_min": 3, "rating_max": 4})));
    assert_eq!(
        all(&[rule("pick", "==", "-1")]),
        Ok(json!({"flags": ["reject"]}))
    );
    assert_eq!(
        all(&[rule("pick", "!=", "1")]),
        Ok(json!({"flags": ["none", "reject"]}))
    );
    let l = all(&[rule("labelText", "==", "\"Gelb\"")]);
    assert_eq!(l, Ok(json!({"labels": [2]})));
    let l = all(&[rule("labelColor", "!=", "\"none\"")]);
    assert_eq!(l, Ok(json!({"labels": [1, 2, 3, 4, 5]})));
    let k = all(&[rule("keywords", "any", "\"norw people\"")]);
    assert_eq!(k, Ok(json!({"keywords": [1, 2, 3]})));
    let k = all(&[rule("keywords", "words", "\"Norway\"")]);
    assert_eq!(k, Ok(json!({"keywords": [1]})));
    let day = 1_565_654_400; // 2019-08-13
    let d = all(&[rule("captureTime", "==", "\"2019-08-13\"")]);
    assert_eq!(d, Ok(json!({"time_min": day, "time_max": day + 86_399})));
    let d = all(&[rule("captureTime", ">", "\"2019-08-13\"")]);
    assert_eq!(d, Ok(json!({"time_min": day + 86_400})));
    let f = all(&[rule("folder", "beginsWith", "\"/photos/2019/\"")]);
    assert_eq!(f, Ok(json!({"folder": 7, "recursive": true})));
    let t = all(&[rule("filename", "any", "\"IMG_12\"")]);
    assert_eq!(t, Ok(json!({"text": "IMG_12"})));
    let u = ctx_run(&format!(
        "{}{} combine = \"union\",",
        rule("labelText", "==", "\"Red\""),
        rule("labelText", "==", "\"Blue\"")
    ));
    assert_eq!(u, Ok(json!({"labels": [1, 4]})));
    assert_eq!(ctx_run(""), Ok(json!({})), "no rules matches everything");
}

#[test]
fn refuses_what_it_cannot_say() {
    let no = |r: Result<serde_json::Value, String>| r.expect_err("should be refused");
    no(all(&[rule("captureTime", "inLast", "30")]));
    no(all(&[rule("rating", "!=", "3")]));
    no(all(&[rule("labelText", "==", "\"Teal\"")]));
    no(all(&[rule("keywords", "all", "\"norway people\"")]));
    no(all(&[rule("keywords", "noneOf", "\"People\"")]));
    no(all(&[rule("keywords", "any", "\"Paris\"")]));
    no(all(&[rule("folder", "==", "\"/elsewhere\"")]));
    no(all(&[rule("camera", "==", "\"X100\"")]));
    no(all(&[rule("filename", "any", "\"a b\"")]));
    no(all(&[
        rule("filename", "any", "\"a\""),
        rule("all", "any", "\"b\""),
    ]));
    no(ctx_run(&format!(
        "{}{} combine = \"union\",",
        rule("rating", "==", "5"),
        rule("pick", "==", "1")
    )));
    no(ctx_run(&format!(
        "{} combine = \"exclude\",",
        rule("rating", "==", "5")
    )));
    let nested =
        "{ { criteria = \"rating\", operation = \"==\", value = 1, }, combine = \"union\", },";
    no(ctx_run(nested));
    no(translate(
        "s = {",
        &SmartCtx {
            keywords: &[],
            folders: &[],
            fold_case: false,
        },
    ));
}
