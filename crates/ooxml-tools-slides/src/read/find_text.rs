//! Owns: the shared `find_text`'s deck handler ([`find_text`]), as pptx-agent 0.1.27's: every
//! match of a text (or a Python regular expression, `ooxml_tools::pyre`) in the deck's text
//! blocks -- the slides' (`stories` body, the default), the layouts', the masters' or all --
//! each with its address, kind, where it is and its context, paged by the list limit.
//!
//! Must not: change the deck.

use crate::call::DeckCall;
use crate::read::outline::{text_blocks, Scope, TextBlock};
use crate::read::read_slides::slide_numbers;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_tools::paging::page_list;
use ooxml_tools::pyre::PyRegex;
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_shared::{FindStories, FindText};
use serde_json::{Map, Value};

/// Characters of context on each side of a match.
const CONTEXT: usize = 40;

/// `find_text` on a deck.
///
/// # Errors
/// `invalid_arguments` for `range` (a document's), for `slides` with `stories` that search
/// no slides, and for slides the deck does not have; `refused` for a regular expression not
/// matched here as Python matches it; an internal error where a part cannot be read.
pub fn find_text(args: &FindText, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    if args.range.is_some() {
        let way_out = WayOut::names(["slides"]).unwrap_or_else(|| WayOut::one(Value::from("slides")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "range is for documents; a deck takes slides",
            way_out,
        )
        .at("range"));
    }
    let deck = call.deck;
    let pattern = match args.regex {
        Some(true) => Some(PyRegex::new(&args.text, false).map_err(|why| regex_refusal(args, &why.why))?),
        _ => None,
    };
    let (scope, named) = match args.stories {
        None | Some(FindStories::Body) => (Scope::Slides, "body"),
        Some(FindStories::Layouts) => (Scope::Layouts, "layouts"),
        Some(FindStories::Masters) => (Scope::Masters, "masters"),
        Some(FindStories::All) => (Scope::All, "all"),
    };
    if matches!(scope, Scope::Layouts | Scope::Masters) && args.slides.is_some() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("slides narrows the slides; stories={named} searches no slides"),
            WayOut::call(try_call(args)),
        )
        .at("slides"));
    }
    let chosen: Vec<usize> = match &args.slides {
        None => (1..=deck.slides().len()).collect(),
        Some(items) => slide_numbers(deck, items)?,
    };
    let blocks = text_blocks(deck, &chosen, scope).map_err(|e| ToolError::internal(e.to_string(), "find_text"))?;
    let needle: Vec<char> = args.text.chars().collect();
    let mut rows = Vec::new();
    for block in &blocks {
        let text: Vec<char> = block.text.chars().collect();
        let found = match &pattern {
            Some(regex) => regex.find(&block.text).map_err(|why| regex_refusal(args, &why.why))?,
            None => literal_matches(&text, &needle),
        };
        for (start, end) in found.into_iter().filter(|(s, e)| e > s) {
            rows.push(row(block, &text, start, end));
        }
    }
    let mut first = args.clone();
    first.cursor = None;
    let (shown, total, next) = page_list(&rows, args.cursor.as_deref(), call.limits.list_items, try_call(&first))?;
    let mut done = Done::new(format!("{total} match(es) for {}", repr_str(&args.text)));
    done.data = Some(Value::Array(shown));
    done.next_cursor = next;
    done.total = Some(total as u64);
    Ok(done)
}

/// Where `needle` occurs in `text`, left to right and not overlapping, as `re.finditer`
/// finds an escaped literal (an empty needle finds nothing that counts).
pub(crate) fn literal_matches(text: &[char], needle: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut at = 0;
    while at + needle.len() <= text.len() {
        if text.get(at..at + needle.len()) == Some(needle) {
            out.push((at, at + needle.len()));
            at += needle.len();
        } else {
            at += 1;
        }
    }
    out
}

/// A match's row (0.1's `_match`).
fn row(block: &TextBlock, text: &[char], start: usize, end: usize) -> Value {
    let mut data = Map::new();
    data.insert("address".into(), Value::from(block.address.clone()));
    data.insert("kind".into(), Value::from(block.kind));
    match &block.part {
        Some(part) => data.insert("on".into(), Value::from(part.clone())),
        None => data.insert("slide".into(), Value::from(block.slide)),
    };
    data.insert("context".into(), Value::from(context(text, start, end)));
    Value::Object(data)
}

/// Up to 40 characters each side of a match, `…` where cut, a line break as `↵`.
pub(crate) fn context(text: &[char], start: usize, end: usize) -> String {
    let left = start.saturating_sub(CONTEXT);
    let right = (end + CONTEXT).min(text.len());
    let middle: String = text.get(left..right).unwrap_or(&[]).iter().collect();
    let shown = format!(
        "{}{middle}{}",
        if left > 0 { "…" } else { "" },
        if right < text.len() { "…" } else { "" }
    );
    shown.replace('\u{b}', "↵")
}

/// `regex` refused for `why`, with the call that finds the text as written.
fn regex_refusal(args: &FindText, why: &str) -> ToolError {
    let mut call = args.clone();
    call.regex = None;
    ToolError::refusal(
        Refusal::Refused,
        format!("regex: this pattern is not matched here as Python matches it ({why}); find the text as it is written"),
        WayOut::call(try_call(&call)),
    )
    .at("regex")
}

/// `find_text` called with `args`.
fn try_call(args: &FindText) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(args.doc.as_str()));
    arguments.insert("text".into(), Value::from(args.text.as_str()));
    if let Some(regex) = args.regex {
        arguments.insert("regex".into(), Value::from(regex));
    }
    if let Some(cursor) = &args.cursor {
        arguments.insert("cursor".into(), Value::from(cursor.as_str()));
    }
    TryCall {
        tool: "find_text".to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
