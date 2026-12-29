//! Owns: the checks a batch's reply carries, by document ([`Checks`]): as the whole reply has them,
//! and a deck's as the short one tells them (decision short-batch-replies-2026-12-29): how many
//! slides were looked at, each fact that was found, `found: 0` where there is none. A fact that a
//! read after the batch's last change tells in the same words (a `check`) is left to it, and
//! `told_by_ops` names its op; but not where the reply is too long for its data to be sent.
//!
//! Must not: know a fact by its name, or leave one out that the reply tells nowhere else.

use ooxml_session::DocKind;
use ooxml_tools::{Outcome, ToolResult};
use serde_json::{Map, Value};

/// The slides that were looked at, told as a count.
const SLIDES: &str = "slides";
/// The slides a layout or a master shows on, which were looked at with it.
const AFFECTS: &str = "affects";
/// What the fields that explain or count a fact end in, after its name (`near_wrap_note`).
const OF_A_FACT: [&str; 3] = ["_note", "_total", "_left_out"];
/// The characters a reply may still be given once it has its checks: its document and version, the
/// notes on how the call was read.
const ROOM: usize = 1_000;

/// The checks of each document a batch names, in its order, each with the document's kind.
#[derive(Default)]
pub(crate) struct Checks(Vec<(String, Map<String, Value>, Option<DocKind>)>);

/// What a read after the batch's last change answered: its op, its document and its data.
type Later<'a> = (usize, &'a String, &'a Map<String, Value>);

impl Checks {
    /// With `checks`, those of the document `doc`.
    pub(crate) fn push(&mut self, doc: &str, checks: Map<String, Value>, kind: Option<DocKind>) {
        self.0.push((doc.to_owned(), checks, kind));
    }

    /// As the whole reply has them: one document's as they are, several's by document.
    pub(crate) fn whole(&self) -> Map<String, Value> {
        match self.0.as_slice() {
            [(_, checks, _)] => checks.clone(),
            all => by_document(all.iter().map(|(doc, checks, _)| (doc, checks.clone()))),
        }
    }

    /// As the short reply has them, but for what `later` tells: a deck's told short, or left out where
    /// there is nothing to say of it; any other document's as they are.
    fn short(&self, later: &[Later<'_>]) -> Map<String, Value> {
        let of = |(doc, checks, kind): &(String, Map<String, Value>, Option<DocKind>)| {
            let later: Vec<_> = later.iter().filter(|(_, of, _)| *of == doc).collect();
            match kind {
                Some(DocKind::Pptx) => told(checks, &later),
                _ => checks.clone(),
            }
        };
        match self.0.as_slice() {
            [one] => of(one),
            all => by_document(
                all.iter()
                    .map(|one| (&one.0, of(one)))
                    .filter(|(_, own)| !own.is_empty()),
            ),
        }
    }

    /// Gives the short reply `result` its checks. What the `reads` after the batch's last change (each
    /// an op, its document and its outcome) tell is left to them, unless the reply is longer than
    /// `limit` characters then: its data would be cut, and the facts with it.
    pub(crate) fn tell<'a>(&self, result: &mut ToolResult, reads: impl Iterator<Item = Later<'a>>, limit: usize) {
        let later = reads.filter_map(|(op, doc, read)| Some((op, doc, read.get("data")?.as_object()?)));
        let (left, all) = (self.short(&later.collect::<Vec<_>>()), self.short(&[]));
        let apart = left != all;
        give(result, left);
        if apart && result.to_text(None).chars().count() + ROOM > limit {
            give(result, all);
        }
    }
}

fn give(result: &mut ToolResult, checks: Map<String, Value>) {
    if let Outcome::Done(done) = &mut result.outcome {
        done.checks = checks;
    }
}

fn by_document<'a>(all: impl Iterator<Item = (&'a String, Map<String, Value>)>) -> Map<String, Value> {
    all.map(|(doc, checks)| (doc.clone(), Value::Object(checks))).collect()
}

/// A deck's `checks` as the short reply tells them, but for what `later` tells of it; empty where no
/// slide was looked at and nothing was found.
fn told(checks: &Map<String, Value>, later: &[&Later<'_>]) -> Map<String, Value> {
    let mut facts = Map::new();
    let mut ops: Vec<usize> = Vec::new();
    for (name, value) in checks.iter().filter(|(name, value)| *name != SLIDES && is_fact(value)) {
        let mut left = value.clone();
        for (op, _, data) in later {
            let less = without(&left, data.get(name));
            if less != left && !ops.contains(op) {
                ops.push(*op);
            }
            left = less;
        }
        if is_fact(&left) {
            facts.insert(name.clone(), left);
        }
    }
    let slides = checks.get(SLIDES).and_then(Value::as_array).map_or(0, Vec::len);
    let mut out = Map::new();
    out.insert(SLIDES.into(), Value::from(slides));
    for (name, value) in checks {
        let told = match OF_A_FACT.iter().find_map(|end| name.strip_suffix(end)) {
            _ if value.is_array() || value.is_object() || value.is_null() => facts.get(name),
            Some(fact) if checks.contains_key(fact) => facts.get(fact).map(|_| value),
            _ => {
                let there = later.iter().any(|(_, _, data)| data.get(name) == Some(value));
                (!there).then_some(value)
            }
        };
        out.extend(told.map(|value| (name.clone(), value.clone())));
    }
    if !ops.is_empty() {
        out.insert("told_by_ops".into(), Value::from(ops));
    } else if out.keys().all(|name| name == SLIDES || name == AFFECTS) {
        if slides == 0 {
            return Map::new();
        }
        out.insert("found".into(), Value::from(0));
    }
    out
}

/// Whether a field of the checks has something in it: an entry, or an object of which not every list
/// is empty (`validate` has a count beside its lists, of what the deck came with).
fn is_fact(value: &Value) -> bool {
    match value {
        Value::Array(entries) => !entries.is_empty(),
        Value::Object(fields) => {
            let lists: Vec<&Value> = fields.values().filter(|v| v.is_array() || v.is_object()).collect();
            !fields.is_empty() && (lists.is_empty() || lists.into_iter().any(is_fact))
        }
        _ => false,
    }
}

/// `value` without what `said`, the same field of a later read, says of it.
fn without(value: &Value, said: Option<&Value>) -> Value {
    match (value, said) {
        (Value::Array(entries), Some(Value::Array(said))) => {
            entries.iter().filter(|entry| !said.contains(entry)).cloned().collect()
        }
        (Value::Object(fields), Some(Value::Object(said)))
            if fields.iter().all(|(name, field)| said.get(name) == Some(field)) =>
        {
            Value::Null
        }
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    /// `checks` told short beside `later`, each read an op with its data.
    fn short(checks: Value, later: &[(usize, Value)]) -> Value {
        let later: Vec<_> = later.iter().map(|(op, data)| (*op, map(data.clone()))).collect();
        let doc = "d1".to_owned();
        let later: Vec<Later<'_>> = later.iter().map(|(op, data)| (*op, &doc, data)).collect();
        Value::Object(told(&map(checks), &later.iter().collect::<Vec<_>>()))
    }

    fn found() -> Value {
        json!({"slides": ["s:256", "s:257"], "affects": {"L2": []}, "overflows": [], "icons": [{"shape": "256.3"}, {"shape": "257.3"}],
            "icons_note": "icons: beside no row", "icons_total": 14, "rows_note": "rows_past: ...",
            "validate": {"new": [], "fixed": [], "baseline": 2}})
    }

    #[test]
    fn a_field_with_nothing_in_it_goes_and_the_slides_are_counted() {
        let checks = json!({"slides": ["s:256"], "overflows": [], "icons": {}, "contrast": null,
            "validate": {"new": [], "fixed": [], "baseline": 2}});
        assert_eq!(short(checks, &[]), json!({"slides": 1, "found": 0}));
        let affected = json!({"slides": ["s:256"], "affects": {"L2": ["s:256"]}, "overflows": []});
        assert_eq!(
            short(affected, &[]),
            json!({"slides": 1, "affects": {"L2": ["s:256"]}, "found": 0})
        );
        let new = json!({"new": [{"code": "x"}], "fixed": [], "baseline": 0});
        assert_eq!(
            short(json!({"slides": [], "validate": new}), &[]),
            json!({"slides": 0, "validate": new})
        );
        assert_eq!(short(json!({"slides": [], "overflows": []}), &[]), json!({}));
    }

    #[test]
    fn what_a_later_read_tells_is_left_to_it_and_its_note_too() {
        let all = json!({"slides": 2, "icons": [{"shape": "256.3"}, {"shape": "257.3"}],
            "icons_note": "icons: beside no row", "icons_total": 14, "rows_note": "rows_past: ..."});
        assert_eq!(short(found(), &[]), all);
        // one that asked nothing of the kind
        assert_eq!(
            short(found(), &[(4, json!({"slides": ["s:256", "s:257"], "overflows": []}))]),
            all
        );
        // one of one slide speaks for it alone
        let one = short(
            found(),
            &[(4, json!({"icons": [{"shape": "256.3"}], "icons_note": "other words"}))],
        );
        assert_eq!(
            one,
            json!({"slides": 2, "icons": [{"shape": "257.3"}], "icons_note": "icons: beside no row", "icons_total": 14,
                "rows_note": "rows_past: ...", "told_by_ops": [4]})
        );
        let both = json!({"icons": [{"shape": "257.3"}, {"shape": "256.3"}], "rows_note": "rows_past: ..."});
        assert_eq!(short(found(), &[(4, both)]), json!({"slides": 2, "told_by_ops": [4]}));
        let two = [
            (4, json!({"icons": [{"shape": "256.3"}]})),
            (6, json!({"icons": [{"shape": "257.3"}]})),
        ];
        assert_eq!(short(found(), &two)["told_by_ops"], json!([4, 6]));
    }

    /// A cut reply keeps the facts: they are left to an op only where its answer is sent.
    #[test]
    fn a_reply_too_long_for_its_data_keeps_the_facts_in_its_checks() {
        let mut checks = Checks::default();
        let icons = json!({"slides": ["s:256"], "icons": [{"shape": "256.3"}]});
        checks.push("d1", map(icons), Some(DocKind::Pptx));
        let read = map(json!({"data": {"icons": [{"shape": "256.3"}], "text": "x".repeat(5_000)}}));
        let mut done = ooxml_tools::Done::new("Ran 2 op(s) as one step");
        done.data = Some(Value::Object(read.clone()).into());
        let told = |limit| {
            let mut result = ToolResult::done(done.clone());
            checks.tell(&mut result, [(1, &"d1".to_owned(), &read)].into_iter(), limit);
            result.to_json().get("checks").cloned()
        };
        assert_eq!(told(24_000), Some(json!({"slides": 1, "told_by_ops": [1]})));
        assert_eq!(told(5_500), Some(json!({"slides": 1, "icons": [{"shape": "256.3"}]})));
    }

    #[test]
    fn several_documents_are_told_by_document_and_only_a_deck_short() {
        let mut checks = Checks::default();
        let empty = json!({"slides": [], "overflows": []});
        let one = json!({"slides": ["s:256"], "overflows": []});
        checks.push("d1", map(one), Some(DocKind::Pptx));
        checks.push("d2", map(empty.clone()), Some(DocKind::Pptx));
        checks.push("d3", map(json!({"reflow": []})), Some(DocKind::Docx));
        assert_eq!(
            Value::Object(checks.whole()),
            json!({"d1": {"slides": ["s:256"], "overflows": []}, "d2": empty, "d3": {"reflow": []}})
        );
        assert_eq!(
            Value::Object(checks.short(&[])),
            json!({"d1": {"slides": 1, "found": 0}, "d3": {"reflow": []}})
        );
    }
}
