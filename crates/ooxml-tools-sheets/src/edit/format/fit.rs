//! Owns: column widths fitted to their cells, as Excel's AutoFit fits them (xlsx-agent
//! 0.1.43's `edit/fit.py`; the model is `ooxml_sheets::widths`): each cell read as it is
//! stored (its value, or a formula's cached one), shown as Excel shows it (text as it is; a
//! number through its format, [`fit_text`]), and measured in its own font as the cell formats
//! are now (a format in the same call included). What is not measured is listed by reason
//! and leaves the width to the cells that are; a cell in a font whose widths are not known
//! refuses the fit (`unmeasured_font`).
//!
//! Decision xlsx-fit-no-cache-listed-2026-12-09 (main's D1): a formula without a cached value
//! is listed as `no_cache` (0.1 meant to; its check came after blanks were passed over, so
//! such a cell was never listed).
//!
//! Must not: guess a width it does not measure.

use super::{internal, label, Problems, Target};
use crate::edit::Head;
use ooxml_sheets::address::format_cell;
use ooxml_sheets::book::BuiltinFormats;
use ooxml_sheets::book::Styles;
use ooxml_sheets::widths::{
    fit_padding, fit_text, fitted_width, measurable, number_pixels, text_pixels, MEASURED_FONTS,
};
use ooxml_sheets::write::CellLook;
use ooxml_sheets::{Cell, Value as CellData, WorkbookWriter};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::hash_map::Entry;
use std::collections::HashMap;

/// The most cells one fit reads.
const MAX_FIT_CELLS: usize = 2_000_000;
/// The most cells listed for each reason a cell is skipped.
const MAX_SKIPPED: usize = 20;

/// What a fit found: each column's width by sheet part and column number, and the cells
/// skipped by reason.
#[derive(Default)]
pub(super) struct Fitted {
    pub(super) widths: HashMap<(String, u32), f64>,
    pub(super) skipped: Map<String, Value>,
}

/// The cells a fit skipped, by reason in the order met, at most [`MAX_SKIPPED`] each.
#[derive(Default)]
struct Skipped(Vec<(&'static str, Vec<Value>)>);

impl Skipped {
    fn add(&mut self, reason: &'static str, address: &str) {
        let listed = match self.0.iter_mut().find(|(r, _)| *r == reason) {
            Some((_, listed)) => listed,
            None => {
                self.0.push((reason, Vec::new()));
                match self.0.last_mut() {
                    Some((_, listed)) => listed,
                    None => return,
                }
            }
        };
        if listed.len() < MAX_SKIPPED {
            listed.push(Value::from(address));
        }
    }
}

/// What one cell gives a fit.
enum Measured {
    /// Nothing: a blank.
    Nothing,
    /// Skipped, for this reason.
    Skipped(&'static str),
    /// In a font whose widths are not known.
    Unmeasured(String),
    /// Its column's width at least this.
    Width(f64),
}

/// What one sheet's fit reads: its cells' formats as they are now, its merges.
struct Reading<'r> {
    head: &'r Head<'r>,
    formats: Styles,
    looks: HashMap<u32, CellLook>,
    digit: u32,
}

/// Each column's fitted width over the cells the targets cover (0.1's `fit_columns`).
pub(super) fn fit_columns(
    head: &Head<'_>,
    writer: &mut WorkbookWriter,
    found: &[Target<'_>],
    digit: u32,
    problems: &mut Problems,
) -> Result<Fitted, ToolError> {
    let builtins = BuiltinFormats::for_locale(&head.settings.locale);
    let mut reading = Reading {
        head,
        formats: writer.number_formats(builtins).map_err(internal)?,
        looks: HashMap::new(),
        digit,
    };
    let mut fitted = Fitted::default();
    let mut skipped = Skipped::default();
    let mut unmeasured: Vec<(String, Vec<String>)> = Vec::new();
    let mut read = 0usize;
    for item in found {
        let label = label(item.sheet);
        let merges = head
            .sources
            .facts(head.book, item.sheet, head.settings)
            .map_err(|e| ToolError::internal(e.message, super::WHERE))?
            .merges
            .clone();
        let part = item.sheet.part.clone().unwrap_or_default();
        for cell in writer.cells_in(item.sheet.stored_name(), item.area).map_err(internal)? {
            read += 1;
            if read > MAX_FIT_CELLS {
                problems.add(
                    "too_many_cells",
                    &item.text,
                    "more than 2,000,000 cells to fit; fit fewer columns at a time",
                );
                return Ok(Fitted::default());
            }
            let address = format_cell(&label, cell.row, cell.column);
            let merged = merges.iter().any(|m| m.first != m.last && m.contains(cell));
            match reading.measure(writer, item, cell, merged)? {
                Measured::Nothing => {}
                Measured::Skipped(reason) => skipped.add(reason, &address),
                Measured::Unmeasured(name) => match unmeasured.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, cells)) => cells.push(address),
                    None => unmeasured.push((name, vec![address])),
                },
                Measured::Width(width) => {
                    let entry = fitted.widths.entry((part.clone(), cell.column)).or_insert(0.0);
                    *entry = entry.max(width);
                }
            }
        }
    }
    for (name, cells) in unmeasured {
        problems.add(
            "unmeasured_font",
            cells.first().map_or("target", String::as_str),
            format!(
                "{} cell(s) in {name}, whose widths are not measured; fonts that are: {MEASURED_FONTS}. Give these \
                 columns a width instead",
                cells.len()
            ),
        );
    }
    fitted.skipped = skipped
        .0
        .into_iter()
        .map(|(reason, cells)| (reason.to_owned(), Value::Array(cells)))
        .collect();
    Ok(fitted)
}

impl Reading<'_> {
    /// What `cell` of `item`'s sheet gives the fit (`merged`: inside a merged area).
    fn measure(
        &mut self,
        writer: &mut WorkbookWriter,
        item: &Target<'_>,
        cell: Cell,
        merged: bool,
    ) -> Result<Measured, ToolError> {
        let name = item.sheet.stored_name();
        let content = writer.content(name, cell).map_err(internal)?;
        if content.kind == "blank" {
            // decision xlsx-fit-no-cache-listed-2026-12-09
            return Ok(if content.formula.is_some() {
                Measured::Skipped("no_cache")
            } else {
                Measured::Nothing
            });
        }
        if merged {
            return Ok(Measured::Skipped("merged"));
        }
        let style = writer.style(name, cell, false).map_err(internal)?;
        let look = match self.looks.entry(style) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(slot) => slot.insert(writer.cell_look(style).map_err(internal)?),
        };
        if !look.plain {
            return Ok(Measured::Skipped("wrapped"));
        }
        let face = &look.face;
        if !measurable(self.head.office, &face.name) {
            return Ok(Measured::Unmeasured(face.name.clone()));
        }
        let digit = self.digit;
        let pixels = match (content.kind, &content.value) {
            ("text", Some(CellData::Text(text))) => {
                if text.contains(['\n', '\r']) {
                    return Ok(Measured::Skipped("line_break"));
                }
                text_pixels(self.head.office, face, text, digit)
            }
            ("number", Some(CellData::Number(number) | CellData::Integer(number))) => {
                let code = self.formats.format(i64::from(style)).code;
                let Some(shown) = fit_text(*number, code.as_deref(), &self.head.settings.locale) else {
                    return Ok(Measured::Skipped("not_measured"));
                };
                number_pixels(self.head.office, face, &shown, digit)
            }
            _ => return Ok(Measured::Skipped("not_measured")),
        };
        Ok(Measured::Width(fitted_width(
            pixels,
            digit,
            fit_padding(self.head.office, face),
        )))
    }
}
