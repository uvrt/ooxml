//! Owns: the numbers copies kept unlike their sample's ([`super::boxes`]) as the reply says
//! them: once per shape of the sample and reason, whatever the number of copies (`kept_boxes`:
//! the sample's numbers, each copy's, who has one of their own and the call that gives all the
//! sample's), and a count on each copy (`not_followed`, kind `boxes`).
//!
//! Must not: decide what is kept.

use super::boxes::Said;
use super::own_numbers::Own;
use super::whose::Why;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A `not_followed` kind: numbers a copy is drawn by kept, unlike the sample's.
pub(super) const BOXES: &str = "boxes";
/// How many slides a reason names.
const NAMED: usize = 3;

/// A number a copy kept: the sample's shape's id, the copy's address of its shape, and it.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptBox {
    pub(super) sample: String,
    pub(super) at: String,
    pub(super) said: Said,
}

/// `value` in units of `unit` hundredths (127 EMU: points), whole where it is.
fn hundredths(value: &str, unit: i64) -> Value {
    let Ok(value) = value.parse::<i64>() else {
        return Value::Null;
    };
    let value = (value + unit / 2).div_euclid(unit);
    match i32::try_from(value) {
        Ok(part) if value % 100 != 0 => json!(f64::from(part) / 100.0),
        _ => json!(value / 100),
    }
}

/// The name of a number as the tools call it, and its `value` as they give it.
fn shown(name: &str, value: &str) -> (String, Value) {
    let text = |v: &str| match v {
        "" => Value::Null,
        v => Value::from(v),
    };
    let points = |v: &str| hundredths(v, 127);
    let degrees = |v: &str| hundredths(if v.is_empty() { "0" } else { v }, 600);
    match name {
        "x" | "y" | "w" | "h" => (name.to_owned(), points(value)),
        "rot" => ("rotation".to_owned(), degrees(value)),
        "fh" => ("flip_h".to_owned(), json!(value == "1")),
        "fv" => ("flip_v".to_owned(), json!(value == "1")),
        "g" if value.starts_with('~') => ("preset".to_owned(), json!("freeform")),
        "g" => ("preset".to_owned(), text(value)),
        "lw" => ("line width".to_owned(), points(value)),
        "lh" => ("line start".to_owned(), text(value.trim())),
        "lt" => ("line end".to_owned(), text(value.trim())),
        "crop" => (name.to_owned(), text(value)),
        _ => match (name.split_at_checked(1), name.strip_prefix("a:")) {
            (_, Some(guide)) if value.is_empty() => (guide.to_owned(), json!("default")),
            (_, Some(guide)) => {
                let number = value.strip_prefix("val ").and_then(|v| v.parse::<i64>().ok());
                (guide.to_owned(), number.map_or_else(|| text(value), Value::from))
            }
            (Some(("c", n)), _) => (format!("column {n}"), points(value)),
            (Some(("r", n)), _) => (format!("row {n}"), points(value)),
            _ => (name.to_owned(), text(value)),
        },
    }
}

/// `kept_boxes`: the numbers each copy (its slide, `s:259`) kept, by the sample's shapes in the
/// order they were followed; `own`: who has one of its own; `shape`: a sample's shape's
/// address and name by its id.
pub(super) fn kept_boxes<'c>(
    copies: impl Iterator<Item = (&'c str, &'c [KeptBox])>,
    own: &Own,
    shape: &dyn Fn(&str) -> (String, Option<String>),
) -> Vec<Value> {
    type Numbers = (Map<String, Value>, Map<String, Value>, BTreeSet<String>);
    let mut order: Vec<(String, Why)> = Vec::new();
    let mut entries: BTreeMap<(String, Why), Numbers> = BTreeMap::new();
    for (slide, kept) in copies {
        for KeptBox { sample, said, .. } in kept {
            let key = (sample.clone(), said.why);
            if !order.contains(&key) {
                order.push(key.clone());
            }
            let (theirs, mine, names) = entries.entry(key).or_default();
            let (name, value) = shown(&said.name, &said.sample);
            theirs.insert(name, value);
            let (name, value) = shown(&said.name, &said.own);
            let each = mine.entry(name).or_insert_with(|| json!({}));
            if let Some(each) = each.as_object_mut() {
                each.insert(slide.to_owned(), value);
            }
            names.insert(said.name.clone());
        }
    }
    let mut out = Vec::new();
    for key in order {
        let Some((theirs, mine, names)) = entries.remove(&key) else {
            continue;
        };
        let (address, name) = shape(&key.0);
        let all = format!("take: [\"{address}\"] moves all");
        let why = match key.1 {
            Why::Unknown => format!("nothing records what the sample had; {all}"),
            Why::Own => {
                let bare = |n: &str| n.split('@').next().unwrap_or_default().to_owned();
                let there = own
                    .iter()
                    .filter(|((id, n), _)| *id == key.0 && (n == "box" || names.contains(&bare(n))));
                let (mut slides, mut called) = (BTreeSet::<u32>::new(), BTreeSet::new());
                for ((_, n), who) in there {
                    slides.extend(who);
                    called.insert(shown(&bare(n), "").0);
                }
                let mut who: Vec<String> = slides.iter().take(NAMED).map(|id| format!("s:{id}")).collect();
                if slides.len() > NAMED {
                    who.push(format!("{} more", slides.len() - NAMED));
                }
                let (has, its) = if slides.len() == 1 {
                    ("has", "its")
                } else {
                    ("have", "their")
                };
                let called: Vec<String> = called.into_iter().collect();
                format!(
                    "the sample changed too, and {} {has} {its} own {}; {all}",
                    who.join(", "),
                    called.join(", ")
                )
            }
        };
        out.push(json!({"shape": address, "name": name, "why": why, "sample": theirs, "copies": mine}));
    }
    out
}

/// The entry of a copy that kept numbers, `name` its first such shape's.
pub(super) fn counted(kept: &[KeptBox], name: Option<String>) -> Option<Value> {
    let shapes: BTreeSet<&str> = kept.iter().map(|k| k.at.as_str()).collect();
    let count = shapes.len();
    Some(
        json!({"shape": kept.first()?.at, "name": name, "kind": BOXES, "count": count,
        "why": "sizes or places of its own kept: see kept_boxes"}),
    )
}
