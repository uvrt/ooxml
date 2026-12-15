//! Owns: what a cell being written holds now, as a write's guards and its reply read it
//! ([`CellContent`]: ooxml-edit's `Worksheet.content`), and the format a value written there
//! takes ([`SheetEdit::style`]: the cell's own, or for a cell with none its row's or column's,
//! as a value typed there takes it).
//!
//! Must not: change the sheet.

use super::super::strings::Strings;
use super::{shared, SheetEdit};
use crate::items::{child, is, leading_text};
use crate::sheet::read_cell;
use crate::{Cell, SheetsError, Value};
use ooxml_base::pystr::py_int;

/// What a cell holds: its type, its value (a formula's cached one), its formula.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellContent {
    /// `text`, `number`, `bool`, `error` or `blank`: what its value is (a formula's cached
    /// one).
    pub kind: &'static str,
    /// The value (an error's code as text); `None` for a blank.
    pub value: Option<Value>,
    /// The formula's text, where it holds one (a shared group's member: its master's `si`
    /// alone, so `Some("")`).
    pub formula: Option<String>,
    /// The formula's `t` (`normal` when absent, `shared`, `array`, `dataTable`).
    pub formula_type: Option<String>,
}

impl CellContent {
    /// Its type as a write's reply names it (`old`) and an expectation reads it: `formula`
    /// for any formula cell.
    #[must_use]
    pub fn held(&self) -> &'static str {
        if self.formula.is_some() {
            "formula"
        } else {
            self.kind
        }
    }
}

impl SheetEdit {
    /// What `cell` holds now ([`CellContent`]; a cell not there: a blank).
    ///
    /// # Errors
    /// A cell that cannot be read.
    pub(crate) fn content(&self, cell: Cell, strings: Option<&Strings>) -> Result<CellContent, SheetsError> {
        let Some((_, _, node)) = self.find(cell)? else {
            return Ok(CellContent {
                kind: "blank",
                ..CellContent::default()
            });
        };
        let value = read_cell(&node, &self.part, &|index| shared(strings, index))?;
        let formula = child(&node, "f");
        let kind = match (node.attribute(None, "t").unwrap_or("n"), &value) {
            (_, None) => "blank",
            ("b", _) => "bool",
            ("e", _) => "error",
            ("s" | "inlineStr" | "str", _) => "text",
            (_, Some(Value::Text(_))) => "text",
            _ => "number",
        };
        Ok(CellContent {
            kind,
            value,
            formula: formula.map(|f| leading_text(f).unwrap_or_default()),
            formula_type: formula.map(|f| f.attribute(None, "t").unwrap_or("normal").to_owned()),
        })
    }

    /// The format of `cell` (its `s`; 0 for none), or with `inherited`, for a cell with no
    /// `s` of its own, its row's (`customFormat`) or else its column's, as a value typed
    /// into it takes (ooxml-edit's `Worksheet.style(inherited=True)`).
    ///
    /// # Errors
    /// A cell that cannot be read.
    pub(crate) fn style(&self, cell: Cell, inherited: bool) -> Result<u32, SheetsError> {
        // a cell that is there has its own format, or none (0): only a position holding no
        // cell takes its row's or column's
        if let Some((_, _, node)) = self.find(cell)? {
            return Ok(node.attribute(None, "s").map_or(0, number));
        }
        if !inherited {
            return Ok(0);
        }
        if let Some(row) = self.row_place(i64::from(cell.row)).and_then(|place| self.row(place)) {
            let custom = row.attribute(None, "customFormat").map(|v| v.trim().to_lowercase());
            let given = row
                .attribute(None, "s")
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
            if let (Some("1" | "true"), Some(given)) = (custom.as_deref(), given) {
                return Ok(number(given));
            }
        }
        let column = i64::from(cell.column);
        let style = self
            .root
            .child_elements()
            .filter(|c| is(c, "cols"))
            .flat_map(|cols| cols.child_elements().filter(|c| is(c, "col")))
            .find(|col| {
                let at = |name| col.attribute(None, name).and_then(py_int);
                matches!((at("min"), at("max")), (Some(min), Some(max)) if min <= column && column <= max)
            })
            .and_then(|col| col.attribute(None, "style"))
            .map_or(0, number);
        Ok(style)
    }

    /// Whether row `row` has a height of its own (`customHeight`).
    pub(crate) fn custom_height(&self, row: u32) -> bool {
        self.row_place(i64::from(row))
            .and_then(|place| self.row(place))
            .is_some_and(|r| matches!(r.attribute(None, "customHeight"), Some("1" | "true")))
    }
}

fn number(text: &str) -> u32 {
    py_int(text).and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}
