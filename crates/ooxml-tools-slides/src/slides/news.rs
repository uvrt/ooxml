//! Owns: what a new slide says that `ppt_add_slide`'s call does not ([`added`]).
//!
//! Must not: read the deck (the tool hands over its answer).

use crate::args::AddSlide;
use ooxml_tools::news::News;
use serde_json::{json, Value};

/// The new slide `created`, the call's data `answer`: its placeholders' ids where no ref names it
/// (`$page/title`, `$page/2` reach those of one that has a ref, in later calls too); and, once for each
/// layout, its content area and what its placeholders are called after the slash.
pub(super) fn added(args: &AddSlide, answer: &Value, created: &[String]) -> News {
    let listed = answer.get("placeholders").and_then(Value::as_array);
    let listed = listed.map_or(&[][..], Vec::as_slice);
    let area = answer.get("content_area").cloned();
    let facts = json!({"content_area": area, "placeholders": listed.iter().map(called).collect::<Vec<_>>()});
    let news = News {
        shared: vec![("layouts", args.layout.clone(), facts)],
        ..News::made(created)
    };
    if args.ref_.as_ref().is_some_and(|name| !name.is_empty()) {
        return news;
    }
    let mut ids = listed.to_vec();
    for placeholder in ids.iter_mut().filter_map(Value::as_object_mut) {
        placeholder.shift_remove("box");
    }
    news.with("placeholders", ids)
}

/// What names a placeholder on its slide (`crate::placeholders`): its type where no other there is
/// of it, else its idx, which the answer gives for just those.
fn called(placeholder: &Value) -> Value {
    match (placeholder.get("idx"), placeholder.get("type").and_then(Value::as_str)) {
        (Some(idx), _) => Value::from(idx.to_string()),
        (None, Some("ctrTitle")) => Value::from("title"),
        (None, kind) => Value::from(kind),
    }
}
