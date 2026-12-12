//! Owns: `xlsx_format` as xlsx-agent 0.1.43 serves it (`tools/formatting.py`, and
//! `Workbook.format`, `set_column_widths`, `set_row_heights`, `freeze_panes` and
//! `set_gridlines` in `edit/format.py` and `edit/layout.py`), all in one step: the flat
//! options read as a cell format's parts, the targets (ranges, whole columns and whole rows,
//! with their sheet) found among the sheets the model may see, the cells' formats derived by
//! [`ooxml_sheets::write::CellFormats`] (a whole column's `col style` and a whole row's
//! `customFormat` too, and the cells they hold; with `like`, a whole column the width of the
//! cell's column too: round 61), then the columns' widths ([`layout`], fitted by [`fit`]), the
//! rows' heights, and each target's sheet's panes and gridlines.
//!
//! Each part's problems are met before anything changes and refused together (0.1's
//! `Problems`: the first code's places as `addresses`, each problem in `problems`); the first
//! part refused refuses the call, nothing changed.
//!
//! Accepting intent (rule 1): `fill` `none` takes the fill away, `centre` and `middle` are
//! read by the schema's enum as 0.1's, `freeze` `none` (or `A1`, or empty) unfreezes. A no-op
//! is no error (rule 3): `changed: 0`, a width's note a warning. Every refusal carries its
//! way out (rule 2): the call again with the fields to put right.
//!
//! Must not: carry a sheet's facts to the version it makes (a format is no plain cell write:
//! #720's rule), or name a cell's value.

mod filter;
mod fit;
mod layout;
mod merge;

use super::{BookEdit, Head, Prepared};
use crate::args::{FormatBorder, FormatHorizontal, FormatVertical, XlsxFormat};
use crate::call::BookCall;
use crate::ranges::{by_sheet, capped};
use ooxml_base::pyfmt::{repr_float, repr_str};
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::{
    format_address, format_range, format_sheet, parse_address, Address, Column, Kind, Row, Span, TableAddress,
};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::source::Region;
use ooxml_sheets::write::{BorderLine, BorderSides, CellFormats, Edges, FontSpec, FormatSpec};
use ooxml_sheets::{Area, Cell, WorkbookWriter, MAX_COLUMN, MAX_ROW, SML_NS};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:format";
/// The most cells one call formats (0.1's `MAX_CELLS`; a whole column or row counts the
/// cells it holds).
const MAX_CELLS: u64 = 1_000_000;
/// The most problems one refusal lists, and the most places as its `addresses`.
const MAX_PROBLEMS: usize = 50;
const MAX_ADDRESSES: usize = 20;
/// What a colour is.
const COLOUR: &str = r##""#RRGGBB", as "#1F3864""##;

/// `xlsx_format`'s handler.
pub fn xlsx_format(args: &XlsxFormat, call: &BookCall<'_>) -> ToolResult<Value> {
    match run(args, call) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxFormat, call: &BookCall<'_>) -> Result<ToolResult<Value>, ToolError> {
    let options = Options::of(args);
    let layout = args.width.is_some()
        || args.fit.is_some()
        || args.height.is_some()
        || args.freeze.is_some()
        || args.gridlines.is_some()
        || args.merge.is_some()
        || args.hidden.is_some()
        || args.autofilter.is_some()
        || args.filter.is_some();
    if options.is_empty() && !layout {
        return Err(invalid(
            call,
            "nothing to change: give a format, width, fit, height, freeze, gridlines, merge, hidden or autofilter",
            "target",
            &["bold"],
        ));
    }
    if args.width.is_some() && args.fit == Some(true) {
        return Err(invalid(call, "give width or fit, not both", "fit", &[]));
    }
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edited = editor.run(&FormatCall { call, args, options })?;
    let mut data = match edited.out {
        Value::Object(data) => data,
        _ => Map::new(),
    };
    let notes = data.remove("notes");
    let changed = data.get("changed").and_then(Value::as_u64).unwrap_or(0);
    let mut done = Done::new(format!("Formatted {} ({changed} change(s))", args.target.join(", ")));
    if changed > 0 {
        done.changed.push(call.doc.to_owned());
    }
    if let Some(Value::Array(notes)) = notes {
        done.warnings = notes.iter().filter_map(Value::as_str).map(str::to_owned).collect();
    }
    done.data = Some(Value::Object(data));
    Ok(ToolResult::done(done))
}

/// The call's cell options, as 0.1's tool gives them to `Workbook.format` (`_cell_options`).
#[derive(Debug, Clone, Default)]
struct Options {
    bold: Option<bool>,
    italic: Option<bool>,
    color: Option<String>,
    size: Option<Value>,
    font: Option<String>,
    fill: Option<Option<String>>,
    border: Option<FormatBorder>,
    horizontal: Option<FormatHorizontal>,
    vertical: Option<FormatVertical>,
    wrap: Option<bool>,
    number_format: Option<String>,
    locked: Option<bool>,
    like: Option<String>,
    style: Option<String>,
}

impl Options {
    fn of(args: &XlsxFormat) -> Options {
        Options {
            bold: args.bold,
            italic: args.italic,
            color: args.color.clone(),
            size: args.size.map(Value::from),
            font: args.font.clone(),
            fill: args
                .fill
                .as_ref()
                .map(|f| (f.trim_matches(ooxml_xml::view::py_space).to_lowercase() != "none").then(|| f.clone())),
            border: args.border,
            horizontal: args.horizontal,
            vertical: args.vertical,
            wrap: args.wrap,
            number_format: args.number_format.clone(),
            locked: args.locked,
            like: args.like.clone(),
            style: args.style.clone(),
        }
    }

    fn is_empty(&self) -> bool {
        self.bold.is_none()
            && self.italic.is_none()
            && self.color.is_none()
            && self.size.is_none()
            && self.font.is_none()
            && self.fill.is_none()
            && self.border.is_none()
            && self.horizontal.is_none()
            && self.vertical.is_none()
            && self.wrap.is_none()
            && self.number_format.is_none()
            && self.locked.is_none()
            && self.like.is_none()
            && self.style.is_none()
    }
}

/// The problems of one part of a call, in the order met (0.1's `Problems`).
#[derive(Debug, Default)]
struct Problems(Vec<(&'static str, String, String)>);

impl Problems {
    fn add(&mut self, code: &'static str, at: &str, detail: impl Into<String>) {
        self.0.push((code, at.to_owned(), detail.into()));
    }

    /// The part refused where a problem was met (0.1's `raise_any`).
    fn refuse_any(&self, call: &BookCall<'_>) -> Result<(), ToolError> {
        match self.0.first() {
            Some((code, _, _)) => Err(refused(call, code, None, self)),
            None => Ok(()),
        }
    }
}

/// One area of a call: its sheet, the area, whether it is whole columns or rows, its text;
/// for a table target, what of the table it is, the table's area and header rows.
struct Target<'h> {
    sheet: &'h SheetEntry,
    area: Area,
    span: Span,
    text: String,
    table: Option<(TablePick, Area, u32)>,
}

/// What of a table a `t:` target names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TablePick {
    /// `t:Orders`.
    Whole,
    /// `t:Orders/header`.
    Header,
    /// `t:Orders[Qty]`.
    Column,
}

/// A sheet's label, as an address writes it.
fn label(sheet: &SheetEntry) -> String {
    format_sheet(Some(&sheet.name), sheet.id.and_then(|i| u32::try_from(i).ok())).unwrap_or_else(|_| sheet.name.clone())
}

/// A whole call, worked out on the head as one step.
struct FormatCall<'c> {
    call: &'c BookCall<'c>,
    args: &'c XlsxFormat,
    options: Options,
}

/// What one part of a call did: its reply's fields, how many things it changed, its notes.
#[derive(Default)]
struct Part {
    out: Map<String, Value>,
    changed: u64,
    notes: Vec<String>,
}

impl BookEdit for FormatCall<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let (call, args) = (self.call, self.args);
        let main = head.package.tree(head.book.part()).map_err(|e| internal(e.into()))?;
        if main.is_some_and(|t| t.root().name().namespace() != Some(SML_NS)) {
            return Err(refused(call, "strict", None, &Problems::default()));
        }
        let sheets = sheets_of(head, &args.target);
        if sheets.is_empty() && (args.freeze.is_some() || args.gridlines.is_some()) {
            let names: Vec<Value> = visible(head).take(20).map(|s| Value::from(s.name.as_str())).collect();
            let way_out = WayOut::options(names).unwrap_or_else(|| again(call, &["target"]));
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "freeze and gridlines need a target on a sheet, as Stock!A1",
                way_out,
            )
            .at("target"));
        }
        let mut writer = WorkbookWriter::for_edit(head.package.clone()).map_err(internal)?;
        let mut parts = Vec::new();
        // merged first: a format given with it (an outline, centred) is the merged area's
        if let Some(merge) = args.merge {
            parts.push(merge::merge(head, call, &mut writer, &args.target, merge)?);
        }
        if !self.options.is_empty() {
            parts.push(self.format_cells(head, &mut writer)?);
        }
        if args.fit == Some(true) || args.width.is_some() {
            parts.push(layout::widths(head, call, &mut writer, &args.target, args.width)?);
        }
        if let Some(height) = args.height {
            parts.push(layout::heights(head, call, &mut writer, &args.target, height)?);
        }
        if let Some(hidden) = args.hidden {
            parts.push(layout::hidden(head, call, &mut writer, &args.target, hidden)?);
        }
        if args.autofilter.is_some() || args.filter.is_some() {
            parts.push(filter::autofilter(head, call, &mut writer, args)?);
        }
        for sheet in &sheets {
            if let Some(at) = &args.freeze {
                parts.push(layout::freeze(head, call, &mut writer, sheet, at)?);
            }
            if let Some(shown) = args.gridlines {
                parts.push(layout::gridlines(head, call, &mut writer, sheet, shown)?);
            }
        }
        let mut out = Map::new();
        let mut changed = 0;
        let mut notes = Vec::new();
        for part in parts {
            changed += part.changed;
            out.extend(part.out);
            notes.extend(part.notes.into_iter().map(Value::from));
        }
        out.insert("changed".into(), Value::from(changed));
        if !notes.is_empty() {
            out.insert("notes".into(), Value::Array(notes));
        }
        let package = writer
            .finish_package()
            .map_err(internal)?
            .filter(|p| !p.same_parts(head.package));
        let mut reads: Vec<String> = sheets.iter().filter_map(|s| s.part.clone()).collect();
        reads.extend(
            head.package
                .part_names()
                .into_iter()
                .filter(|p| p.ends_with("styles.xml")),
        );
        reads.sort();
        reads.dedup();
        Ok(Prepared {
            out: Value::Object(out),
            package,
            reads,
            carried: None,
        })
    }
}

/// The sheets the targets are on, each once (0.1's `_sheets`: for freeze and gridlines).
fn sheets_of<'h>(head: &Head<'h>, targets: &[String]) -> Vec<&'h SheetEntry> {
    let mut out: Vec<&SheetEntry> = Vec::new();
    for text in targets {
        let sheet = match parse_address(text) {
            Ok(Address::Range(range)) => head.regions.sheet_of(head.book, range.sheet()).ok(),
            Ok(Address::Table(table)) => head
                .regions
                .find(head.book, &table, head.sources, head.settings)
                .ok()
                .and_then(|r| head.book.sheets().iter().find(|s| s.name == r.sheet)),
            _ => None,
        };
        let Some(sheet) = sheet else {
            continue;
        };
        if !out.iter().any(|s| s.name == sheet.name) {
            out.push(sheet);
        }
    }
    out
}

/// The sheets the model may see.
fn visible<'h>(head: &Head<'h>) -> impl Iterator<Item = &'h SheetEntry> + 'h {
    let regions = head.regions;
    head.book
        .sheets()
        .iter()
        .filter(move |s| !regions.sheet_withheld(&s.name))
}

impl FormatCall<'_> {
    /// The cells' formats (0.1's `Workbook.format`).
    fn format_cells(&self, head: &Head<'_>, writer: &mut WorkbookWriter) -> Result<Part, ToolError> {
        let call = self.call;
        let mut problems = Problems::default();
        let found = targets(
            head,
            &self.args.target,
            &[Span::Cells, Span::Columns, Span::Rows],
            &mut problems,
        );
        if writer.style_count().map_err(internal)?.is_none() {
            let detail = "the workbook has no stylesheet to add formats to".to_owned();
            return Err(refused(call, "bad_format", Some(detail), &Problems::default()));
        }
        let (spec, like) = self.spec(head, writer, &mut problems)?;
        if spec.is_empty() && problems.0.is_empty() {
            problems.add(
                "bad_format",
                "options",
                "nothing to change: give font, fill, border, alignment, number_format, protection, like or style",
            );
        }
        for item in &found {
            let widths = like.as_ref().is_some_and(|l| l.whole);
            let needs: &[&str] = match item.span {
                Span::Columns => &["formatCells", "formatColumns"],
                Span::Rows => &["formatCells", "formatRows"],
                _ if widths => &["formatCells", "formatColumns"],
                _ => &["formatCells"],
            };
            guard(head, call, item, Some(needs), false, &mut problems)?;
        }
        let mut plan: Vec<Vec<Cell>> = Vec::new();
        for item in &found {
            plan.push(match item.span {
                Span::Cells => item.area.cells().collect(),
                _ => writer.cells_in(item.sheet.stored_name(), item.area).map_err(internal)?,
            });
        }
        let total: u64 = plan.iter().map(|c| c.len() as u64).sum();
        if total > MAX_CELLS {
            let at = found.first().map_or("target", |t| t.text.as_str()).to_owned();
            problems.add(
                "too_many_cells",
                &at,
                format!(
                    "{} cells; at most {} in one call: format whole columns (Stock!D:D) or rows instead",
                    thousands(total),
                    thousands(MAX_CELLS)
                ),
            );
        }
        problems.refuse_any(call)?;
        apply(writer, &found, plan, &spec, like.as_ref())
    }

    /// The options checked (0.1's `read_spec`): every problem added to `problems`; with
    /// `like`, the column its cell is in.
    fn spec(
        &self,
        head: &Head<'_>,
        writer: &mut WorkbookWriter,
        problems: &mut Problems,
    ) -> Result<(FormatSpec, Option<LikeColumn>), ToolError> {
        let mut column = None;
        let o = &self.options;
        let mut spec = FormatSpec {
            font: FontSpec {
                bold: o.bold,
                italic: o.italic,
                ..FontSpec::default()
            },
            ..FormatSpec::default()
        };
        font_checked(o, &mut spec.font, problems);
        if let Some(fill) = &o.fill {
            spec.fill = match fill {
                None => Some(None),
                Some(text) => colour(text, "fill", problems).map(Some),
            };
        }
        if let Some(border) = o.border {
            let line = |style: &str| BorderLine {
                style: style.to_owned(),
                color: None,
            };
            spec.border.push(match border {
                FormatBorder::None => (BorderSides::All, line("none")),
                FormatBorder::All => (BorderSides::All, line("thin")),
                FormatBorder::Outline => (BorderSides::Outline, line("thin")),
                FormatBorder::Top => (BorderSides::Side("top"), line("thin")),
                FormatBorder::Bottom => (BorderSides::Side("bottom"), line("thin")),
                FormatBorder::Left => (BorderSides::Side("left"), line("thin")),
                FormatBorder::Right => (BorderSides::Side("right"), line("thin")),
            });
        }
        spec.horizontal = o.horizontal.map(|h| {
            match h {
                FormatHorizontal::General => "general",
                FormatHorizontal::Left => "left",
                FormatHorizontal::Center => "center",
                FormatHorizontal::Right => "right",
            }
            .to_owned()
        });
        spec.vertical = o.vertical.map(|v| {
            match v {
                FormatVertical::Top => "top",
                FormatVertical::Center => "center",
                FormatVertical::Bottom => "bottom",
            }
            .to_owned()
        });
        spec.wrap = o.wrap;
        spec.locked = o.locked;
        spec.number_format = o
            .number_format
            .as_deref()
            .and_then(|code| number_format_checked(code, problems));
        match (&o.like, &o.style) {
            (Some(_), Some(_)) => problems.add(
                "bad_format",
                "like",
                "like and style both give the whole format: give one",
            ),
            (Some(like), None) => {
                if let Some((style, source)) = like_of(head, writer, like, problems)? {
                    spec.like = Some(style);
                    column = Some(source);
                }
            }
            (None, Some(style)) => match writer.cell_style(style).map_err(internal)? {
                Ok(found) => spec.style = Some(found),
                Err(detail) => problems.add("no_cell_style", "style", detail),
            },
            (None, None) => {}
        }
        Ok((spec, column))
    }
}

/// Each target's cells (and a whole column's or row's own format, a whole column `like`'s
/// column's width) given their format with `spec` applied: the reply's fields and how many
/// cells and widths changed.
fn apply(
    writer: &mut WorkbookWriter,
    found: &[Target<'_>],
    plan: Vec<Vec<Cell>>,
    spec: &FormatSpec,
    like: Option<&LikeColumn>,
) -> Result<Part, ToolError> {
    let mut made = Made {
        formats: CellFormats::default(),
        memo: HashMap::new(),
        spec,
    };
    let mut changed = 0u64;
    let mut cells: Vec<(String, u32, u32)> = Vec::new();
    let (mut columns, mut rows) = (Vec::new(), Vec::new());
    let mut widths = Map::new();
    for (item, positions) in found.iter().zip(plan) {
        let name = item.sheet.stored_name().to_owned();
        match item.span {
            Span::Columns => {
                columns.push(Value::from(item.text.as_str()));
                layout::column_styles(writer, item, &mut made)?;
                if let Some(like) = like {
                    changed += layout::width_like(writer, item, like, &mut widths)?;
                }
            }
            Span::Rows => {
                rows.push(Value::from(item.text.as_str()));
                for row in item.area.first.row..=item.area.last.row {
                    let base = writer.row_style(&name, row).map_err(internal)?;
                    let style = made.of(writer, base, Edges::default())?;
                    writer.set_row_style(&name, row, style).map_err(internal)?;
                }
            }
            _ => {
                if let Some(like) = like.filter(|l| l.whole && item.span == Span::Cells) {
                    changed += layout::width_like(writer, item, like, &mut widths)?;
                }
            }
        }
        let label = label(item.sheet);
        for cell in positions {
            let base = writer.style(&name, cell, true).map_err(internal)?;
            let style = made.of(writer, base, edges_of(item.area, cell))?;
            if writer.set_style(&name, cell, style).map_err(internal)? {
                changed += 1;
            }
            cells.push((label.clone(), cell.row, cell.column));
        }
    }
    let grouped = by_sheet(cells.iter().map(|(s, r, c)| (s.as_str(), *r, *c)));
    let (listed, _, _) = capped(&grouped);
    let mut out = Map::new();
    out.insert("changed".into(), Value::from(changed));
    if !listed.is_empty() {
        let map: Map<String, Value> = listed.into_iter().map(|(s, r)| (s, Value::from(r))).collect();
        out.insert("cells".into(), Value::Object(map));
    }
    if !columns.is_empty() {
        out.insert("columns".into(), Value::Array(columns));
    }
    if !rows.is_empty() {
        out.insert("rows".into(), Value::Array(rows));
    }
    if !widths.is_empty() {
        out.insert("widths".into(), Value::Object(widths));
    }
    if made.formats.added() > 0 {
        out.insert("formats_added".into(), Value::from(made.formats.added()));
    }
    Ok(Part {
        out,
        changed,
        notes: Vec::new(),
    })
}

/// The formats one call derives, each base format and its edges once (0.1's `made`).
struct Made<'s> {
    formats: CellFormats,
    memo: HashMap<(u32, Edges), u32>,
    spec: &'s FormatSpec,
}

impl Made<'_> {
    /// The format `base` becomes at `edges` (which count only for an outline).
    fn of(&mut self, writer: &mut WorkbookWriter, base: u32, edges: Edges) -> Result<u32, ToolError> {
        let edges = if self.spec.outlines() { edges } else { Edges::default() };
        if let Some(made) = self.memo.get(&(base, edges)) {
            return Ok(*made);
        }
        let made = self.formats.derive(writer, base, self.spec, edges).map_err(internal)?;
        self.memo.insert((base, edges), made);
        Ok(made)
    }
}

/// The areas `given` names, each on a worksheet the model may see, of the `spans` the part
/// takes (0.1's `targets`).
fn targets<'h>(head: &Head<'h>, given: &[String], spans: &[Span], problems: &mut Problems) -> Vec<Target<'h>> {
    let mut out = Vec::new();
    for text in given {
        let shown: String = text.chars().take(80).collect();
        let range = match parse_address(text) {
            Err(error) => {
                problems.add(
                    "bad_target",
                    &shown,
                    error.to_string().chars().take(200).collect::<String>(),
                );
                continue;
            }
            Ok(Address::Range(range)) => range,
            Ok(Address::Table(table)) => {
                if !spans.contains(&Span::Cells) {
                    problems.add(
                        "bad_target",
                        &shown,
                        "this takes whole rows or columns, as Stock!D:F or Stock!2:5",
                    );
                } else if let Some(found) = table_target(head, &table, &shown, problems) {
                    out.push(found);
                }
                continue;
            }
            Ok(_) => {
                problems.add(
                    "bad_target",
                    &shown,
                    "a range with its sheet, as Stock!A1:H1, Stock!D:D or Stock!3:3, or a table's cells: t:Orders, t:Orders/header, t:Orders[Qty]",
                );
                continue;
            }
        };
        let span = if range.kind() == Kind::Sheet {
            Span::Sheet
        } else {
            range.span()
        };
        if !spans.contains(&span) {
            let forms: Vec<&str> = spans
                .iter()
                .filter_map(|s| match s {
                    Span::Cells => Some("cells, as Stock!A1:H1"),
                    Span::Columns => Some("whole columns, as Stock!D:F"),
                    Span::Rows => Some("whole rows, as Stock!2:5"),
                    Span::Sheet => None,
                })
                .collect();
            problems.add("bad_target", &shown, format!("this takes {}", forms.join(" or ")));
            continue;
        }
        let Ok(sheet) = head.regions.sheet_of(head.book, range.sheet()) else {
            problems.add(
                "bad_target",
                &shown,
                format!("no such sheet; sheets: {}", sheet_names(head)),
            );
            continue;
        };
        if sheet.kind.as_deref() != Some("worksheet") || sheet.part.is_none() {
            problems.add("not_a_worksheet", &shown, "a chart sheet holds no cells");
            continue;
        }
        out.push(Target {
            sheet,
            area: range.area(),
            span,
            text: format_address(&Address::Range(range)),
            table: None,
        });
    }
    out
}

/// The data cells of the column `name` of `region` (header and totals rows aside); `None`,
/// its problem noted, where it has no such column or no data rows.
fn table_column(region: &Region, name: &str, shown: &str, problems: &mut Problems) -> Option<Area> {
    let area = region.area;
    let folded = casefold(name);
    let at = region
        .columns
        .iter()
        .position(|c| casefold(c) == folded)
        .or_else(|| region.headers.iter().position(|h| casefold(h) == folded));
    let Some(at) = at else {
        let names: Vec<&str> = region.columns.iter().take(20).map(String::as_str).collect();
        problems.add(
            "bad_target",
            shown,
            format!("no column {}; columns: {}", repr_str(name), names.join(", ")),
        );
        return None;
    };
    let first = area.first.row + region.header_rows;
    let last = area.last.row.saturating_sub(region.totals_rows);
    if last < first {
        problems.add(
            "bad_target",
            shown,
            "the table has no data rows: give t:<table>/header or the whole table",
        );
        return None;
    }
    let column = area.first.column + u32::try_from(at).unwrap_or(0);
    Some(Area {
        first: Cell { row: first, column },
        last: Cell { row: last, column },
    })
}

/// The forms a table target takes, as a refusal lists them.
const TABLE_FORMS: &str =
    "t:Orders (the whole table), t:Orders/header (its header row) or t:Orders[Qty] (a column's data cells)";

/// The cells a table address names now (round 63, R3.2): `t:Orders` the whole table,
/// `t:Orders/header` (or `[#Headers]`, Excel's own) its header row, `t:Orders[Qty]` the
/// column's data cells (as Excel's `Orders[Qty]`: no header or totals); `None`, its problem
/// noted, otherwise.
fn table_target<'h>(head: &Head<'h>, table: &TableAddress, shown: &str, problems: &mut Problems) -> Option<Target<'h>> {
    let region = match head.regions.find(head.book, table, head.sources, head.settings) {
        Ok(region) => region,
        Err(error) => {
            problems.add(
                "bad_target",
                shown,
                error.to_string().chars().take(300).collect::<String>(),
            );
            return None;
        }
    };
    let sheet = head.book.sheets().iter().find(|s| s.name == region.sheet);
    let Some(sheet) = sheet.filter(|s| region.span.is_none() && s.part.is_some() && s.holds_cells()) else {
        problems.add(
            "bad_target",
            shown,
            "the table's cells are not one range of one worksheet: give its range, as Stock!A1:H9",
        );
        return None;
    };
    let area = region.area;
    let rows = |first: u32, last: u32| Area {
        first: Cell {
            row: first,
            column: area.first.column,
        },
        last: Cell {
            row: last,
            column: area.last.column,
        },
    };
    let selection = table.selection();
    let header_named = |text: &str| {
        let folded = casefold(text);
        folded == "header" || folded == "#headers"
    };
    let (picked, pick) = match (selection.row(), selection.column()) {
        (None, None) => (area, TablePick::Whole),
        (Some(Row::Key(key)), None) | (None, Some(Column::Name(key))) if header_named(key) => {
            if region.header_rows == 0 {
                problems.add(
                    "bad_target",
                    shown,
                    "the table has no header row: give t:<table> or a column",
                );
                return None;
            }
            (
                rows(area.first.row, area.first.row + region.header_rows - 1),
                TablePick::Header,
            )
        }
        (None, Some(Column::Name(name))) => (table_column(&region, name, shown, problems)?, TablePick::Column),
        _ => {
            problems.add("bad_target", shown, format!("xlsx_format takes {TABLE_FORMS}"));
            return None;
        }
    };
    let text = format_range(&label(sheet), Some(picked), Span::Cells);
    Some(Target {
        sheet,
        area: picked,
        span: Span::Cells,
        text,
        table: Some((pick, area, region.header_rows)),
    })
}

/// The font's options checked (0.1's `_font_spec`).
fn font_checked(o: &Options, font: &mut FontSpec, problems: &mut Problems) {
    if let Some(color) = &o.color {
        font.color = colour(color, "font.color", problems);
    }
    if let Some(size) = &o.size {
        match size.as_f64().filter(|s| s.is_finite() && (1.0..=409.0).contains(s)) {
            Some(points) => font.size = Some(points),
            None => problems.add(
                "bad_format",
                "font.size",
                format!("a size in points, 1 to 409, not {}", number_repr(size)),
            ),
        }
    }
    if let Some(name) = &o.font {
        let stripped = name.trim_matches(ooxml_xml::view::py_space);
        if stripped.is_empty() || name.chars().count() > 31 {
            problems.add(
                "bad_format",
                "font.name",
                "a font's name, as Arial (at most 31 characters)",
            );
        } else {
            font.name = Some(stripped.to_owned());
        }
    }
}

/// A number format code checked (0.1's `_number_format_spec`, and what Excel opens);
/// `None`, its problem noted, where refused.
fn number_format_checked(code: &str, problems: &mut Problems) -> Option<String> {
    if code.trim_matches(ooxml_xml::view::py_space).is_empty() || code.chars().count() > 255 {
        problems.add(
            "bad_format",
            "number_format",
            "a format code (at most 255 characters), as 0.0 or #,##0.00",
        );
        return None;
    }
    if let Some(why) = ooxml_numfmt::accepted::refusal(code) {
        // decision xlsx-numfmt-checked-2026-12-09: Excel does not open such a code
        problems.add(
            "bad_format",
            "number_format",
            format!("Excel does not open this format code: {why}; give one as 0.0 or #,##0.00"),
        );
        return None;
    }
    Some(code.to_owned())
}

/// The column `like` names (its cell's, or the whole column): its sheet as stored, and its number.
struct LikeColumn {
    sheet: String,
    column: u32,
    /// `like` named the whole column (`Stock!D:D`): its width goes onto every target's
    /// columns, cells too (round 63, R3.3).
    whole: bool,
}

/// The cell format of the cell `like` names (0.1's `_like`) and its column; `None`, its
/// problem noted, where it names none.
fn like_of(
    head: &Head<'_>,
    writer: &mut WorkbookWriter,
    like: &str,
    problems: &mut Problems,
) -> Result<Option<(u32, LikeColumn)>, ToolError> {
    let range = match parse_address(like) {
        Ok(Address::Range(range))
            if range.kind() == Kind::Cell
                || (range.span() == Span::Columns && range.area().first.column == range.area().last.column) =>
        {
            range
        }
        _ => {
            problems.add(
                "bad_format",
                "like",
                format!(
                    "one cell with its sheet, as Stock!D2, or one whole column, as Stock!D:D (its format and width), not {}",
                    repr_str(like)
                ),
            );
            return Ok(None);
        }
    };
    let Ok(sheet) = head.regions.sheet_of(head.book, range.sheet()) else {
        problems.add(
            "bad_format",
            "like",
            format!("no sheet in {}; sheets: {}", repr_str(like), sheet_names(head)),
        );
        return Ok(None);
    };
    if sheet.part.is_none() || !sheet.holds_cells() {
        problems.add("bad_format", "like", format!("{like} is not on a worksheet"));
        return Ok(None);
    }
    let first = range.area().first;
    let whole = range.span() == Span::Columns;
    let style = if whole {
        // a whole column's own format (its `col style`), round 63 R3.3
        writer
            .columns(sheet.stored_name())
            .map_err(internal)?
            .get(first.column)
            .into_iter()
            .find(|(n, _)| n == "style")
            .and_then(|(_, v)| v.trim().parse::<u32>().ok())
            .unwrap_or(0)
    } else {
        writer.style(sheet.stored_name(), first, true).map_err(internal)?
    };
    let column = LikeColumn {
        sheet: sheet.stored_name().to_owned(),
        column: first.column,
        whole,
    };
    Ok(Some((style, column)))
}

/// The sheets the model may see, as a refusal lists them (at most 20).
fn sheet_names(head: &Head<'_>) -> String {
    visible(head)
        .take(20)
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `#RRGGBB` (or `RRGGBB`) as the colour a file writes; `None`, its problem noted, otherwise.
fn colour(text: &str, at: &str, problems: &mut Problems) -> Option<String> {
    let stripped = text.trim_matches(ooxml_xml::view::py_space);
    let hex = stripped.strip_prefix('#').unwrap_or(stripped);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(format!("FF{}", hex.to_ascii_uppercase()));
    }
    problems.add(
        "bad_format",
        at,
        format!("a colour is {COLOUR}, not {}", repr_str(text)),
    );
    None
}

/// A number as Python writes the value the call gave (`12` or `12.5`).
fn number_repr(value: &Value) -> String {
    match (value.as_i64(), value.as_f64()) {
        (Some(whole), _) if value.is_i64() || value.is_u64() => whole.to_string(),
        (_, Some(number)) => repr_float(number),
        _ => value.to_string(),
    }
}

/// `n` with a comma between each three digits (Python's `{n:,}`).
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The sides of `area` `cell` is on.
fn edges_of(area: Area, cell: Cell) -> Edges {
    Edges {
        top: cell.row == area.first.row,
        bottom: cell.row == area.last.row,
        left: cell.column == area.first.column,
        right: cell.column == area.last.column,
    }
}

/// A protected sheet that does not allow what the part does, and the host's write policy
/// (0.1's `guard`): `protected` the actions a protected sheet must allow (`None`: refused on
/// any protected sheet; `view`, a window's view, always allowed); `whole_sheet` for a
/// sheet's settings, which the policy must cover the whole sheet for.
fn guard(
    head: &Head<'_>,
    call: &BookCall<'_>,
    item: &Target<'_>,
    protected: Option<&[&str]>,
    whole_sheet: bool,
    problems: &mut Problems,
) -> Result<(), ToolError> {
    let part = item.sheet.part.clone().unwrap_or_default();
    let allowed = if call.policies.is_empty() {
        None
    } else {
        match Allowed::resolve(head.book, (head.regions, head.sources, head.settings), call.policies) {
            Ok(allowed) => Some(allowed),
            Err(PolicyError::Refused(refused)) => {
                problems.add("bad_policy", "policy", refused.message);
                return Ok(());
            }
            Err(PolicyError::Unreadable(message)) => return Err(ToolError::internal(message, WHERE)),
        }
    };
    if !protection_allows(head, &part, protected)? {
        // decision protected-way-out-2026-12-06: 0.1 named wb.unprotect_sheet; xlsx_manage_sheets unprotects
        let allowing = protected.map_or(String::new(), |a| {
            let named: Vec<&str> = a
                .iter()
                .map(|attribute| super::manage_sheets::allow_named(attribute).unwrap_or(attribute))
                .collect();
            format!(", or protect it with allow {}", named.join(" and "))
        });
        problems.add(
            "protected",
            &item.text,
            format!("unprotect the sheet first (xlsx_manage_sheets action unprotect){allowing}"),
        );
        return Ok(());
    }
    let area = if whole_sheet {
        Area {
            first: Cell { row: 1, column: 1 },
            last: Cell {
                row: MAX_ROW,
                column: MAX_COLUMN,
            },
        }
    } else {
        item.area
    };
    if allowed.is_some_and(|a| !a.allows_area(&part, area)) {
        let what = if whole_sheet { "the whole sheet" } else { "these cells" };
        problems.add(
            "not_writable",
            &item.text,
            format!("the host's write policy does not cover {what}"),
        );
    }
    Ok(())
}

/// Whether the sheet `part`'s protection lets every action of `actions` be done: true for a
/// sheet that is not protected, and for `view` (0.1's `protection_allows`; a left-out flag
/// protects, ECMA-376 Part 1, 18.3.1.85).
fn protection_allows(head: &Head<'_>, part: &str, actions: Option<&[&str]>) -> Result<bool, ToolError> {
    let Some(tree) = head.package.tree(part).map_err(|e| internal(e.into()))? else {
        return Ok(true);
    };
    let Some(node) = tree.root().find(Some(SML_NS), "sheetProtection") else {
        return Ok(true);
    };
    let protected = matches!(
        node.attribute(None, "sheet")
            .map(|v| v.trim_matches(ooxml_xml::view::py_space).to_lowercase())
            .as_deref(),
        Some("1" | "true")
    );
    if !protected {
        return Ok(true);
    }
    let Some(actions) = actions else {
        return Ok(false);
    };
    Ok(actions.iter().all(|action| {
        *action == "view" || {
            let v = node
                .attribute(None, action)
                .unwrap_or("1")
                .trim_matches(ooxml_xml::view::py_space)
                .to_lowercase();
            matches!(v.as_str(), "0" | "false")
        }
    }))
}

/// The edit refusal `code` of a call, as 0.1's tool made an `EditError` a `refused` error
/// (`field` `target`; `details` its code, the first code's places, and every problem).
fn refused(call: &BookCall<'_>, code: &str, detail: Option<String>, problems: &Problems) -> ToolError {
    let found = &problems.0;
    let mut detail = detail;
    let mut addresses: Vec<&str> = Vec::new();
    if let Some((first_code, _, first)) = found.first() {
        addresses = found
            .iter()
            .filter(|(c, _, _)| c == first_code)
            .map(|(_, a, _)| a.as_str())
            .take(MAX_ADDRESSES)
            .collect();
        let others: Vec<String> = found.iter().skip(1).map(|(_, a, d)| format!("{a}: {d}")).collect();
        let mut text = first.clone();
        if !others.is_empty() {
            text = format!(
                "{text}; also {}",
                others.iter().take(10).cloned().collect::<Vec<_>>().join("; ")
            );
        }
        detail = Some(text);
    }
    let mut message = message_of(code).to_owned();
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        message = format!("{message}: {detail}");
    }
    if !addresses.is_empty() {
        message = format!("{message} ({})", addresses.join(", "));
    }
    let fields: Vec<String> = found
        .iter()
        .map(|(_, a, _)| field_of(a))
        .fold(Vec::new(), |mut out, f| {
            if !out.contains(&f) {
                out.push(f);
            }
            out
        });
    let way_out = again(call, &fields.iter().map(String::as_str).collect::<Vec<_>>());
    let mut error = ToolError::refusal(Refusal::Refused, message, way_out)
        .at("target")
        .with_detail("code", Value::from(code))
        .with_detail("addresses", Value::from(addresses));
    if !found.is_empty() {
        let listed: Vec<Value> = found
            .iter()
            .take(MAX_PROBLEMS)
            .map(|(c, a, _)| {
                let mut one = Map::new();
                one.insert("code".into(), Value::from(*c));
                one.insert("a".into(), Value::from(a.as_str()));
                Value::Object(one)
            })
            .collect();
        error = error.with_detail("problems", Value::Array(listed));
    }
    error
}

/// The call's field a problem's place is in (`font.color` is `color`, a freeze's `at` is
/// `freeze`; a range is `target`).
fn field_of(at: &str) -> String {
    match at {
        "font.color" => "color".into(),
        "font.size" => "size".into(),
        "font.name" => "font".into(),
        "at" => "freeze".into(),
        "fill" | "like" | "style" | "number_format" | "width" | "height" | "filter" => at.into(),
        _ => "target".into(),
    }
}

/// What each of `xlsx_format`'s refusal codes says (0.1's `EDIT_CODES`).
fn message_of(code: &str) -> &'static str {
    match code {
        "bad_format" => "not a formatting option or value that can be written",
        "bad_target" => "not cells, columns, rows or a sheet that can be formatted",
        "no_cell_style" => "the workbook has no cell style of that name",
        "too_many_cells" => "more cells than one formatting call takes",
        "unmeasured_font" => "a cell's font has no measured widths to fit a column to",
        "filter_range" => "not a header row an AutoFilter can be set on",
        "filter_table" => "the range meets a table, whose filter is its own",
        "filter_column" => "the AutoFilter has no such column",
        "bad_filter" => "not criteria an AutoFilter takes",
        "filter_unmeasured" => "a filtered column holds cells whose shown text is not measured",
        "filter_formulas" => "a filtered column holds formulas whose saved values may be stale",
        _ => super::message_of(code),
    }
}

/// The call again, with `fill` the fields to put right.
fn again(call: &BookCall<'_>, fill: &[&str]) -> WayOut {
    WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments: call.arguments.clone(),
        fill: fill.iter().map(|f| (*f).to_owned()).collect(),
    })
}

fn invalid(call: &BookCall<'_>, message: &str, field: &str, fill: &[&str]) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, again(call, fill)).at(field)
}

/// A library error as the workbook tools answer it (`edit::write_error`).
fn internal(error: ooxml_sheets::SheetsError) -> ToolError {
    super::write_error(error, WHERE)
}
