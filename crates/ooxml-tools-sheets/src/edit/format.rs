//! Owns: `xlsx_format` as xlsx-agent 0.1.43 serves it (`tools/formatting.py`, and
//! `Workbook.format` in `edit/format.py`): the flat options read as a cell format's parts, the
//! targets (ranges with their sheet) found among the sheets the model may see, every problem
//! of a call met before anything changes and refused together (0.1's `Problems`: the first
//! code's places as `addresses`, each problem in `problems`), and the cells' formats derived
//! by [`ooxml_sheets::write::CellFormats`] in one step.
//!
//! Accepting intent (rule 1): `fill` `none` takes the fill away, `centre` and `middle` are
//! read by the schema's enum as 0.1's. A no-op is no error (rule 3): `changed: 0`. Every
//! refusal carries its way out (rule 2): the call again with the fields to put right.
//!
//! Not yet served (lane ph4-xf, PR2): whole columns and rows, column widths and AutoFit, row
//! heights, frozen panes and gridlines: refused as not supported, nothing changed.
//!
//! Must not: carry a sheet's facts to the version it makes (a format is no plain cell write:
//! #720's rule), or name a cell's value.

use super::{BookEdit, Head, Prepared};
use crate::args::{FormatBorder, FormatHorizontal, FormatVertical, XlsxFormat};
use crate::call::{not_supported, BookCall};
use crate::ranges::{by_sheet, capped};
use ooxml_base::pyfmt::{repr_float, repr_str};
use ooxml_sheets::address::{format_address, format_sheet, parse_address, Address, Kind, Span};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::policy::{Allowed, PolicyError};
use ooxml_sheets::write::{BorderLine, BorderSides, CellFormats, Edges, FontSpec, FormatSpec};
use ooxml_sheets::{Area, Cell, WorkbookWriter, SML_NS};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:format";
/// The most cells one call formats (0.1's `MAX_CELLS`).
const MAX_CELLS: u64 = 1_000_000;
/// The most problems one refusal lists, and the most places as its `addresses`.
const MAX_PROBLEMS: usize = 50;
const MAX_ADDRESSES: usize = 20;
/// What a colour is.
const COLOUR: &str = r##""#RRGGBB", as "#1F3864""##;
/// What a protected sheet must allow for cells to be formatted (0.1's `needs["cells"]`).
const FORMAT_CELLS: &str = "formatCells";

/// `xlsx_format`'s handler.
pub fn xlsx_format(args: &XlsxFormat, call: &BookCall<'_>) -> ToolResult<Value> {
    match run(args, call) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxFormat, call: &BookCall<'_>) -> Result<ToolResult<Value>, ToolError> {
    let cell_options = Options::of(args);
    let layout = args.width.is_some()
        || args.fit.is_some()
        || args.height.is_some()
        || args.freeze.is_some()
        || args.gridlines.is_some();
    if cell_options.is_empty() && !layout {
        return Err(invalid(
            call,
            "nothing to change: give a format, width, fit, height, freeze or gridlines",
            "target",
            &["bold"],
        ));
    }
    if args.width.is_some() && args.fit == Some(true) {
        return Err(invalid(call, "give width or fit, not both", "fit", &[]));
    }
    let whole = args
        .target
        .iter()
        .any(|t| matches!(parse_address(t), Ok(Address::Range(r)) if matches!(r.span(), Span::Columns | Span::Rows)));
    if (layout && args.fit != Some(false)) || whole {
        return Err(not_supported(call));
    }
    let mut done = Done::new(String::new());
    let data = if cell_options.is_empty() {
        let mut data = Map::new();
        data.insert("changed".into(), Value::from(0));
        Value::Object(data)
    } else {
        let Some(editor) = call.editor else {
            return Err(ToolError::internal("no editor for a workbook edit", WHERE));
        };
        let edited = editor.run(&FormatCells {
            call,
            targets: &args.target,
            options: cell_options,
        })?;
        if edited.changed {
            done.changed.push(call.doc.to_owned());
        }
        edited.out
    };
    let changed = data.get("changed").and_then(Value::as_u64).unwrap_or(0);
    done.summary = format!("Formatted {} ({changed} change(s))", args.target.join(", "));
    done.data = Some(data);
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

/// The problems of one call, in the order met (0.1's `Problems`).
#[derive(Debug, Default)]
struct Problems(Vec<(&'static str, String, String)>);

impl Problems {
    fn add(&mut self, code: &'static str, at: &str, detail: impl Into<String>) {
        self.0.push((code, at.to_owned(), detail.into()));
    }
}

/// One range a call formats.
struct Target<'h> {
    sheet: &'h SheetEntry,
    area: Area,
    text: String,
}

/// A call's cell formatting, worked out on the head.
struct FormatCells<'c> {
    call: &'c BookCall<'c>,
    targets: &'c [String],
    options: Options,
}

impl BookEdit for FormatCells<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let call = self.call;
        let main = head.package.tree(head.book.part()).map_err(|e| internal(e.into()))?;
        if main.is_some_and(|t| t.root().name().namespace() != Some(SML_NS)) {
            return Err(refused(call, "strict", None, &Problems::default()));
        }
        let mut problems = Problems::default();
        let found = self.targets(head, &mut problems);
        let mut writer = WorkbookWriter::for_edit(head.package.clone()).map_err(internal)?;
        if writer.style_count().map_err(internal)?.is_none() {
            let detail = "the workbook has no stylesheet to add formats to".to_owned();
            return Err(refused(call, "bad_format", Some(detail), &Problems::default()));
        }
        let spec = self.spec(head, &mut writer, &mut problems)?;
        if spec.is_empty() && problems.0.is_empty() {
            problems.add(
                "bad_format",
                "options",
                "nothing to change: give font, fill, border, alignment, number_format, protection, like or style",
            );
        }
        for item in &found {
            guard(head, call, item, &mut problems)?;
        }
        let total: u64 = found
            .iter()
            .map(|t| u64::from(t.area.rows()) * u64::from(t.area.columns()))
            .sum();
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
        if let Some((code, _, _)) = problems.0.first() {
            return Err(refused(call, code, None, &problems));
        }
        let (formats, changed, cells) = apply(&mut writer, &found, &spec)?;
        let package = writer
            .finish_package()
            .map_err(internal)?
            .filter(|p| !p.same_parts(head.package));
        let grouped = by_sheet(cells.iter().map(|(s, r, c)| (s.as_str(), *r, *c)));
        let (listed, _, _) = capped(&grouped);
        let mut out = Map::new();
        out.insert("changed".into(), Value::from(changed));
        if !listed.is_empty() {
            let map: Map<String, Value> = listed.into_iter().map(|(s, r)| (s, Value::from(r))).collect();
            out.insert("cells".into(), Value::Object(map));
        }
        if formats.added() > 0 {
            out.insert("formats_added".into(), Value::from(formats.added()));
        }
        let mut reads: Vec<String> = found.iter().filter_map(|t| t.sheet.part.clone()).collect();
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

/// What [`apply`] did: the formats derived, the cells changed, each cell by its sheet's label.
type Applied = (CellFormats, usize, Vec<(String, u32, u32)>);

/// Each cell of `found` given its format with `spec` applied: the formats derived, how many
/// cells changed, and each cell formatted by its sheet's label.
fn apply(writer: &mut WorkbookWriter, found: &[Target<'_>], spec: &FormatSpec) -> Result<Applied, ToolError> {
    let mut formats = CellFormats::default();
    let mut memo: HashMap<(u32, Edges), u32> = HashMap::new();
    let mut changed = 0usize;
    let mut cells: Vec<(String, u32, u32)> = Vec::new();
    for item in found {
        let name = item.sheet.stored_name().to_owned();
        let label = format_sheet(
            Some(&item.sheet.name),
            item.sheet.id.and_then(|i| u32::try_from(i).ok()),
        )
        .unwrap_or_else(|_| item.sheet.name.clone());
        for cell in item.area.cells() {
            let edges = if spec.outlines() {
                edges_of(item.area, cell)
            } else {
                Edges::default()
            };
            let base = writer.style(&name, cell, true).map_err(internal)?;
            let made = match memo.get(&(base, edges)) {
                Some(made) => *made,
                None => {
                    let made = formats.derive(writer, base, spec, edges).map_err(internal)?;
                    memo.insert((base, edges), made);
                    made
                }
            };
            if writer.set_style(&name, cell, made).map_err(internal)? {
                changed += 1;
            }
            cells.push((label.clone(), cell.row, cell.column));
        }
    }
    Ok((formats, changed, cells))
}

impl FormatCells<'_> {
    /// The ranges the call names, each on a worksheet the model may see (0.1's `targets`).
    fn targets<'h>(&self, head: &Head<'h>, problems: &mut Problems) -> Vec<Target<'h>> {
        let mut out = Vec::new();
        for text in self.targets {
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
                Ok(_) => {
                    problems.add(
                        "bad_target",
                        &shown,
                        "a range with its sheet, as Stock!A1:H1, Stock!D:D or Stock!3:3",
                    );
                    continue;
                }
            };
            if range.kind() == Kind::Sheet {
                problems.add(
                    "bad_target",
                    &shown,
                    "this takes cells, as Stock!A1:H1 or whole columns, as Stock!D:F or whole rows, as Stock!2:5",
                );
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
                text: format_address(&Address::Range(range)),
            });
        }
        out
    }

    /// The options checked (0.1's `read_spec`): every problem added to `problems`.
    fn spec(
        &self,
        head: &Head<'_>,
        writer: &mut WorkbookWriter,
        problems: &mut Problems,
    ) -> Result<FormatSpec, ToolError> {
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
            (Some(like), None) => spec.like = like_of(head, writer, like, problems)?,
            (None, Some(style)) => match writer.cell_style(style).map_err(internal)? {
                Ok(found) => spec.style = Some(found),
                Err(detail) => problems.add("no_cell_style", "style", detail),
            },
            (None, None) => {}
        }
        Ok(spec)
    }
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

/// The cell format of the cell `like` names (0.1's `_like`); `None`, its problem noted, where
/// it names none.
fn like_of(
    head: &Head<'_>,
    writer: &mut WorkbookWriter,
    like: &str,
    problems: &mut Problems,
) -> Result<Option<u32>, ToolError> {
    let cell = match parse_address(like) {
        Ok(Address::Range(range)) if range.kind() == Kind::Cell => range,
        _ => {
            problems.add(
                "bad_format",
                "like",
                format!("one cell with its sheet, as Stock!D2, not {}", repr_str(like)),
            );
            return Ok(None);
        }
    };
    let Ok(sheet) = head.regions.sheet_of(head.book, cell.sheet()) else {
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
    let style = writer
        .style(sheet.stored_name(), cell.area().first, true)
        .map_err(internal)?;
    Ok(Some(style))
}

/// The sheets the model may see, as a refusal lists them (at most 20).
fn sheet_names(head: &Head<'_>) -> String {
    head.book
        .sheets()
        .iter()
        .filter(|s| !head.regions.sheet_withheld(&s.name))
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

/// A protected sheet that does not allow formatting cells, and the host's write policy
/// (0.1's `guard`, with `formatCells` asked).
fn guard(head: &Head<'_>, call: &BookCall<'_>, item: &Target<'_>, problems: &mut Problems) -> Result<(), ToolError> {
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
    if !protection_allows(head, &part, FORMAT_CELLS)? {
        // decision protected-way-out-2026-12-06: 0.1 named wb.unprotect_sheet, which no tool gives
        problems.add(
            "protected",
            &item.text,
            "the workbook's owner unprotects the sheet, or protects it allowing formatCells: no tool here \
             removes a sheet's protection",
        );
        return Ok(());
    }
    if allowed.is_some_and(|a| !a.allows_area(&part, item.area)) {
        problems.add(
            "not_writable",
            &item.text,
            "the host's write policy does not cover these cells",
        );
    }
    Ok(())
}

/// Whether the sheet `part`'s protection lets `action` be done: true for a sheet that is not
/// protected (0.1's `protection_allows`; a left-out flag protects, ECMA-376 Part 1, 18.3.1.85).
fn protection_allows(head: &Head<'_>, part: &str, action: &str) -> Result<bool, ToolError> {
    let Some(tree) = head.package.tree(part).map_err(|e| internal(e.into()))? else {
        return Ok(true);
    };
    let on = |v: Option<&str>, default: &str| {
        let v = v
            .unwrap_or(default)
            .trim_matches(ooxml_xml::view::py_space)
            .to_lowercase();
        !matches!(v.as_str(), "0" | "false")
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
    Ok(!protected || !on(node.attribute(None, action), "1"))
}

/// The edit refusal `code` of a call, as 0.1's tool made an `EditError` of `Workbook.format`
/// a `refused` error (`field` `target`; `details` its code, the first code's places, and
/// every problem).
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

/// The call's field a problem's place is in (`font.color` is `color`; a range is `target`).
fn field_of(at: &str) -> String {
    match at {
        "font.color" => "color".into(),
        "font.size" => "size".into(),
        "font.name" => "font".into(),
        "fill" | "like" | "style" | "number_format" => at.into(),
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

fn internal(error: ooxml_sheets::SheetsError) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}
