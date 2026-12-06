//! Owns: `check` on a deck (pptx-agent 0.1's `shared_tools.check` and `measure`, with
//! ooxml-edit's refusals of a document's arguments): the slides asked for (all by default),
//! measured for what `include` asks -- fit and collisions ([`crate::checks::facts`], `boxes`
//! adding text boxes whose boxes overlap), each slide's problem and design facts (`facts`,
//! `design`: [`slide_facts`]), its empty paragraphs between text (`layout`:
//! [`empty_paragraphs`]) and the validation delta with the problems now (`validate`) -- the
//! facts kept per version by what was asked ([`crate::CheckMemo`]) and the reply's summary
//! counted as 0.1 counts it.
//!
//! The host does `include: ["numbers"]`, `scale` and the whole-deck `validation`.
//!
//! Must not: change the deck. `spacing` and `contrast` are refused as not supported yet
//! (their port is lane ph4-cs's CS2); so is a fit check of a deck holding slide numbers
//! written by reference (decision `deck-slide-refs-wait-for-t5b-2026-12-05`: their
//! `missing_slides` is T5b's).

mod empty_paragraphs;
mod slide_facts;

use crate::call::{DeckCall, SERVED};
use crate::checks::{facts, Wanted};
use crate::problems::validation;
use crate::read::read_slides::slide_numbers;
use ooxml_base::Cancel;
use ooxml_slides::provenance::tags::FACTS_TAG;
use ooxml_slides::Deck;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_shared::{Check, CheckInclude};
use ooxml_xml::view::{attr, elements, local};
use serde_json::{Map, Value};
use std::sync::Arc;

pub use empty_paragraphs::empty_paragraphs;
pub use slide_facts::slide_facts;

/// What a deck's check reports when `include` is left out (0.1's `DECK_FACTS`).
const DECK_FACTS: [CheckInclude; 3] = [CheckInclude::Fit, CheckInclude::Collisions, CheckInclude::Validate];

/// The facts the summary counts (0.1's count).
const COUNTED: [&str; 6] = [
    "overflows",
    "collisions",
    "off_slide",
    "small_text",
    "chart_title_font",
    "missing_slides",
];

/// The decision that keeps a fit check of a deck holding slide numbers written by reference
/// waiting for T5b, which ports their `missing_slides`.
pub const SLIDE_REFS_WAIT: &str = "deck-slide-refs-wait-for-t5b-2026-12-05";

/// `check` on a deck.
///
/// # Errors
/// 0.1's refusals of a document's arguments (`invalid_arguments` at the field), of a slide
/// the deck does not have (`not_found`); `not_supported` for `spacing`, `contrast` and a
/// fit check of a deck holding slide numbers by reference; `timeout` when `cancel` asks to
/// stop.
pub fn check(args: &Check, call: &DeckCall<'_>, cancel: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    refuse_document_arguments(args, call)?;
    for (name, given) in [
        ("spacing", args.spacing.is_some()),
        ("contrast", args.contrast.is_some()),
    ] {
        if given {
            return Err(waiting(&format!("check {name} on a deck")));
        }
    }
    let wanted: Vec<CheckInclude> = args.include.clone().unwrap_or_else(|| DECK_FACTS.to_vec());
    let has = |part: CheckInclude| wanted.contains(&part);
    if has(CheckInclude::Fit) && holds_slide_references(call.deck) {
        return Err(waiting("check of a deck holding slide numbers written by reference"));
    }
    let mut notes = Vec::new();
    for part in &wanted {
        match part {
            CheckInclude::Reflow | CheckInclude::Fields => notes.push(format!("{}: documents only", part.as_str())),
            CheckInclude::App => notes.push("app: no critique pass is registered for decks".to_owned()),
            _ => {}
        }
    }
    let deck = call.deck;
    let numbers = match &args.slides {
        Some(items) => slide_numbers(deck, items)?,
        None => (1..=deck.slides().len()).collect(),
    };
    let ids: Vec<u32> = numbers
        .iter()
        .filter_map(|n| deck.slides().get(n - 1).map(|s| s.id))
        .collect();
    let boxes = args.boxes.unwrap_or(false);
    let key = memo_key(&ids, &wanted, boxes, call.date);
    let memo = call.checking.memo.filter(|_| !call.batch);
    let found = match memo.and_then(|m| m.get(&key)) {
        Some(found) => found,
        None => {
            let found = Arc::new(measure(call, &ids, &wanted, boxes, cancel)?);
            if let Some(memo) = memo {
                memo.put(key, Arc::clone(&found));
            }
            found
        }
    };
    let mut data = Map::clone(&found);
    if !notes.is_empty() {
        data.insert("notes".into(), Value::from(notes));
    }
    let mut done = Done::new(summary(&data));
    done.data = Some(Value::Object(data));
    Ok(done)
}

/// The facts of slides `ids` that `wanted` asks for (0.1's `measure`).
fn measure(
    call: &DeckCall<'_>,
    ids: &[u32],
    wanted: &[CheckInclude],
    boxes: bool,
    cancel: &dyn Cancel,
) -> Result<Map<String, Value>, ToolError> {
    let has = |part: CheckInclude| wanted.contains(&part);
    let deck = call.deck;
    let mut data = Map::new();
    data.insert(
        "slides".into(),
        Value::from(ids.iter().map(|id| format!("s:{id}")).collect::<Vec<_>>()),
    );
    let asked = Wanted {
        fit: has(CheckInclude::Fit),
        collisions: has(CheckInclude::Collisions),
        boxes,
    };
    if asked.fit || asked.collisions {
        data.extend(facts(deck, ids, call.measuring(), call.checking.minimums, asked));
    }
    stopped(cancel, "check")?;
    if has(CheckInclude::Facts) || has(CheckInclude::Design) {
        let found = slide_facts(deck, ids, call.measuring(), has(CheckInclude::Facts))
            .map_err(|e| ToolError::internal(e.to_string(), "check"))?;
        data.insert("facts".into(), Value::from(found));
    }
    if has(CheckInclude::Layout) {
        let mut found = Vec::new();
        for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
            found.extend(empty_paragraphs(deck, entry).map_err(|e| ToolError::internal(e.to_string(), "check"))?);
        }
        let mut layout = Map::new();
        layout.insert("empty_paragraphs".into(), Value::from(found));
        data.insert("layout".into(), Value::Object(layout));
    }
    if has(CheckInclude::Validate) {
        let (now, delta) = validation(deck, call.baseline);
        let Value::Object(mut validate) = delta.to_json() else {
            unreachable!("a validation is an object")
        };
        validate.insert(
            "problems".into(),
            Value::from(
                now.iter()
                    .map(ooxml_tools::problems::Problem::to_json)
                    .collect::<Vec<_>>(),
            ),
        );
        data.insert("validate".into(), Value::Object(validate));
    }
    Ok(data)
}

/// What a check's facts are kept by: the slides, what it asked (once each, in order), the
/// boxes and the call's date (date fields are laid out at it).
fn memo_key(ids: &[u32], wanted: &[CheckInclude], boxes: bool, date: &str) -> String {
    let mut parts: Vec<&str> = wanted.iter().map(|p| p.as_str()).collect();
    parts.sort_unstable();
    parts.dedup();
    format!("{ids:?}|{}|{boxes}|{date}", parts.join(","))
}

/// The summary: the fit and collision facts counted, the new validation problems, and how
/// many texts hold empty paragraphs where `layout` was asked for (0.1's).
fn summary(data: &Map<String, Value>) -> String {
    let count: usize = COUNTED
        .iter()
        .filter_map(|k| data.get(*k).and_then(Value::as_array))
        .map(Vec::len)
        .sum();
    let new = data
        .get("validate")
        .and_then(|v| v.get("new"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mut said = format!("{count} fit/collision fact(s), {new} new validation problem(s)");
    if let Some(empty) = data
        .get("layout")
        .and_then(|l| l.get("empty_paragraphs"))
        .and_then(Value::as_array)
    {
        said.push_str(&format!(", {} text(s) with empty paragraphs", empty.len()));
    }
    said
}

/// ooxml-edit's refusals of a document's arguments on a deck, in its wrappers' order:
/// `min_size` and `styles` (a document's layout facts' measures), `range` and `copies` (a
/// document's blocks), then the handler's own `pages`.
fn refuse_document_arguments(args: &Check, call: &DeckCall<'_>) -> Result<(), ToolError> {
    let given = |name: &str| call.arguments.get(name).is_some_and(|v| !v.is_null());
    for name in ["min_size", "styles"] {
        if given(name) {
            return Err(refused(
                format!("{name} measures a document's layout (docx, include layout); leave it out here"),
                WayOut::call(without(call, name)),
                name,
            ));
        }
    }
    for name in ["range", "copies"] {
        if given(name) {
            return Err(refused(
                format!("check {name} names a document's blocks (docx); leave it out here"),
                WayOut::call(without(call, name)),
                name,
            ));
        }
    }
    if args.pages.is_some() {
        return Err(refused(
            "pages is for documents; a deck takes slides".to_owned(),
            WayOut::names(["slides"]).unwrap_or_else(|| WayOut::call(without(call, "pages"))),
            "pages",
        ));
    }
    Ok(())
}

fn refused(message: String, way_out: WayOut, field: &str) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field)
}

/// The call again without the argument `name`.
pub(crate) fn without(call: &DeckCall<'_>, name: &str) -> TryCall {
    let mut arguments = call.arguments.clone();
    arguments.remove(name);
    TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// A form of `check` not ported yet: refused, the tools a deck is served by the way out.
pub(crate) fn waiting(form: &str) -> ToolError {
    let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
    ToolError::not_supported(form, way_out)
}

/// Whether a shape of the deck keeps a slide number written by reference: a text fact whose
/// source is a slide (`{{slide:s:262}}`, 0.1's `slidenumbers`) in a tags part's `p:tag`. Decision
/// [`SLIDE_REFS_WAIT`]: T5b ports their facts and removes this.
pub(crate) fn holds_slide_references(deck: &Deck) -> bool {
    let package = deck.package();
    package
        .part_names()
        .iter()
        .filter(|name| name.starts_with("ppt/tags/"))
        .filter_map(|name| package.tree(name).ok().flatten())
        .any(|tree| {
            elements(tree.root())
                .filter(|e| local(e) == "tag" && attr(e, "name") == Some(FACTS_TAG))
                .filter_map(|e| attr(e, "val"))
                .filter_map(|val| serde_json::from_str::<Value>(val).ok())
                .any(|record| {
                    record.get("facts").and_then(Value::as_array).is_some_and(|facts| {
                        facts.iter().any(|f| {
                            f.get("source")
                                .and_then(Value::as_str)
                                .is_some_and(|s| s.starts_with("slide:"))
                        })
                    })
                })
        })
}

/// `tool`'s refusal to go on where `cancel` asks it to stop.
pub(crate) fn stopped(cancel: &dyn Cancel, tool: &str) -> Result<(), ToolError> {
    cancel.check().map_err(|error| match error {
        ooxml_base::BaseError::Cancelled => ToolError::failure(
            ooxml_tools::Failure::Timeout,
            format!(
                "{tool} stopped before it finished (the call was cancelled or ran past its deadline); nothing changed"
            ),
        ),
        other => ToolError::internal(other.to_string(), &format!("{tool}:cancel")),
    })
}

#[cfg(test)]
mod tests;
