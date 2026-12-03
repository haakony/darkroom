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
    no(all(&[rule("camera", "!=", "\"X100\"")]));
    no(all(&[rule("camera", "any", "\"Canon 5D\"")]));
    no(all(&[rule("filename", "any", "\"a b\"")]));
    no(all(&[
        rule("filename", "any", "\"a\""),
        rule("all", "any", "\"b\""),
    ]));
    no(ctx_run(&format!(
        "{}{} combine = \"union\",",
        rule("rating", "==", "5"),
        rule("captureTime", "inLast", "30")
    )));
    let group = |rules: &str, combine: &str| format!("{{ {rules} combine = \"{combine}\", }},");
    let two = group(&rule("rating", "==", "1"), "union").repeat(2);
    no(ctx_run(&format!("{two} combine = \"intersect\",")));
    let mut deep = rule("rating", "==", "1");
    for _ in 0..8 {
        deep = group(&deep, "intersect");
    }
    no(ctx_run(&deep));
    no(ctx_run("{ operation = \"==\", value = 1, },"));
    no(ctx_run(&format!(
        "{} combine = \"exclude\",",
        rule("rating", "==", "5")
    )));
    no(translate(
        "s = {",
        &SmartCtx {
            keywords: &[],
            folders: &[],
            fold_case: false,
        },
    ));
}

#[test]
fn any_of_rules_and_camera_rules() {
    let union = |rules: &[String]| ctx_run(&format!("{} combine = \"union\",", rules.concat()));
    let c = all(&[rule("camera", "==", "\"X100V\""), rule("rating", ">=", "3")]);
    assert_eq!(c, Ok(json!({"camera": "X100V", "rating_min": 3})));
    let c = all(&[rule("camera", "any", "\"Canon\"")]);
    assert_eq!(c, Ok(json!({"camera": "Canon"})));
    let u = union(&[rule("rating", "==", "5"), rule("pick", "==", "1")]);
    let five = json!({"rating_min": 5, "rating_max": 5});
    assert_eq!(u, Ok(json!({"any": [five, {"flags": ["pick"]}]})));
    let u = union(&[rule("pick", "!=", "1"), rule("pick", "==", "-1")]);
    assert_eq!(
        u,
        Ok(json!({"flags": ["none", "reject"]})),
        "flags fold into one list"
    );
    let u = union(&[
        rule("camera", "==", "\"X100\""),
        rule("keywords", "words", "\"Norway\""),
    ]);
    assert_eq!(
        u,
        Ok(json!({"any": [{"camera": "X100"}, {"keywords": [1]}]}))
    );
    // Rating 5 and (picked or red): a nested "any of" group inside "all of".
    let inner = format!(
        "{{ {}{} combine = \"union\", }},",
        rule("pick", "==", "1"),
        rule("labelText", "==", "\"Red\"")
    );
    let n = all(&[rule("rating", "==", "5"), inner]);
    let any = json!([{"any": [{"flags": ["pick"]}, {"labels": [1]}]}]);
    assert_eq!(n, Ok(json!({"rating_min": 5, "rating_max": 5, "any": any})));
    let one =
        "{ { criteria = \"rating\", operation = \"==\", value = 1, }, combine = \"union\", },";
    let one = ctx_run(one);
    assert_eq!(
        one,
        Ok(json!({"any": [{"rating_min": 1, "rating_max": 1}]}))
    );
}
