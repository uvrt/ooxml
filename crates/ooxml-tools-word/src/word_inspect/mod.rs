//! `word_inspect`: the exact formatting of blocks (today's `word_inspect`,
//! `docx_agent/tools/read.py`, over docx-agent's `state`, `docx_agent/state.py`, schema
//! `docx-agent/state` version 1): each paragraph's style, Markdown construct, list, text,
//! effective formatting and runs, links, bookmarks, notes, comments, revisions, pictures,
//! drawings, controls and fields; each table's cells with their fill and drawn text colour;
//! the notes, comments and revisions the blocks reference, the styles they use, and for a
//! cell its own properties.
//!
//! Owns: the tool's definition and the reply's shape, key for key as today's; its
//! `detail` (`outline`: each block's id, style, construct, level and text head, a table's
//! shape) and its pages (`cursor`, round 70 B3: whole top-level blocks within the reply's
//! budget, the cursor bound to the target and the version; [`call`], [`paging`]).
//!
//! With `layout: true` each block (and each block of the notes shown) gets where it is laid
//! out, asked once for them all -- of the host's [`crate::Placer`] where it gives one, else
//! of the call's own layout of the version (`placing`) -- in the place docx-agent's `state`
//! keeps for it.
//!
//! Must not: lay out but through the call's layout (without a placer or a layout
//! `layout: true` is refused with the call that works), read addresses itself (the address
//! resolver does), or cache between calls.

mod blocks;
mod call;
mod extras;
mod out;
mod paging;
mod placing;

pub(crate) use extras::comments_with_anchors;

use crate::describe::cancelled;
use crate::pages::NotLaid;
use crate::refusal::address_refusal;
use crate::version::Version;
use call::Call;
use ooxml_base::Cancel;
use ooxml_tools::{ArgEnum, Data, Done, Refusal, ToolArgs, ToolError, TryCall, WayOut};
use ooxml_word_model::address::Address;
use ooxml_word_model::markdown::read::Reader;
use ooxml_word_model::markdown::select::{select, window};
use ooxml_word_model::view::View;
use out::Out;
use serde_json::{json, Map, Value};
use std::ops::Range;

/// How much of each block `word_inspect` gives.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Each block's id, style, construct and level, its text's head; a table's shape.
    Outline,
    /// Everything.
    Full,
}

/// `word_inspect`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "word_inspect", description = include_str!("word_inspect.md"), group = "word_text")]
pub struct WordInspect {
    /// Document id.
    pub doc: String,
    /// A block, cell t:X/c1,1, span p:A..t:B (p:A.. to the end) or section.
    #[arg(refs)]
    pub target: String,
    /// Also each block's page, top and bottom. Default false.
    pub layout: Option<bool>,
    /// outline: ids, styles, short text. Default full.
    pub detail: Option<Detail>,
    /// "" for the first page; then next_cursor.
    pub cursor: Option<String>,
}

/// Room left for the envelope when a page is cut to the reply's characters.
const MARGIN: usize = 1_500;

/// `word_inspect` on a Word document at one version.
///
/// Without `cursor` the reply is whole, as before paging (one over the reply's budget is
/// cut by the envelope, which then names the paged call); with one, it is a page of whole
/// top-level blocks within the budget, with `next_cursor` where more follow.
///
/// # Errors
/// The address resolver's refusal of `target`; `refused` for `layout: true` where the
/// version has no placer, or a cursor of another version; `invalid_arguments` for a cursor
/// not given for this target, or past the end; `internal` where its placer could not place
/// the blocks; `timeout` when cancelled.
pub fn word_inspect(args: &WordInspect, version: &Version<'_>, cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let placer = placer_of(args, version)?;
    let docx = version.docx()?;
    if let Some(refusal) = not_supported(&docx, args) {
        return Err(refusal);
    }
    let mut reader = Reader::new(&docx, View::Final);
    let target = Address::from(version.follow(&args.target));
    let call = Call {
        args,
        docx: &docx,
        target: target.as_str(),
        style: cell_style(&docx, target.as_str()),
        placer,
        cancel,
    };
    let Some(given) = args.cursor.as_deref() else {
        let selected = select(&mut reader, Some(&target)).map_err(|e| target_refusal(args, e))?;
        cancel.check().map_err(cancelled)?;
        let (data, _) = call.reply(&mut reader, &call::lists(&selected))?;
        let mut done = Done::new(format!("Inspected {}", args.target));
        done.data = Some(data);
        // what a reply over the budget is cut to names the paged call (rule 4)
        let mut paged = args.clone();
        paged.cursor = Some(String::new());
        done.ask = Some(try_call(&paged));
        return Ok(done);
    };
    let budget = version.limits.result_chars.saturating_sub(MARGIN).max(2_000);
    let mut again = args.clone();
    again.cursor = Some(String::new());
    let first = try_call(&again);
    let at = |valid: Range<usize>| paging::start(given, &args.target, version.number, valid, &first);
    // a story or a span is read in windows of its groups, only those a page holds; any other
    // target is selected whole and paged by its records
    let page = match window(&mut reader, Some(&target)) {
        Some(window) => {
            let from = at(window.first..window.last + 1)?;
            call.window_page(&window, from, budget)?
        }
        None => {
            let selected = select(&mut reader, Some(&target)).map_err(|e| target_refusal(args, e))?;
            cancel.check().map_err(cancelled)?;
            let units = call::units(&selected);
            let from = at(0..units.len())?;
            call.records_page(&mut reader, &selected, &units, from, budget)?
        }
    };
    let mut done = Done::new(format!(
        "Inspected {}: blocks {}-{} of {}",
        args.target,
        (page.before + 1).min(page.before + page.count),
        page.before + page.count,
        page.total
    ));
    done.data = Some(page.data);
    done.total = Some(page.total as u64);
    let next = page.next.map(|at| paging::cursor(version.number, &args.target, at));
    // a page over the budget is one block alone: the envelope cuts it, naming the next page
    // or else the block's outline
    let mut ask = args.clone();
    if let Some(next) = &next {
        ask.cursor = Some(next.clone());
        done.ask = Some(try_call(&ask));
    } else if args.detail != Some(Detail::Outline) {
        ask.detail = Some(Detail::Outline);
        done.ask = Some(try_call(&ask));
    }
    done.next_cursor = next;
    Ok(done)
}

/// The address resolver's refusal of `target`, with reading the body as the way out.
fn target_refusal(args: &WordInspect, error: ooxml_word_model::markdown::RangeError) -> ToolError {
    let mut first = args.clone();
    first.target = "body".to_owned();
    first.cursor = args.cursor.as_ref().map(|_| String::new());
    address_refusal(error, "target", try_call(&first))
}

/// The table style a cell's blocks are read in, where `target` is a cell (today's model
/// reads them so).
fn cell_style(docx: &ooxml_word_model::docx::Docx, target: &str) -> Option<String> {
    ooxml_word_model::address::in_table(docx, target)
        .ok()
        .flatten()
        .filter(|found| found.column.is_some())
        .and_then(|found| {
            found
                .part
                .ids
                .tables()
                .get(found.table)
                .map(|t| ooxml_word_model::markdown::read::table_style(&t.element))
        })
}

/// The reply's parts, each written or gathered.
struct Parts {
    /// A cell's own properties, where the target is a cell.
    cell: Option<Value>,
    styles: Value,
    blocks: Out,
    notes: Out,
    comments: Value,
    revisions: Value,
}

impl Parts {
    /// The reply's data, its blocks' placements answered by `answers`.
    fn reply(self, answers: &[Map<String, Value>]) -> Result<(Data, usize), ToolError> {
        // the keys in today's order, each but the cell's only where Python reads it as true
        // (`if state.get(key)`)
        let mut data = Out::default();
        data.open(b'{');
        if let Some(found) = self.cell {
            data.field("cell", &found);
        }
        if !is_empty(&self.styles) {
            data.field("styles", &self.styles);
        }
        if !self.blocks.is_empty_container() {
            data.key("blocks");
            data.spliced(self.blocks, answers);
        }
        if !self.notes.is_empty_container() {
            data.key("notes");
            data.spliced(self.notes, answers);
        }
        for (key, value) in [("comments", self.comments), ("revisions", self.revisions)] {
            if !is_empty(&value) {
                data.field(key, &value);
            }
        }
        data.close(b'}');
        let text = String::from_utf8(data.into_bytes())
            .map_err(|_| ToolError::internal("the reply was not text", "word_inspect:reply"))?;
        let chars = text.chars().count();
        let data = Data::written(text)
            .map_err(|e| ToolError::internal(format!("the reply was not JSON: {e}"), "word_inspect:reply"))?;
        Ok((data, chars))
    }
}

/// Where the blocks `asked` are placed, as `placer` says.
fn placed(
    args: &WordInspect,
    placer: Placing<'_>,
    asked: &[Vec<String>],
    docx: &std::sync::Arc<ooxml_word_model::docx::Docx>,
    cancel: &dyn Cancel,
) -> Result<Vec<Map<String, Value>>, ToolError> {
    match placer {
        Placing::Host(placer) => placer
            .place(asked)
            .ok_or_else(|| ToolError::internal("the layout did not place the blocks", "word_inspect:layout")),
        Placing::Own(layout, limit) => {
            let stop = limit.map_or(cancel, |l| l.cancel);
            let laid = placing::Laid::new(layout, docx, stop).map_err(|why| not_laid(args, why, limit, cancel))?;
            Ok(laid.place(asked))
        }
    }
}

/// Who says where blocks are placed: the host's placer, or the call's layout of the version.
#[derive(Clone, Copy)]
enum Placing<'v> {
    Host(&'v dyn crate::Placer),
    Own(&'v dyn crate::WordLayout, Option<crate::LayoutLimit<'v>>),
}

/// Who `layout: true` asks (`None` without `layout`): the host's placer where it gives one,
/// else the call's own layout of the version; refused where the call has neither, with the
/// call that works without.
fn placer_of<'v>(args: &WordInspect, version: &Version<'v>) -> Result<Option<Placing<'v>>, ToolError> {
    if args.layout != Some(true) {
        return Ok(None);
    }
    if let Some(placer) = version.placer {
        return Ok(Some(Placing::Host(placer)));
    }
    let own = version
        .owned
        .and_then(|owned| owned.layout.map(|layout| Placing::Own(layout, owned.layout_limit)));
    own.map(Some).ok_or_else(|| {
        let mut call = args.clone();
        call.layout = None;
        ToolError::refusal(
            Refusal::Refused,
            "layout: where blocks are placed is read from the Word layout, which this session is not given; inspect without layout",
            WayOut::call(try_call(&call)),
        )
        .at("layout")
    })
}

/// Why the call's layout placed no blocks: the call's own stop as a timeout; the layout's
/// limit passed, or a version it does not lay out, refused with the call that works without.
fn not_laid(args: &WordInspect, why: NotLaid, limit: Option<crate::LayoutLimit<'_>>, cancel: &dyn Cancel) -> ToolError {
    if let Err(stopped) = cancel.check() {
        return cancelled(stopped);
    }
    if let Some(what) = why.unlaid() {
        let mut call = args.clone();
        call.layout = None;
        let form = format!("word_inspect layout: {what}");
        return ToolError::not_supported(&form, WayOut::call(try_call(&call))).at("layout");
    }
    let said = match (why, limit) {
        (NotLaid::Stopped, Some(limit)) => format!(
            "laying the document out took longer than the layout limit ({} s)",
            limit.timeout.as_secs_f64()
        ),
        (NotLaid::Stopped, None) => "laying the document out was stopped".to_owned(),
        (reason, _) => format!("the Word layout does not lay this version out yet ({reason})"),
    };
    let mut call = args.clone();
    call.layout = None;
    ToolError::refusal(
        Refusal::Refused,
        format!("layout: {said}; inspect without layout"),
        WayOut::call(try_call(&call)),
    )
    .at("layout")
}

/// An inspection not supported yet: of a document with cells whose end Accept All takes
/// away, refused with reading the target in the markup view as the way out.
fn not_supported(docx: &ooxml_word_model::docx::Docx, args: &WordInspect) -> Option<ToolError> {
    let shared = ooxml_word_model::markdown::read::Shared::of(docx);
    if !shared.cell_ends(docx) {
        return None;
    }
    let read = json!({"doc": args.doc, "range": args.target, "view": "markup"});
    Some(crate::refusal::not_supported(
        &format!("word_inspect of {}", crate::CELL_ENDS),
        "word_read",
        read,
        &[],
    ))
}

/// Whether Python reads `value` as false (`if state.get(key)`).
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

/// `word_inspect` called with `args`.
fn try_call(args: &WordInspect) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(args.doc.as_str()));
    arguments.insert("target".into(), Value::from(args.target.as_str()));
    if let Some(layout) = args.layout {
        arguments.insert("layout".into(), json!(layout));
    }
    if let Some(detail) = args.detail {
        let name = match detail {
            Detail::Outline => "outline",
            Detail::Full => "full",
        };
        arguments.insert("detail".into(), Value::from(name));
    }
    if let Some(cursor) = &args.cursor {
        arguments.insert("cursor".into(), Value::from(cursor.as_str()));
    }
    TryCall {
        tool: "word_inspect".to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// Registers `word_inspect` (the crate's [`crate::register`]).
pub(crate) fn register(r: &mut impl ooxml_tools::Registrar<crate::Word>) {
    r.read::<WordInspect>(word_inspect);
}
