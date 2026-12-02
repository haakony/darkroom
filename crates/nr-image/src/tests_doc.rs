use crate::doc::{EditDoc, label, merge};
use serde_json::json;

#[test]
fn missing_keys_take_defaults_and_values_are_clamped() {
    let d = EditDoc::parse(
        &json!({"exposure": 7, "wb": {"temp": 20}, "nr": {"luma": -5},
        "unknown": 1, "hsl": {"sat": [10, 0, 0, 0, 0, 0, 0, 200]}}),
    )
    .unwrap();
    assert_eq!(d.exposure, 5.0);
    assert_eq!((d.wb.temp, d.wb.tint), (20.0, 0.0));
    assert_eq!(d.nr.luma, 0.0);
    assert_eq!(d.hsl.sat[7], 100.0);
    assert_eq!(d.curve, vec![[0.0, 0.0], [1.0, 1.0]]);
    assert_eq!(d.sharpen.radius, 1.0);
    assert!(EditDoc::parse(&json!({"exposure": "lots"})).is_err());
    assert_eq!(EditDoc::parse(&json!(null)).unwrap(), EditDoc::default());
}

#[test]
fn the_contract_example_parses_to_the_default() {
    let v = json!({"v":1,"wb":{"temp":0,"tint":0},"exposure":0,"contrast":0,"highlights":0,
        "shadows":0,"whites":0,"blacks":0,"curve":[[0,0],[1,1]],"hsl":{"hue":[0,0,0,0,0,0,0,0],
        "sat":[0,0,0,0,0,0,0,0],"lum":[0,0,0,0,0,0,0,0]},"vibrance":0,"saturation":0,
        "lut":null,"crop":null,"sharpen":{"amount":0,"radius":1},"nr":{"luma":0,"color":0}});
    let d = EditDoc::parse(&v).unwrap();
    assert_eq!(d, EditDoc::default());
    let keys = |v: &serde_json::Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&d.to_value()), keys(&v));
    assert!(d.is_identity());
}

#[test]
fn identity_ignores_neutral_crop_and_zero_strength_lut() {
    let d = EditDoc::parse(&json!({"crop": {"x":0,"y":0,"w":1,"h":1,"angle":0},
        "lut": {"id": 3, "strength": 0}, "sharpen": {"radius": 2}}))
    .unwrap();
    assert!(d.crop.is_none() && d.lut.is_none());
    assert!(d.is_identity());
    let lut = EditDoc::parse(&json!({"lut": {"id": 3}})).unwrap();
    assert_eq!(lut.lut.unwrap().strength, 1.0);
    assert!(!lut.is_identity());
    let crop = EditDoc::parse(&json!({"crop": {"x": 0.8, "w": 0.5}}))
        .unwrap()
        .crop
        .unwrap();
    assert!((crop.w - 0.2).abs() < 1e-6);
}

#[test]
fn merge_goes_key_by_key_and_null_replaces() {
    let base = EditDoc::parse(&json!({"exposure": 1, "wb": {"temp": 10, "tint": 5},
        "lut": {"id": 2, "strength": 0.5}}))
    .unwrap()
    .to_value();
    let patch = json!({"wb": {"tint": -20}, "contrast": 30, "lut": null});
    let m = EditDoc::parse(&merge(&base, &patch)).unwrap();
    assert_eq!(m.exposure, 1.0);
    assert_eq!((m.wb.temp, m.wb.tint), (10.0, -20.0));
    assert_eq!(m.contrast, 30.0);
    assert!(m.lut.is_none());
    let arr = merge(
        &json!({"curve": [[0, 0], [1, 1]]}),
        &json!({"curve": [[0, 0.1]]}),
    );
    assert_eq!(arr, json!({"curve": [[0, 0.1]]}));
}

#[test]
fn labels_name_what_changed() {
    let a = EditDoc::default();
    let b = EditDoc {
        exposure: 1.0,
        ..a.clone()
    };
    assert_eq!(label(&a, &b), "Exposure");
    let c = EditDoc {
        contrast: 5.0,
        ..b.clone()
    };
    assert_eq!(label(&a, &c), "Exposure, Contrast");
    let d = EditDoc {
        vibrance: 5.0,
        ..c.clone()
    };
    assert_eq!(label(&a, &d), "3 settings");
    assert_eq!(label(&a, &a), "No change");
}
