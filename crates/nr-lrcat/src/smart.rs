//! Translates smart collection rules into our `Filter` JSON, or says why it cannot.

use crate::labels;
use crate::lua::{self, Lua};
use serde_json::{Map, Value, json};

/// What rules may refer to in our catalog.
pub struct SmartCtx<'a> {
    /// Every keyword: id and name.
    pub keywords: &'a [(u32, String)],
    /// Every folder: id and path key (see `paths::key`).
    pub folders: &'a [(u32, String)],
    pub fold_case: bool,
}

type Rule<'a> = &'a Lua;

/// Deepest rule group nesting translated; `Filter.any` itself nests to depth 8.
const MAX_GROUPS: usize = 6;

pub fn translate(rules: &str, ctx: &SmartCtx) -> Result<Value, String> {
    let v = lua::parse(rules.trim()).ok_or("the rules could not be read")?;
    group(&v, ctx, 0).map(Value::Object)
}

/// One rule group: "all of" rules fill one filter, "any of" rules become `any` sub-filters.
fn group(v: &Lua, ctx: &SmartCtx, depth: usize) -> Result<Map<String, Value>, String> {
    if depth > MAX_GROUPS {
        return Err("rule groups nested this deep have no equivalent".into());
    }
    let list = v.list();
    if depth > 0 && list.is_empty() {
        return Err("a rule without criteria has no equivalent".into());
    }
    let mut f = Map::new();
    match v.str("combine").unwrap_or("intersect") {
        "intersect" => {}
        "union" if list.len() <= 1 => {}
        "union" => return union(list, ctx, depth),
        other => return Err(format!("\"{other}\" matching has no equivalent")),
    }
    for r in list {
        if r.str("criteria").is_some() {
            rule(r, ctx, &mut f)?;
        } else if f.contains_key("any") {
            return Err("two nested rule groups in one group have no equivalent".into());
        } else {
            let sub = group(r, ctx, depth + 1)?;
            f.insert("any".into(), json!([sub]));
        }
    }
    Ok(f)
}

/// "Any of": one sub-filter per rule, folded into one list when every rule picks only
/// labels, or only flags.
fn union(list: &[Lua], ctx: &SmartCtx, depth: usize) -> Result<Map<String, Value>, String> {
    let mut subs = Vec::new();
    for r in list {
        subs.push(if r.str("criteria").is_some() {
            let mut sub = Map::new();
            rule(r, ctx, &mut sub)?;
            sub
        } else {
            group(r, ctx, depth + 1)?
        });
    }
    for key in ["labels", "flags"] {
        if subs.iter().all(|s| s.len() == 1 && s.contains_key(key)) {
            let mut all: Vec<Value> = vec![];
            for v in subs.iter().filter_map(|s| s[key].as_array()).flatten() {
                if !all.contains(v) {
                    all.push(v.clone());
                }
            }
            return Ok(Map::from_iter([(key.to_owned(), Value::Array(all))]));
        }
    }
    let any = subs.into_iter().map(Value::Object).collect();
    Ok(Map::from_iter([("any".to_owned(), Value::Array(any))]))
}

fn num(r: Rule) -> Result<f64, String> {
    match r.get("value") {
        Some(Lua::Num(n)) => Ok(*n),
        Some(Lua::Str(s)) => s.trim().parse().map_err(|_| format!("bad number {s:?}")),
        _ => Err("a rule has no value".into()),
    }
}

fn text(r: Rule, key: &str) -> Result<String, String> {
    match r.get(key) {
        Some(Lua::Str(s)) => Ok(s.trim().to_owned()),
        _ => Err("a rule has no text value".into()),
    }
}

fn flag_of(v: f64) -> Result<&'static str, String> {
    Ok(match v as i64 {
        1 => "pick",
        0 => "none",
        -1 => "reject",
        _ => return Err(format!("unknown flag value {v}")),
    })
}

fn label_of(r: Rule) -> Result<u8, String> {
    let t = text(r, "value")?;
    if t.eq_ignore_ascii_case("none") {
        return Ok(0);
    }
    labels::label(&t).ok_or_else(|| format!("unknown label {t:?}"))
}

/// Keeps only the members of `field` that are also in `allowed`.
fn narrow<T: Into<Value> + Clone>(f: &mut Map<String, Value>, field: &str, allowed: Vec<T>) {
    let allowed: Vec<Value> = allowed.into_iter().map(Into::into).collect();
    let next: Vec<Value> = match f.get(field).and_then(Value::as_array) {
        Some(old) => old
            .iter()
            .filter(|v| allowed.contains(v))
            .cloned()
            .collect(),
        None => allowed,
    };
    f.insert(field.into(), Value::Array(next));
}

fn set_once(f: &mut Map<String, Value>, field: &str, v: Value) -> Result<(), String> {
    if f.insert(field.into(), v).is_some() {
        return Err(format!("two rules on the same {field} have no equivalent"));
    }
    Ok(())
}

fn bound(f: &mut Map<String, Value>, field: &str, v: i64, low: bool) {
    let old = f.get(field).and_then(Value::as_i64);
    let v = match old {
        Some(o) if low => o.max(v),
        Some(o) => o.min(v),
        None => v,
    };
    f.insert(field.into(), v.into());
}

fn rule(r: Rule, ctx: &SmartCtx, f: &mut Map<String, Value>) -> Result<(), String> {
    let crit = r.str("criteria").unwrap_or_default();
    let op = r.str("operation").unwrap_or_default();
    let refuse = || Err(format!("the rule \"{crit} {op}\" has no equivalent"));
    match crit {
        "rating" => {
            let v = num(r)?.clamp(0.0, 5.0) as i64;
            match op {
                "==" => {
                    bound(f, "rating_min", v, true);
                    bound(f, "rating_max", v, false);
                }
                ">=" => bound(f, "rating_min", v, true),
                ">" => bound(f, "rating_min", v + 1, true),
                "<=" => bound(f, "rating_max", v, false),
                "<" => bound(f, "rating_max", v - 1, false),
                _ => return refuse(),
            }
        }
        "pick" => {
            let flag = flag_of(num(r)?)?;
            match op {
                "==" => narrow(f, "flags", vec![flag]),
                "!=" => narrow(
                    f,
                    "flags",
                    ["pick", "none", "reject"]
                        .into_iter()
                        .filter(|x| *x != flag)
                        .collect(),
                ),
                _ => return refuse(),
            }
        }
        "labelText" | "labelColor" => {
            let l = label_of(r)?;
            match op {
                "==" => narrow(f, "labels", vec![l]),
                "!=" => narrow(f, "labels", (0..=5u8).filter(|x| *x != l).collect()),
                _ => return refuse(),
            }
        }
        "keywords" => {
            let words: Vec<String> = text(r, "value")?
                .split_whitespace()
                .map(str::to_lowercase)
                .collect();
            if words.is_empty() || (words.len() > 1 && op != "any") {
                return refuse();
            }
            let hit = |name: &str, w: &str| match op {
                "any" | "all" => name.contains(w),
                "words" => name == w,
                "beginsWith" => name.starts_with(w),
                "endsWith" => name.ends_with(w),
                _ => false,
            };
            if !matches!(op, "any" | "all" | "words" | "beginsWith" | "endsWith") {
                return refuse();
            }
            let ids: Vec<u32> = ctx
                .keywords
                .iter()
                .filter(|(_, n)| words.iter().any(|w| hit(&n.to_lowercase(), w)))
                .map(|k| k.0)
                .collect();
            if ids.is_empty() {
                return Err(format!("no keyword matches {:?}", words.join(" ")));
            }
            set_once(f, "keywords", json!(ids))?;
        }
        "captureTime" => {
            let day = |k: &str| -> Result<i64, String> {
                let t = text(r, k)?;
                crate::time::day(&t).ok_or_else(|| format!("bad date {t:?}"))
            };
            const D: i64 = 86_400;
            let (lo, hi) = match op {
                "in" => (Some(day("value")?), Some(day("value2")? + D - 1)),
                "==" => (Some(day("value")?), Some(day("value")? + D - 1)),
                ">" => (Some(day("value")? + D), None),
                ">=" => (Some(day("value")?), None),
                "<" => (None, Some(day("value")? - 1)),
                "<=" => (None, Some(day("value")? + D - 1)),
                _ => return refuse(),
            };
            lo.into_iter().for_each(|t| bound(f, "time_min", t, true));
            hi.into_iter().for_each(|t| bound(f, "time_max", t, false));
        }
        "folder" => {
            let want = crate::paths::key(&text(r, "value")?, ctx.fold_case);
            let recursive = match op {
                "==" => false,
                "beginsWith" => true,
                _ => return refuse(),
            };
            let Some((id, _)) = ctx.folders.iter().find(|(_, k)| *k == want) else {
                return Err(format!("no library folder at {want:?}"));
            };
            set_once(f, "folder", json!(id))?;
            f.insert("recursive".into(), recursive.into());
        }
        // "Is" becomes a substring match as well, so "X100" also keeps an X100V's photos.
        "camera" => {
            let model = text(r, "value")?;
            let one = model.split_whitespace().count() == 1;
            let contains = one && matches!(op, "any" | "all" | "words" | "contains");
            if model.is_empty() || !(op == "==" || contains) {
                return refuse();
            }
            set_once(f, "camera", json!(model))?;
        }
        "filename" | "all" => {
            let words = text(r, "value")?;
            let one = !words.is_empty() && words.split_whitespace().count() == 1;
            if !one || !matches!(op, "any" | "all" | "words" | "contains") {
                return refuse();
            }
            set_once(f, "text", json!(words))?;
        }
        _ => return refuse(),
    }
    Ok(())
}
