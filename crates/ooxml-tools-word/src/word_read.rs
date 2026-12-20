//! `word_read`: the document as Markdown with an id comment before each block, paged
//! (today's `word_read`, `docx_agent/tools/read.py`).
//!
//! Owns: the tool's definition, its paging (a page breaks at a line end in its second
//! half; the cursor is `c<offset>`; only the page is read, `markdown::page`, so the length
//! is said on the last page), and the refusals of its arguments.
//!
//! Must not: write Markdown itself (`ooxml_word_model::markdown` does) or cache between
//! calls.

use crate::describe::cancelled;
use crate::version::Version;
use ooxml_base::Cancel;
use ooxml_tools::paging;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolArgs, ToolError, TryCall, WayOut};
use ooxml_word_model::address::expand_heading;
use ooxml_word_model::address::Address;
use ooxml_word_model::markdown::{page, RangeError, Stories};
use ooxml_word_model::view;
use serde_json::{json, Value};

/// Which view of the revisions to read.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Changes accepted.
    Final,
    /// Changes, comments and fields in place.
    Markup,
    /// Changes rejected.
    Original,
}

/// Which stories to read.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Story {
    /// The body.
    Body,
    /// The body, then headers, footers and notes.
    All,
}

/// `word_read`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "word_read", description = include_str!("word_read.md"), group = "core")]
pub struct WordRead {
    /// Document id.
    pub doc: String,
    /// Block, cell, span p:A..t:B (p:A.. to end), heading h:p:A or section s:2. Default body.
    #[arg(refs)]
    pub range: Option<String>,
    /// final: changes accepted; markup: changes, comments, fields in place. Default final.
    pub view: Option<View>,
    /// all adds headers, footers, notes. Default body.
    pub stories: Option<Story>,
    /// next_cursor of the previous page.
    pub cursor: Option<String>,
}

/// Room left for the envelope when a page is cut to the reply's characters.
const MARGIN: usize = 1_500;

/// `word_read` of a Word document `name` at one version of its package.
///
/// # Errors
/// `invalid_arguments` for a range with `stories=all` or a cursor this tool did not give;
/// `not_found` for a range that names nothing (with the ways out); `timeout` when
/// cancelled.
pub fn word_read(args: &WordRead, version: &Version<'_>, cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let stories = match args.stories {
        Some(Story::All) => Stories::All,
        _ => Stories::Body,
    };
    if args.range.is_some() && stories == Stories::All {
        let call = try_call(json!({"doc": args.doc, "stories": "all"}));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "stories=all reads whole stories: give no range with it",
            WayOut::call(call),
        )
        .at("range"));
    }
    let shown_view = match args.view {
        Some(View::Markup) => view::View::Markup,
        Some(View::Original) => view::View::Original,
        _ => view::View::Final,
    };
    cancel.check().map_err(cancelled)?;
    let docx = version.docx()?;
    // A heading's range is read, and named, as the span it is (today's `resolve`).
    // ... through the session's renames (a place id stamping renamed), as docx-agent's view
    let range = args
        .range
        .as_deref()
        .map(|r| expand_heading(&docx, &Address::from(version.follow(r))))
        .transpose()
        .map_err(|e| range_refusal(e, &args.doc))?;
    // Only the page is read: its characters and one more, which says whether one follows
    // (a cursor refused reads the first page's, for the range's refusal that comes first).
    let first_page = try_call(json!({"doc": args.doc}));
    let limit = version.limits.result_chars.saturating_sub(MARGIN).max(2000);
    let start = paging::offset(args.cursor.as_deref(), &first_page);
    let piece = page::from(
        &docx,
        range.as_ref(),
        shown_view,
        stories,
        *start.as_ref().unwrap_or(&0),
        limit + 1,
    )
    .map_err(|e| range_refusal(e, &args.doc))?;
    if let Some(refusal) = not_supported(&docx, shown_view, args) {
        return Err(refusal);
    }
    cancel.check().map_err(cancelled)?;
    let start = start?;
    let Some(piece) = piece else {
        return Err(paging::past_end(args.cursor.as_deref(), &first_page));
    };
    let rest: Vec<char> = piece.text.chars().collect();
    let (text, next) = paging::page_cut(&rest, piece.ends, start, limit);
    let end = start + text.chars().count();
    let shown = range.map_or_else(|| "the document".to_owned(), |r| r.as_str().to_owned());
    let view_name = match shown_view {
        view::View::Final => "final",
        view::View::Markup => "markup",
        view::View::Original => "original",
    };
    let mut done = Done::new(format!("Read {shown} ({view_name})"));
    done.data = Some(Value::from(text).into());
    // the length is known on the last page only (where the read reached the end): the
    // pages before it say none (decision word-read-total-last-page-2026-12-19)
    if next.is_none() {
        done.total = Some(end as u64);
    }
    done.next_cursor = next;
    Ok(done)
}

/// A reading in `view` not supported yet: the final view of a table with a cell's end
/// that Accept All takes away, refused with the markup view of the same range as the way
/// out.
fn not_supported(docx: &ooxml_word_model::docx::Docx, shown: view::View, args: &WordRead) -> Option<ToolError> {
    let shared = ooxml_word_model::markdown::read::Shared::of(docx);
    if shown != view::View::Final || !shared.cell_ends(docx) {
        return None;
    }
    let mut call = serde_json::Map::new();
    call.insert("doc".into(), Value::from(args.doc.as_str()));
    if let Some(range) = &args.range {
        call.insert("range".into(), Value::from(range.as_str()));
    }
    call.insert("view".into(), Value::from("markup"));
    let call = Value::Object(call);
    Some(ToolError::not_supported(
        &format!("word_read final view of {}", crate::CELL_ENDS),
        WayOut::call(try_call(call)),
    ))
}

/// `word_read` called with `arguments`.
pub(crate) fn try_call(arguments: Value) -> TryCall {
    TryCall {
        tool: "word_read".to_owned(),
        arguments: match arguments {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        },
        fill: Vec::new(),
    }
}

/// A range refused: the ids that would do, and the call that reads the whole document.
fn range_refusal(error: RangeError, doc: &str) -> ToolError {
    crate::refusal::address_refusal(error, "range", try_call(json!({"doc": doc})))
}

/// Registers `word_read` (the crate's [`crate::register`]).
pub(crate) fn register(r: &mut impl ooxml_tools::Registrar<crate::Word>) {
    r.read::<WordRead>(word_read);
}
