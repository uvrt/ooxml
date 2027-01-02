//! Owns: `format_cells` of `ppt_edit_table` (0.1's `_format_cells`): cells given a fill and borders, or back to
//! their table's style (`inherit`), and what the reply then says: that nothing was there to take off, or that
//! the text of some still has a colour of its own, which a value's colour (`style_by_value`) brought along
//! with the fill, and the call that takes that off.
//!
//! Must not: know which cells a line is written on (`ooxml_slides::table::format`).

use super::{borders, index, Acted, EditTableEdit};
use crate::args::EditTable;
use crate::edit::Working;
use crate::shapes::{fill_of, is_inherit};
use crate::tables::table_in;
use ooxml_drawingml::shape_props::{self, Fill};
use ooxml_slides::table::{cells, format, rows, table_of};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{child, children, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

/// The rows and cells named at most.
const NAMED: usize = 8;

impl EditTableEdit<'_> {
    /// `format_cells` (0.1's `_format_cells`): the rows and columns checked, then each cell
    /// given the fill and the borders; what `inherit` has to say, in the reply's summary ([`coloured_text`]).
    pub(super) fn format_cells(
        &self,
        working: &mut Working,
        address: &str,
        acted: &mut Acted,
    ) -> Result<(), ToolError> {
        let args = self.args;
        let borders = args.borders.as_deref().unwrap_or_default();
        if args.fill.is_none() && borders.is_empty() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "format_cells needs fill or borders",
                WayOut::names(["fill".to_owned(), "borders".to_owned()])
                    .unwrap_or_else(|| WayOut::one(Value::from("fill"))),
            )
            .at("fill"));
        }
        let (rows, columns) = self.table_size(working)?;
        let row_list: Vec<usize> = args
            .rows
            .as_ref()
            .map_or_else(|| (0..rows).collect(), |r| r.iter().map(|v| index(*v)).collect());
        let column_list: Vec<usize> = args
            .columns
            .as_ref()
            .map_or_else(|| (0..columns).collect(), |c| c.iter().map(|v| index(*v)).collect());
        if let Some(row) = row_list.iter().find(|r| **r >= rows) {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no row {row}"),
                WayOut::one(json!({"rows": rows})),
            )
            .at("rows"));
        }
        if let Some(column) = column_list.iter().find(|c| **c >= columns) {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no column {column}"),
                WayOut::one(json!({"columns": columns})),
            )
            .at("columns"));
        }
        let back = args.fill.as_deref().is_some_and(is_inherit);
        let fill = match args.fill.as_deref() {
            Some(_) if back => Some(Fill::Inherit),
            given => given.map(fill_of).transpose()?,
        };
        let lines = borders::read(borders)?;
        let cells: Vec<(usize, usize)> = row_list
            .iter()
            .flat_map(|row| column_list.iter().map(move |column| (*row, *column)))
            .collect();
        let before = table_in(working, &self.found.part, &self.found.local)?;
        self.change_table(working, |table| {
            format::format_cells(table, &cells, fill.as_ref(), &lines);
        })?;
        let after = table_in(working, &self.found.part, &self.found.local)?;
        let text = table_of(&after).filter(|_| back);
        let text = text.and_then(|table| coloured_text(table, address, &cells));
        let unchanged = only(args) && table_of(&before) == table_of(&after);
        if unchanged {
            let extra = Map::from_iter([("unchanged".to_owned(), Value::Bool(true))]);
            acted.extra = Some(extra);
        }
        if unchanged || text.is_some() {
            let nothing = if unchanged {
                ": no change, the cells have nothing of their own there"
            } else {
                ""
            };
            let text = text.unwrap_or_default();
            acted.summary = Some(format!("format_cells on table {address}{nothing}{text}"));
        }
        Ok(())
    }
}

/// Whether `args` gives cells nothing but what takes something off.
fn only(args: &EditTable) -> bool {
    let borders = args.borders.as_deref().unwrap_or_default();
    args.fill.as_deref().is_none_or(is_inherit)
        && (borders.iter()).all(|border| border.color.as_deref().is_some_and(is_inherit))
}

/// What the reply says of the text of `named` cells of `table` (at `address`) that keeps a colour of its
/// own: the row, the column or the cells it is in, as `ppt_format_text` takes them.
fn coloured_text(table: &Element, address: &str, named: &[(usize, usize)]) -> Option<String> {
    let all: Vec<Vec<bool>> = rows(table)
        .map(|row| cells(row).map(|cell| has_coloured_text(cell)).collect())
        .collect();
    let coloured = |(row, column): (usize, usize)| all.get(row).and_then(|row| row.get(column)) == Some(&true);
    let mut left: Vec<(usize, usize)> = named.iter().copied().filter(|cell| coloured(*cell)).collect();
    left.sort_unstable();
    left.dedup();
    let column = left.first()?.1;
    let (high, wide) = (all.len(), all.first().map_or(0, Vec::len));
    let whole = |row: usize| wide > 1 && left.iter().filter(|cell| cell.0 == row).count() == wide;
    let mut places: Vec<String> = if left.len() == high * wide {
        vec![address.to_owned()]
    } else if high > 1 && left.len() == high && left.iter().all(|cell| cell.1 == column) {
        vec![format!("{address}/col{column}")]
    } else {
        let place = |(row, column): &(usize, usize)| {
            if whole(*row) {
                format!("{address}/row{row}")
            } else {
                format!("{address}/cell{row},{column}")
            }
        };
        left.iter().map(place).collect()
    };
    places.dedup();
    let more = match places.len().saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    places.truncate(NAMED);
    Some(format!(
        "; text still has a colour of its own: ppt_format_text color inherit on {}{more}",
        places.join(", ")
    ))
}

/// Whether the text of `cell`, or what is typed next in an empty one, states a colour.
fn has_coloured_text(cell: &Element) -> bool {
    let Some(body) = child(cell, "txBody") else {
        return false;
    };
    let states =
        |properties: Option<&Element>| properties.is_some_and(|properties| shape_props::fill_of(properties).is_some());
    let mut runs = children(body, "p")
        .flat_map(|paragraph| paragraph.child_elements())
        .filter(|piece| matches!(local(piece), "r" | "fld"))
        .peekable();
    if runs.peek().is_some() {
        return runs.any(|run| states(child(run, "rPr")));
    }
    children(body, "p").any(|paragraph| states(child(paragraph, "endParaRPr")))
}
