//! Owns: the lines of a table's cells that PowerPoint does not draw, as the checks state them
//! (`hidden_lines`, decision table-lines-written-2026-12-29): each edge's with the call that draws
//! them.
//!
//! Must not: know which cell PowerPoint asks (`ooxml_slides::table::edges`).

use crate::read::geometry::colour_text;
use crate::read::sheet::{pt, Sheet};
use crate::text::spec::deck_colour;
use ooxml_drawingml::shape_props::line_fill;
use ooxml_slides::table::edges::{alike, hidden_lines as hidden, HiddenLine};
use ooxml_slides::table::table_of;
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const NOTE: &str = "hidden_lines: PowerPoint does not draw a line these cells state: for an edge it asks the cell above or to the left, and of a merged cell the first. fix is the call that draws it";
/// At most this many in one result; `hidden_lines_total` counts them all.
const LISTED: usize = 10;

/// The hidden lines of the tables on `sheet`, a slide's, each as the reply lists it (addresses by
/// `ids`); of the shapes `told` only, where given.
pub(super) fn hidden_lines(sheet: &Sheet, ids: &HashMap<Vec<usize>, String>, told: Option<&[String]>) -> Vec<Value> {
    let mut out = Vec::new();
    for shape in sheet.shapes() {
        let (Some(table), Some(id)) = (table_of(shape.element), ids.get(&shape.path)) else {
            continue;
        };
        if told.is_none_or(|told| told.contains(id)) {
            out.extend(hidden(table).chunk_by(one_line).filter_map(|line| entry(id, line)));
        }
    }
    out
}

/// Whether two cells side by side state the same line on the same edge.
fn one_line(a: &HiddenLine, b: &HiddenLine) -> bool {
    let along = |line: &HiddenLine| line.side.axis().cell(line.cell.0, line.cell.1).0;
    a.side == b.side && along(a) == along(b) && alike(&a.line, &b.line)
}

/// One line: its table, the cells that state it and the side, and the call that draws it, where
/// the tool can say its colour.
fn entry(table: &str, line: &[HiddenLine]) -> Option<Value> {
    let first = line.first()?;
    let cells: Vec<String> = line.iter().map(|l| format!("{},{}", l.cell.0, l.cell.1)).collect();
    let mut out = Map::new();
    out.insert("shape".into(), Value::from(table));
    out.insert("cells".into(), Value::from(cells));
    out.insert("side".into(), Value::from(first.side.name()));
    if let Some(border) = border(first.side.name(), &first.line) {
        let mut rows: Vec<usize> = line.iter().map(|l| l.cell.0).collect();
        let mut columns: Vec<usize> = line.iter().map(|l| l.cell.1).collect();
        rows.dedup();
        columns.dedup();
        out.insert(
            "fix".into(),
            json!({"tool": "ppt_edit_table", "target": table, "action": "format_cells",
                   "rows": rows, "columns": columns, "borders": [border]}),
        );
    }
    Some(Value::Object(out))
}

/// `line` as `format_cells` takes it on `side`: none for a gradient or a pattern, a colour the tool
/// does not take, or a width of 0 (which takes a line away).
fn border(side: &str, line: &Element) -> Option<Value> {
    let fill = line_fill(line).filter(|fill| local(fill) == "solidFill")?;
    let colour = elements(fill).next().map(colour_text)?;
    deck_colour(&colour).ok()?;
    // a line that states no width is 0.75 pt
    let width: i64 = attr(line, "w")
        .map_or(Some(9_525), |w| w.parse().ok())
        .filter(|w| *w > 0)?;
    Some(json!({"side": side, "width": pt(width), "color": colour}))
}

/// `hidden_lines` of `found` in `out`, at most [`LISTED`]; nothing of none.
pub(super) fn list(mut found: Vec<Value>, out: &mut Map<String, Value>) {
    if found.is_empty() {
        return;
    }
    let total = found.len();
    found.truncate(LISTED);
    out.insert("hidden_lines".into(), Value::from(found));
    if total > LISTED {
        out.insert("hidden_lines_total".into(), Value::from(total));
    }
    out.insert("hidden_lines_note".into(), Value::from(NOTE));
}
