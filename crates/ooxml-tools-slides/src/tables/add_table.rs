//! Owns: `ppt_add_table` (pptx-agent 0.1's): the call's fields checked in 0.1's order
//! ([`given`]; with `from`, its cells a source's rows, `super::from`); the table built as 0.1's `build_table` builds it ([`build`]: a new
//! frame, `ooxml_slides::new_shapes::table`, its id the lowest free one the ledger gives,
//! `data`'s text written cell by cell as `ppt_set_text` writes a cell, each column `widths`
//! wide with the frame grown by it, every cell's text `size`) -- the one way to build, for the
//! add and for measuring, so what is measured is what is placed; then its rows set to their
//! text's height ([`super::fit_rows`]: `fill_box` shares the box among the body rows), the
//! values written by reference kept on their cells, the record of where a source's values
//! came from kept on the frame (`UVRT_PROVENANCE`), and a summary of the height it takes.
//!
//! `continue` places the table over as many slides as it takes (`super::continued`). A table
//! on a layout or master waits for its port ([`on_a_template`]: measured on a slide built on
//! it, T5).
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::default_size::{default_size, said};
use super::from::{again, block, fits, table_limits, too_few_rows};
use super::news::added;
use super::{fit_rows, grow_frame_width, style_id, table_in, table_json, with_table, MAX_CELLS, MAX_COLUMNS, MAX_ROWS};
use crate::args::AddTable;
use crate::call::DeckCall;
use crate::checks::Measuring;
use crate::edit::{DeckEdit, Working};
use crate::place::{host_at, Host};
use crate::read::describe::slide_content_area;
use crate::read::sheet::Frame;
use crate::shapes::new_look::theme_part;
use crate::shapes::{change_shape, describe_shape, emu};
use crate::slides::empty_placeholders::emptied_in;
use crate::text::facts::Spot;
use crate::text::table_text::TableText;
use crate::text::{waiting_form, Found};
use ooxml_base::pyfmt::{repr_float, round2};
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::{default_name, table, with_shape_added, NewShape, DEFAULT_TABLE_STYLE, TABLE_NAME};
use ooxml_slides::provenance::tags::PROVENANCE_TAG;
use ooxml_slides::table::{self as model, table_of};
use ooxml_slides::{Sheet, EMU_PER_POINT};
use ooxml_tools::news::News;
use ooxml_tools::sources::thousands;
use ooxml_tools::written::Written;
use ooxml_tools::{Done, Failure, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:add_table";

/// A table to build, as the call gives it and 0.1 reads it.
#[derive(Debug, Clone)]
pub(super) struct Spec {
    /// Where it goes.
    pub host: Host,
    /// Its rows and columns.
    pub rows: usize,
    pub columns: usize,
    /// Its frame, EMU.
    pub frame: Transform,
    /// Whether the call gives no box: the frame is the slide's content area.
    pub unplaced: bool,
    /// Its cells' text, row by row (cut to the table).
    pub data: Vec<Vec<String>>,
    /// The style's id it names; `None`: the deck's default (its `def`), else PowerPoint's.
    pub style: Option<String>,
    /// Every cell's text size, hundredths of a point.
    pub size: Option<u32>,
    /// Each column's width, EMU.
    pub widths: Option<Vec<i64>>,
    /// Its frame's name, where the call gives one.
    pub name: Option<String>,
    /// Its alternative text.
    pub alt_text: Option<String>,
    /// Where its cells' text came from, where it came from a source (`from`).
    pub from: Option<FromSource>,
}

/// A table's cells from a source, as the add places them.
#[derive(Debug, Clone)]
pub(super) struct FromSource {
    /// The source as resolved (`d2/t:tasks`), which the summary names.
    pub address: String,
    /// Whether the block has a header row.
    pub header: bool,
    /// The reply's `data.from`.
    pub said: Map<String, Value>,
    /// The record the frame keeps of it.
    pub record: Map<String, Value>,
}

impl Spec {
    /// Whether the table's first row is a header row (measured as one, repeated atop each
    /// page): a block from a source without one has none.
    pub fn header(&self) -> bool {
        self.from.as_ref().is_none_or(|f| f.header)
    }

    /// Its frame: left, top, width, height.
    pub(super) fn area(&self) -> Frame {
        let Transform { x, y, cx, cy, .. } = self.frame;
        (x, y, cx, cy)
    }

    /// Where a table without a box is, in words, for whoever forgot to place it; `None` for one with.
    pub(super) fn place(&self) -> Option<String> {
        let [x, y] = [self.frame.x, self.frame.y].map(|v| number(points(v)));
        self.unplaced
            .then(|| format!("no box given: put in the content area, from x {x}, y {y}"))
    }

    /// The end of its summary: [`Spec::place`], and the empty placeholders `removed` there.
    pub(super) fn said_place(&self, removed: &[String]) -> String {
        let Some(place) = self.place() else {
            return String::new();
        };
        match removed {
            [] => format!("; {place}"),
            ids => format!("; {place} (empty placeholder {} deleted)", ids.join(", ")),
        }
    }
}

/// The call's fields checked in 0.1's order, up to the measure and continue forms.
///
/// # Errors
/// 0.1's refusals; a slide's number by reference as not supported yet.
pub(super) fn given(args: &AddTable, call: &DeckCall<'_>) -> Result<Spec, ToolError> {
    forms(args, call)?;
    if let Some(source) = args.from_.as_deref() {
        return from_source(args, call, source);
    }
    for (name, given) in [
        ("from_columns", args.from_columns.is_some()),
        ("header", args.header.is_some()),
        ("date_format", args.date_format.is_some()),
    ] {
        if given {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{name} is for from; give from too"),
                WayOut::call(again_without(call, name)),
            )
            .at(name));
        }
    }
    let data = args.data.clone().unwrap_or_default();
    let (rows, columns) = data_size(args, call, &data)?;
    sized(args, call, data, rows, columns, None)
}

/// The size of a table without `from`: `rows` and `columns` as given, else as `data` has them
/// (its longest row's cells).
///
/// # Errors
/// One not given and no `data` to take it from; more `data` than the size given has cells for
/// (none is left out unsaid: 0.1 dropped it).
fn data_size(args: &AddTable, call: &DeckCall<'_>, data: &[Vec<String>]) -> Result<(i64, i64), ToolError> {
    let wide = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let longest = data.iter().map(Vec::len).max().unwrap_or(0);
    let size = |field: &str, given: Option<i64>, held: i64, most: i64| match given {
        Some(given) if held > given => {
            let message =
                format!("{field} is {given}, but data has {held}: leave {field} out to fit it, or give less data");
            let way_out = WayOut::call(again_without(call, field));
            Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field))
        }
        Some(given) => Ok(given),
        None if held == 0 => {
            let message = format!("give {field}, or data or from to fit");
            let way_out = WayOut::names([field, "data", "from"]).unwrap_or_else(|| WayOut::one(Value::from(field)));
            Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field))
        }
        None if held > most => {
            let message = format!("data has {held} {field}; a table takes at most {most}: split it across tables");
            let way_out = WayOut::one(Value::from("data"));
            Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("data"))
        }
        None => Ok(held),
    };
    let rows = size("rows", args.rows, wide(data.len()), MAX_ROWS)?;
    Ok((rows, size("columns", args.columns, wide(longest), MAX_COLUMNS)?))
}

/// The call's fields checked with `from` (0.1's order): `data` beside it; the source's rows
/// placed, within a table's limits; `rows` and `columns`, where given, at least the block's
/// (and `rows` left out with `continue`); then the block's text, and the rest as without it.
///
/// # Errors
/// 0.1's refusals, in its words.
fn from_source(args: &AddTable, call: &DeckCall<'_>, source: &str) -> Result<Spec, ToolError> {
    if args.data.is_some() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "from replaces data: give one",
            WayOut::call(again_without(call, "data")),
        )
        .at("data"));
    }
    let picked = (
        args.from_columns.as_deref(),
        args.header.as_deref(),
        args.date_format.as_deref(),
    );
    let block = block(call, source, picked, 0)?;
    let retry = again(call);
    fits(&block, table_limits(), None, &retry)?;
    let (need_rows, need_columns) = block.size;
    let wide = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    if args.continue_ == Some(true) && args.rows.is_some_and(|r| r != wide(need_rows)) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "continue places every row of from, on as many slides as they take: leave rows out",
            WayOut::call(again_without(call, "rows")),
        )
        .at("rows"));
    }
    if let Some(rows) = args.rows.filter(|r| *r < wide(need_rows)) {
        return Err(too_few_rows(&block, usize::try_from(rows).unwrap_or(0), &retry));
    }
    if let Some(columns) = args.columns.filter(|c| *c < wide(need_columns)) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "columns is {columns}, but from needs {need_columns}: leave columns out to fit it, or pick fewer in \
                 from_columns"
            ),
            WayOut::call(again_without(call, "columns")),
        )
        .at("columns"));
    }
    let rows = args.rows.unwrap_or(wide(need_rows));
    let columns = args.columns.unwrap_or(wide(need_columns));
    let data = block.texts()?.to_vec();
    if rows * columns > MAX_CELLS {
        return Err(too_many_cells(rows, columns, true));
    }
    let from = FromSource {
        address: block.address,
        header: block.header,
        said: block.said,
        record: block.record,
    };
    sized(args, call, data, rows, columns, Some(from))
}

/// The refusal of a table of more than [`MAX_CELLS`] cells (0.1's), at `rows`; at `from`,
/// with how to place fewer, for one from a source.
fn too_many_cells(rows: i64, columns: i64, from: bool) -> ToolError {
    ToolError::failure(
        Failure::Limit,
        format!(
            "{rows}x{columns} is {} cells; a table takes at most {}{}",
            thousands(usize::try_from(rows * columns).unwrap_or(0)),
            thousands(usize::try_from(MAX_CELLS).unwrap_or(0)),
            if from {
                ": filter the source or split it across tables"
            } else {
                ""
            }
        ),
    )
    .at(if from { "from" } else { "rows" })
}

/// The forms checked before the table's size, in 0.1's order: `fill_box` with `continue` or
/// `measure`; a slide's number by reference (not supported yet).
///
/// # Errors
/// As [`given`].
fn forms(args: &AddTable, call: &DeckCall<'_>) -> Result<(), ToolError> {
    let measure = args.measure == Some(true);
    let more = args.continue_ == Some(true);
    if args.fill_box == Some(true) && (more || measure) {
        let other = if more { "continue" } else { "measure" };
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("fill_box shares one box among one table's body rows: leave it out with {other}"),
            WayOut::call(again_without(call, "fill_box")),
        )
        .at("fill_box"));
    }
    Ok(())
}

/// The rest of the call checked in 0.1's order, `rows` by `columns` given: the size limit,
/// `widths`, the slide, the style.
///
/// # Errors
/// As [`given`].
fn sized(
    args: &AddTable,
    call: &DeckCall<'_>,
    data: Vec<Vec<String>>,
    rows: i64,
    columns: i64,
    from: Option<FromSource>,
) -> Result<Spec, ToolError> {
    if rows * columns > MAX_CELLS {
        return Err(too_many_cells(rows, columns, false));
    }
    let (rows, columns) = (
        usize::try_from(rows).unwrap_or(0),
        usize::try_from(columns).unwrap_or(0),
    );
    if let Some(widths) = args.widths.as_ref().filter(|w| w.len() != columns) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{} widths for {columns} columns", widths.len()),
            WayOut::call(again_without(call, "widths")),
        )
        .at("widths"));
    }
    let host = host_at(call.deck, &args.slide, "slide")?;
    let (x, y, cx, cy) = match (args.box_.as_ref(), &host.sheet) {
        (Some(b), _) => (emu(b.x), emu(b.y), emu(b.w), emu(b.h)),
        (None, Sheet::Slide(id)) => {
            let entry = crate::place::slide_again(call.deck, *id, "slide")?;
            slide_content_area(call.deck, entry).map_err(|e| ToolError::internal(e.to_string(), WHERE))?
        }
        (None, _) => {
            let message = "a layout or master has no content area: give the table a box";
            let way_out = WayOut::one(json!({"x": 40, "y": 120, "w": 400, "h": 200}));
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("box"));
        }
    };
    let frame = Transform {
        x,
        y,
        cx,
        cy,
        ..Transform::default()
    };
    let style = style_id(call.deck, args.style.as_deref())?;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a size of 1 to 400 points"
    )]
    let size = args.size.map(|s| (s * 100.0).round_ties_even() as u32);
    Ok(Spec {
        host,
        rows,
        columns,
        frame,
        unplaced: args.box_.is_none(),
        data,
        style,
        size,
        widths: args.widths.as_ref().map(|w| w.iter().map(|v| emu(*v)).collect()),
        name: args.name.clone().filter(|n| !n.is_empty()),
        alt_text: args.alt_text.clone(),
        from,
    })
}

/// `ppt_add_table`.
pub fn add_table(args: &AddTable, call: &DeckCall<'_>) -> ToolResult {
    let spec = match given(args, call) {
        Ok(spec) => spec,
        Err(error) => return ToolResult::failed(error),
    };
    if args.continue_ == Some(true) {
        return match super::continued::continued(args, call, &spec) {
            Ok(done) => ToolResult::done(done),
            Err(error) => ToolResult::failed(error),
        };
    }
    if !matches!(spec.host.sheet, Sheet::Slide(_)) {
        return ToolResult::failed(on_a_template(&spec.host));
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let edit = AddTableEdit {
        spec: &spec,
        fill: args.fill_box == Some(true),
        written: call.written,
        language: &language,
        measuring: call.measuring(),
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let address = edited
        .out
        .get("address")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let heights: Vec<i64> = edited
        .out
        .get("heights")
        .and_then(Value::as_array)
        .map(|h| h.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let header = edited.out.get("first_row").and_then(Value::as_bool) == Some(true);
    let taken = taken(&heights, header, spec.frame.cy, edit.fill);
    let from = spec
        .from
        .as_ref()
        .map_or_else(String::new, |f| format!(" from {}", f.address));
    let removed = super::removed(&edited.out);
    let mut done = Done::new(format!(
        "Added a {}x{} table {address}{from}{taken}{}{}",
        spec.rows,
        spec.columns,
        said(size_of(&edited.out)),
        spec.said_place(&removed)
    ));
    done.created = vec![address.clone()];
    if let Some(name) = args.ref_.clone().filter(|r| !r.is_empty()) {
        done.refs = vec![(name, address)];
    }
    done.data = edited.out.get("table").cloned().map(Into::into);
    if let (Some(Value::Object(data)), Some(from)) =
        (done.data.as_mut().map(ooxml_tools::Data::json_mut), spec.from.as_ref())
    {
        data.insert("from".into(), Value::Object(from.said.clone()));
    }
    let table = done.data.as_ref().map(ooxml_tools::Data::to_value).unwrap_or_default();
    let news = News {
        created: done.created.clone(),
        removed: removed.clone(),
        ..added(&spec, &heights, &table)
    };
    done.news = Some(news.into());
    done.removed = removed;
    ToolResult::done(done)
}

/// The size the deck's default gave, in an edit's `out`.
pub(super) fn size_of(out: &Value) -> Option<u32> {
    let size = out.get("default_size").and_then(Value::as_u64);
    size.and_then(|size| u32::try_from(size).ok())
}

/// The edit: the table built, its rows fitted, where its cells came from kept.
struct AddTableEdit<'a> {
    spec: &'a Spec,
    fill: bool,
    written: &'a [Written],
    language: &'a str,
    measuring: Measuring<'a>,
}

impl DeckEdit for AddTableEdit<'_> {
    /// The host's members (the new frame's id drawn, its place at the end) and its own new
    /// frame; the deck's table styles (its default), and for its rows' fit the layout, master
    /// and theme its text inherits from; its records the host's tags and relationships.
    /// Without a box it also reads the placeholders there.
    fn reads_shapes_only(&self) -> bool {
        !self.spec.unplaced
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let spec = self.spec;
        // the slide found again on the version this prepare runs on, before the frame's id is
        // drawn: one another writer took out is refused with nothing drawn
        let host = spec.host.again(working.deck(), "slide")?;
        let Built { found, default_size } = build(working, spec, &host, self.language)?;
        let removed = match host.sheet {
            Sheet::Slide(id) if spec.unplaced => emptied_in(working, id, Some(spec.area()))?.deleted,
            _ => Vec::new(),
        };
        keep_data_facts(working, &found, self.written)?;
        let height = (spec.frame.cy != 0).then_some(spec.frame.cy);
        let address = host.address(&found.local);
        let heights = fit_rows(
            working,
            (&host.part, &address),
            &found.local,
            height,
            self.fill,
            self.measuring,
        )?;
        if let Some(from) = &spec.from {
            Spot::of(&found, None).store(working, PROVENANCE_TAG, Some(&from.record))?;
        }
        let frame = table_in(working, &found.part, &found.local)?;
        let table = table_of(&frame).ok_or_else(|| ToolError::internal("the new frame holds no table", WHERE))?;
        Ok(json!({
            "address": address,
            "heights": heights,
            "default_size": default_size,
            "removed": removed,
            "first_row": model::flags(table).on("first_row"),
            "table": table_json(working.deck(), &address, table)?,
        }))
    }
}

/// A table [`build`] built.
pub(super) struct Built {
    /// Its frame.
    pub found: Found,
    /// Its text's size, hundredths of a point, where the deck's default gave it.
    pub default_size: Option<u32>,
}

/// The table `spec` built on `host` (0.1's `build_table`): the frame added last in the
/// host's shape tree, its cells' text written, its columns' widths and its text size set
/// (the call's, else the deck's default, else none).
///
/// # Errors
/// As [`Working::tree`]; a host with no shape tree, as an internal error.
pub(super) fn build(working: &mut Working, spec: &Spec, host: &Host, language: &str) -> Result<Built, ToolError> {
    let id = working
        .new_shape_ids(&host.key, &host.part, 1)?
        .first()
        .copied()
        .ok_or_else(|| ToolError::internal("the ledger drew no id", WHERE))?;
    let name = spec.name.clone().unwrap_or_else(|| default_name(TABLE_NAME, id));
    let shape = NewShape {
        id,
        name: &name,
        frame: spec.frame,
        language,
    };
    // the deck's default, as PowerPoint gives a new table (decision table-style-def-2026-12-04)
    working.reads_design(&host.part);
    let default = working
        .deck()
        .default_table_style()
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let style = spec
        .style
        .as_deref()
        .or(default.as_deref())
        .unwrap_or(DEFAULT_TABLE_STYLE);
    let element = table(&shape, spec.rows, spec.columns, style);
    let tree = working.tree(&host.part)?;
    let root = with_shape_added(tree.root(), element)
        .ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), WHERE))?;
    working.put(&host.part, tree.with_root(Arc::new(root)));
    let found = Found {
        part: host.part.clone(),
        sheet: host.sheet.clone(),
        local: id.to_string(),
    };
    describe_shape(working, &found.part, &found.local, spec.alt_text.as_deref())?;
    let mut cells = TableText::of(&found);
    for (row, values) in spec.data.iter().take(spec.rows).enumerate() {
        for (column, text) in values.iter().take(spec.columns).enumerate() {
            if !text.is_empty() {
                cells.write(working, (row, column), text)?;
            }
        }
    }
    cells.finish(working)?;
    let default_size = match spec.size {
        Some(_) => None,
        None => {
            let theme = theme_part(working, &host.part);
            default_size(working, theme.as_deref())?
        }
    };
    let size = spec.size.or(default_size);
    if spec.widths.is_some() || size.is_some() {
        change_shape(working, &found.part, &found.local, |frame, _| {
            let mut grown = 0;
            with_table(frame, |t| {
                for (column, width) in spec.widths.iter().flatten().enumerate() {
                    grown += model::set_column_width(t, column, *width).unwrap_or(0);
                }
                if let Some(size) = size {
                    model::set_text_size(t, size);
                }
            });
            grow_frame_width(frame, grown);
            Some(())
        })?;
    }
    Ok(Built { found, default_size })
}

/// The values `data` wrote by reference (`data[1][0]`) kept on the new table's cells (0.1's
/// `_keep_data_facts`).
///
/// # Errors
/// As [`Spot::written`].
fn keep_data_facts(working: &mut Working, found: &Found, written: &[Written]) -> Result<(), ToolError> {
    super::continued::keep_page_facts(working, found, written, Some)
}

/// `data[R][C]` read: `(R, C)`.
pub(super) fn data_cell(field: &str) -> Option<(usize, usize)> {
    let rest = field.strip_prefix("data[")?.strip_suffix(']')?;
    let (row, column) = rest.split_once("][")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(row) && digits(column)).then(|| Some((row.parse().ok()?, column.parse().ok()?)))?
}

/// What the summary says of the height a new table takes (0.1's `_fit_rows`' words): its rows
/// `heights` (EMU, as stored), the box's height `box_h` (EMU; 0: none) and whether its body
/// rows share the box.
pub(super) fn taken(heights: &[i64], header: bool, box_h: i64, fill: bool) -> String {
    let taken = points(heights.iter().sum());
    let room = points(box_h);
    let header = match heights.first() {
        Some(first) if heights.len() > 1 && header => format!(" (header row {} pt)", repr_float(points(*first))),
        _ => String::new(),
    };
    if box_h == 0 {
        return format!(": it takes {} pt, each row its text's height{header}", number(taken));
    }
    if taken > room + 0.01 {
        return format!(
            ": it takes {} pt, {} pt past the {} pt box, each row its text's height; continue: true goes on over \
             the next slides",
            number(taken),
            number(round2(taken - room)),
            number(room)
        );
    }
    if fill && taken > 0.0 {
        return format!(": its body rows share the {} pt box{header}", number(room));
    }
    format!(
        ": it takes {} pt of the {} pt box, each row its text's height{header}; fill_box: true shares the rest \
         among the body rows",
        number(taken),
        number(room)
    )
}

/// `emu` in points, to a hundredth.
pub(super) fn points(emu: i64) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    round2(emu as f64 / EMU_PER_POINT)
}

/// A number of points as 0.1's `_number` prints it: whole as an integer, else as a float.
pub(super) fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        repr_float(value)
    }
}

/// The refusal of a table on a layout or master, which waits for T5: 0.1 measures one on a
/// slide built on it (`ppt_add_slide`'s), and its add refuses one by accident (its row fitting
/// asks the host's position in the slide list).
pub(super) fn on_a_template(host: &Host) -> ToolError {
    let kind = if matches!(host.sheet, Sheet::Layout(_)) {
        "layout"
    } else {
        "master"
    };
    waiting_form("ppt_add_table", &format!("on a {kind}"))
}

/// The call made again without `field`: the way out of a refusal of it.
pub(super) fn again_without(call: &DeckCall<'_>, field: &str) -> TryCall {
    let mut arguments: Map<String, Value> = call.arguments.clone();
    arguments.remove(field);
    TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    }
}
