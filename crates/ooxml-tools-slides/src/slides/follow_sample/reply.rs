//! Owns: `ppt_follow_sample`'s reply as pptx-agent 0.1.27 words it from what following did
//! (its `Following` as JSON, full and brief: each copy's changed shapes listed, or counted):
//! `report: "actionable"` leaving the `own` entries out, counted per copy; the reply kept
//! within its budget ([`BUDGET`]) -- first the changed shapes counted, then the `own`
//! entries, then copies left out and listed under `left_out`, never cut silently -- and the
//! summary.
//!
//! Must not: follow, or read the deck.

use ooxml_tools::python_chars;
use serde_json::Value;

/// The reply's budget, characters of its data, when the session's limit is larger.
pub const BUDGET: usize = 12_000;

/// A `not_followed` entry's kind for the copy's own content, kept.
const OWN: &str = "own";

/// The reply's budget under the session's `max_result_chars`: [`BUDGET`], or that limit
/// less 2,000 where smaller.
#[must_use]
pub fn budget(max_result_chars: usize) -> usize {
    BUDGET.min(max_result_chars.saturating_sub(2000))
}

/// What the reply says.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// Its data.
    pub data: Value,
    /// What keeping to the budget did, for its warnings.
    pub notes: Vec<String>,
    /// Its summary.
    pub summary: String,
}

/// The reply of a follow (or its `preview`) whose `Following` is `full` and `brief` (0.1's
/// `to_json()` and `to_json(brief=True)`), within `budget` characters; `actionable`: the
/// `own` entries left out, counted.
#[must_use]
pub fn reply(mut full: Value, mut brief: Value, budget: usize, actionable: bool, preview: bool) -> Reply {
    let count = full.get("copies").and_then(Value::as_array).map_or(0, Vec::len);
    let sample = full
        .get("sample")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if actionable {
        without_own(&mut full);
        without_own(&mut brief);
    }
    let (data, notes) = within(full, budget, brief, !actionable);
    let attention = data
        .get("copies")
        .and_then(Value::as_array)
        .map_or(0, |copies| copies.iter().filter(|c| needs_handling(c)).count());
    let number = |key: &str| data.get(key).and_then(Value::as_u64).unwrap_or(0);
    let mut summary = format!(
        "{count} cop{} of {sample}: {} {}, {} already follow{}",
        if count == 1 { "y" } else { "ies" },
        number("followed"),
        if preview { "would follow" } else { "followed" },
        number("unchanged"),
        if preview { "ing" } else { "" },
    );
    if number("text_kept") > 0 {
        summary.push_str(&format!(", {} text kept", number("text_kept")));
    }
    if attention > 0 {
        summary.push_str(&format!(
            "; {attention} with something to handle (not_followed, overflows)"
        ));
    }
    Reply { data, notes, summary }
}

/// Whether a copy's entry has something to handle: a `not_followed` entry other than the
/// copy's own content, or an overflow.
fn needs_handling(entry: &Value) -> bool {
    entry["overflows"].as_array().is_some_and(|o| !o.is_empty())
        || entry["not_followed"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["kind"].as_str() != Some(OWN)))
}

/// `data`'s `not_followed` entries of kind `own` taken out, counted per copy as `own`; how
/// many were taken out.
fn without_own(data: &mut Value) -> usize {
    let mut total = 0;
    for entry in data["copies"].as_array_mut().into_iter().flatten() {
        let Some(object) = entry.as_object_mut() else { continue };
        let Some(Value::Array(items)) = object.get("not_followed") else {
            continue;
        };
        let kept: Vec<Value> = items
            .iter()
            .filter(|i| i["kind"].as_str() != Some(OWN))
            .cloned()
            .collect();
        let count = items.len() - kept.len();
        if count == 0 {
            continue;
        }
        total += count;
        if kept.is_empty() {
            object.shift_remove("not_followed");
        } else {
            object.insert("not_followed".into(), Value::from(kept));
        }
        object.insert("own".into(), Value::from(count));
    }
    total
}

/// `data`'s `kept_boxes` within `room` characters: each number's copies counted, then the
/// shapes past the room counted under `more`; whether anything was.
fn fewer_boxes(data: &mut Value, room: usize) -> bool {
    let Some(kept) = data.get_mut("kept_boxes").filter(|k| python_chars(k) > room) else {
        return false;
    };
    let mut size = 0;
    let entries = kept.as_array_mut().map(std::mem::take).unwrap_or_default();
    let (mut held, mut more) = (Vec::new(), 0);
    for mut entry in entries {
        for copies in entry
            .get_mut("copies")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(|c| c.values_mut())
        {
            *copies = Value::from(copies.as_object().map_or(0, serde_json::Map::len));
        }
        size += python_chars(&entry) + 2;
        if size <= room {
            held.push(entry);
        } else {
            more += 1;
        }
    }
    if more > 0 {
        held.push(serde_json::json!({"more": more}));
    }
    *kept = Value::from(held);
    true
}

/// `full` within `budget` characters: else `brief` (changed shapes counted), then the `own`
/// entries counted (where `own`), then copies left out (listed), those needing attention
/// kept first (0.1's `_fit`); with the notes saying so.
fn within(full: Value, budget: usize, mut data: Value, own: bool) -> (Value, Vec<String>) {
    let mut notes = Vec::new();
    if python_chars(&full) <= budget {
        return (full, notes);
    }
    notes.push(
        "changed shapes are counted per copy to keep the reply small; name a copy in copies with preview: true \
         to see its shapes"
            .to_owned(),
    );
    if own && python_chars(&data) > budget && without_own(&mut data) > 0 {
        notes.push(
            "not_followed entries of kind own (the copy's own content, kept) are counted per copy under own; \
             name a copy in copies with preview: true to list them"
                .to_owned(),
        );
    }
    if fewer_boxes(&mut data, budget / 2) {
        notes.push(
            "kept_boxes counts the copies of each number to keep the reply small; name a copy in copies with preview: \
             true to see its own"
                .to_owned(),
        );
    }
    let entries: Vec<Value> = data
        .get("copies")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut bare = data.clone();
    if let Some(object) = bare.as_object_mut() {
        object.insert("copies".into(), Value::Array(Vec::new()));
    }
    let mut size = python_chars(&bare) + 200;
    let mut ordered: Vec<(usize, &Value)> = entries.iter().enumerate().collect();
    ordered.sort_by_key(|(_, entry)| !needs_handling(entry));
    let (mut kept, mut left) = (Vec::new(), Vec::new());
    for (index, entry) in ordered {
        let cost = python_chars(entry) + 2;
        if size + cost <= budget {
            kept.push(index);
            size += cost;
        } else {
            left.push(entry["slide"].clone());
        }
    }
    if let Some(object) = data.as_object_mut() {
        if !left.is_empty() {
            notes.push(format!(
                "{} copies did not fit and are under left_out: call with copies naming some of them and preview: \
                 true to read theirs",
                left.len()
            ));
            object.insert("left_out".into(), Value::from(left));
        }
        kept.sort_unstable();
        let copies: Vec<Value> = kept.into_iter().filter_map(|i| entries.get(i).cloned()).collect();
        object.insert("copies".into(), Value::from(copies));
    }
    (data, notes)
}
