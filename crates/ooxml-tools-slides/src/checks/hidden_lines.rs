//! Owns: the lines of a table's cells that PowerPoint does not draw, as the checks state them
//! (`hidden_lines`, decision table-lines-written-2026-12-29): each with the call that puts it where it is
//! seen.
//!
//! Must not: know which cell PowerPoint asks (`ooxml_slides::table::edges`).

use crate::read::geometry::colour_text;
use crate::read::sheet::{pt, Sheet};
use crate::text::spec::deck_colour;
use ooxml_drawingml::shape_props::line_fill;
use ooxml_slides::table::edges::{hidden_lines as hidden, HiddenLine, Unseen};
use ooxml_slides::table::table_of;
use ooxml_xml::view::{attr, elements, local};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const NOTE: &str = "hidden_lines: PowerPoint does not draw this line: the cell is covered by a merge, whose first cell it asks. fix puts it on the merged cell";
/// At most this many in one result; `hidden_lines_total` counts them all.
const LISTED: usize = 10;

/// Whether a line hidden so is told. One that only the cell behind an edge states
/// ([`Unseen::Behind`]) is not yet: it is not drawn on the Mac, and Windows is still to be asked
/// (cases ar6 and ac6 of decision table-lines-2026-12-29).
fn is_told(line: &HiddenLine) -> bool {
    matches!(line.why, Unseen::Covered)
}

/// The hidden lines of the tables on `sheet`, a slide's, each as the reply lists it (addresses by
/// `ids`); of the shapes `told` only, where given.
pub(super) fn hidden_lines(sheet: &Sheet, ids: &HashMap<Vec<usize>, String>, told: Option<&[String]>) -> Vec<Value> {
    let mut out = Vec::new();
    for shape in sheet.shapes() {
        let (Some(table), Some(id)) = (table_of(shape.element), ids.get(&shape.path)) else {
            continue;
        };
        if told.is_none_or(|told| told.contains(id)) {
            out.extend(hidden(table).iter().filter(|l| is_told(l)).map(|l| entry(id, l)));
        }
    }
    out
}

/// One line: its table, cell and side, and the call that draws it, where the tool can say its
/// colour.
fn entry(table: &str, line: &HiddenLine) -> Value {
    let (row, column) = line.cell;
    let mut out = Map::new();
    out.insert("shape".into(), Value::from(table));
    out.insert("cell".into(), Value::from(format!("{row},{column}")));
    out.insert("side".into(), Value::from(line.side.name()));
    let solid = line_fill(&line.line).filter(|fill| local(fill) == "solidFill");
    let colour = solid.and_then(|fill| elements(fill).next().map(colour_text));
    if let Some(colour) = colour.filter(|c| deck_colour(c).is_ok()) {
        // a line that states no width is 0.75 pt
        let width = attr(&line.line, "w").and_then(|w| w.parse().ok()).unwrap_or(9_525);
        let border = json!({"side": line.side.name(), "width": pt(width), "color": colour});
        out.insert(
            "fix".into(),
            json!({"tool": "ppt_edit_table", "target": table, "action": "format_cells",
                   "rows": [row], "columns": [column], "borders": [border]}),
        );
    }
    Value::Object(out)
}

/// `hidden_lines` of `found` in `out`, at most [`LISTED`]; nothing of none.
pub(super) fn list(found: Vec<Value>, out: &mut Map<String, Value>) {
    if found.is_empty() {
        return;
    }
    let total = found.len();
    let listed: Vec<Value> = found.into_iter().take(LISTED).collect();
    out.insert("hidden_lines".into(), Value::from(listed));
    if total > LISTED {
        out.insert("hidden_lines_total".into(), Value::from(total));
    }
    out.insert("hidden_lines_note".into(), Value::from(NOTE));
}
