//! Owns: one worksheet's structure check (0.1's `_sheet`), streamed from its part's bytes:
//! its rows' and cells' order and references, each cell's shared string and style, the
//! `dimension` against the cells, and its tables' header cells.
//!
//! Must not: hold more than the cell it reads, or name a cell's text in an issue.

use super::{cell_reference, column_number, number, Found};
use crate::address::{format_cell, format_range, Span};
use crate::book::{decode_xstring, SharedStrings};
use crate::items::is_tag;
use crate::read::stream::{item, lead};
use crate::{Area, Cell, MAX_COLUMN, MAX_ROW};
use ooxml_base::pystr::py_space;
use ooxml_xml::{scan, Scan, Token, XmlError};
use std::collections::{HashMap, HashSet};

/// What one sheet's check reads against.
pub(super) struct Context<'a> {
    /// The sheet as an address writes it.
    pub label: &'a str,
    /// Its part.
    pub part: &'a str,
    /// The shared strings as stored (`None`: the workbook has no table).
    pub strings: Option<&'a SharedStrings>,
    /// How many cell formats there are (`None`: no styles part).
    pub styles: Option<usize>,
    /// Its tables' header cells and the column name each must show.
    pub headers: &'a HashMap<(u32, u32), String>,
}

/// What one sheet's check found beside its issues.
pub(super) struct Checked {
    /// The cells holding a formula.
    pub formulas: HashSet<(u32, u32)>,
    /// How many cells use a shared string.
    pub uses: usize,
}

/// A cell as the check reads it.
struct CellRead {
    reference: Option<String>,
    style: Option<String>,
    kind: Option<String>,
    /// Its first `v`, and that one's text.
    value: Option<Option<String>>,
    formula: bool,
    /// Its first `is`'s text.
    inline: Option<String>,
}

/// Where the check is in the sheet.
struct Walk<'a, 'f> {
    context: &'a Context<'a>,
    found: &'f mut Found,
    out: Checked,
    row: u32,
    column: u32,
    /// The cells with a value or formula: top, left, bottom, right.
    extent: (u32, u32, u32, u32),
}

impl Context<'_> {
    /// Check the sheet stored as `bytes`, adding its issues to `found`.
    pub(super) fn check(&self, bytes: &[u8], found: &mut Found) -> Result<Checked, XmlError> {
        let mut walk = Walk {
            context: self,
            found,
            out: Checked {
                formulas: HashSet::new(),
                uses: 0,
            },
            row: 0,
            column: 0,
            extent: (MAX_ROW + MAX_COLUMN, MAX_ROW + MAX_COLUMN, 0, 0),
        };
        let dimension = if bytes.is_empty() {
            None
        } else {
            scan(bytes, &ooxml_xml::Limits::default(), |reader| walk.sheet(reader))?
        };
        walk.dimension(dimension.as_deref());
        Ok(walk.out)
    }
}

impl Walk<'_, '_> {
    /// The root's children: each `dimension` (the last one's `ref` returned) and the cells
    /// of `sheetData`.
    fn sheet(&mut self, reader: &mut Scan<'_>) -> Result<Option<String>, XmlError> {
        let mut dimension = None;
        let mut depth = 0usize;
        while let Some(token) = reader.next()? {
            match token {
                Token::Start(tag) if depth == 1 && is_tag(&tag, "dimension") => {
                    dimension = tag.attribute(None, "ref").map(str::to_owned);
                    reader.skip()?;
                }
                Token::Start(tag) if depth == 1 && is_tag(&tag, "sheetData") => {
                    self.sheet_data(reader)?;
                }
                Token::Start(_) if depth == 1 => reader.skip()?,
                Token::Start(_) => depth += 1,
                Token::End => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        Ok(dimension)
    }

    /// `sheetData`'s rows and the cells outside any (of the row before them), to its end.
    fn sheet_data(&mut self, reader: &mut Scan<'_>) -> Result<(), XmlError> {
        loop {
            match reader.next()? {
                None | Some(Token::End) => return Ok(()),
                Some(Token::Start(tag)) if is_tag(&tag, "row") => {
                    let written = tag.attribute(None, "r").map(str::to_owned);
                    self.row_start(written.as_deref());
                    loop {
                        match reader.next()? {
                            None | Some(Token::End) => break,
                            Some(Token::Start(tag)) if is_tag(&tag, "c") => {
                                let attributes = tag_attributes(&tag);
                                let read = read_cell(reader, attributes)?;
                                self.cell(read);
                            }
                            Some(Token::Start(_)) => reader.skip()?,
                            Some(_) => {}
                        }
                    }
                }
                Some(Token::Start(tag)) if is_tag(&tag, "c") => {
                    let attributes = tag_attributes(&tag);
                    let read = read_cell(reader, attributes)?;
                    self.cell(read);
                }
                Some(Token::Start(_)) => reader.skip()?,
                Some(_) => {}
            }
        }
    }

    /// A row's number (`bad_reference`, `row_order`).
    fn row_start(&mut self, written: Option<&str>) {
        let (label, part) = (self.context.label, self.context.part);
        let next = u64::from(self.row) + 1;
        let number = match written {
            Some(text) => number(Some(text), false),
            None => Some(next),
        };
        let number = match number {
            Some(n) if (1..=u64::from(MAX_ROW)).contains(&n) => {
                if n <= u64::from(self.row) {
                    let rows = Area {
                        first: Cell {
                            row: n as u32,
                            column: 1,
                        },
                        last: Cell {
                            row: n as u32,
                            column: MAX_COLUMN,
                        },
                    };
                    let address = format_range(label, Some(rows), Span::Rows);
                    self.found.add("row_order", address, part, label);
                }
                n
            }
            _ => {
                let address = format!("{label}!{}", written.unwrap_or("None"));
                self.found.add("bad_reference", address, part, label);
                next
            }
        };
        self.row = self.row.max(u32::try_from(number).unwrap_or(u32::MAX));
        self.column = 0;
    }

    /// One cell: its place, shared string, style, header text and extent.
    fn cell(&mut self, cell: CellRead) {
        let (label, part) = (self.context.label, self.context.part);
        let (row, column) = match cell.reference.as_deref() {
            None => (self.row, self.column + 1),
            Some(reference) => self.reference(reference),
        };
        if column <= self.column {
            self.found
                .add("cell_order", format_cell(label, row, column), part, label);
        } else {
            self.column = column;
        }
        if cell.formula {
            self.out.formulas.insert((row, column));
        }
        if let (Some(style), Some(limit)) = (cell.style.as_deref(), self.context.styles) {
            if number(Some(style), true).is_none_or(|i| i >= limit as u64) {
                self.found.add("style", format_cell(label, row, column), part, label);
            }
        }
        let kind = cell.kind.as_deref().unwrap_or("n");
        let header = self.context.headers.get(&(row, column));
        let text = cell.value.as_ref().and_then(|v| v.as_deref());
        if kind == "s" {
            self.out.uses += 1;
            let index = number(text, true);
            let string = match (self.context.strings, index) {
                (Some(strings), Some(i)) => usize::try_from(i).ok().and_then(|i| strings.get(i)),
                _ => None,
            };
            match (string, header) {
                (None, _) => self
                    .found
                    .add("shared_string", format_cell(label, row, column), part, label),
                (Some(text), Some(name)) => self.header(text, name, row, column),
                _ => {}
            }
        } else if let Some(name) = header {
            if kind == "inlineStr" {
                if let Some(inline) = &cell.inline {
                    self.header(inline, name, row, column);
                }
            } else if kind == "str" && cell.value.is_some() {
                self.header(text.unwrap_or_default(), name, row, column);
            }
        }
        if cell.formula || cell.value.is_some() || kind == "inlineStr" {
            let (top, left, bottom, right) = &mut self.extent;
            *top = (*top).min(row);
            *left = (*left).min(column);
            *bottom = (*bottom).max(row);
            *right = (*right).max(column);
        }
    }

    /// A cell's place from its reference (`bad_reference`, `cell_row`).
    fn reference(&mut self, reference: &str) -> (u32, u32) {
        let (label, part) = (self.context.label, self.context.part);
        let fallback = (self.row, self.column + 1);
        let place = cell_reference(reference)
            .map(|(letters, row)| (column_number(letters), row))
            .filter(|(column, row)| (1..=MAX_COLUMN).contains(column) && (1..=MAX_ROW).contains(row));
        let Some((column, row)) = place else {
            self.found
                .add("bad_reference", format_cell(label, fallback.0, fallback.1), part, label);
            return fallback;
        };
        if row != self.row {
            self.found.add("cell_row", format_cell(label, row, column), part, label);
        }
        (self.row, column)
    }

    fn header(&mut self, text: &str, name: &str, row: u32, column: u32) {
        if text != name {
            let (label, part) = (self.context.label, self.context.part);
            self.found
                .add("table_header", format_cell(label, row, column), part, label);
        }
    }

    /// `dimension`: one that is no range, or does not hold every cell with a value or formula.
    fn dimension(&mut self, written: Option<&str>) {
        let (top, left, bottom, right) = self.extent;
        if written.is_none() && bottom == 0 {
            return;
        }
        let area = written.and_then(range);
        let wrong = match (written, area) {
            (Some(_), None) => true,
            _ => bottom > 0 && area.is_none_or(|(t, l, b, r)| !(t <= top && l <= left && b >= bottom && r >= right)),
        };
        if wrong {
            let (label, part) = (self.context.label, self.context.part);
            self.found
                .add("dimension", format_range(label, None, Span::Sheet), part, label);
        }
    }
}

/// A start tag's `r`, `s` and `t`.
fn tag_attributes(tag: &ooxml_xml::Tag<'_>) -> [Option<String>; 3] {
    ["r", "s", "t"].map(|n| tag.attribute(None, n).map(str::to_owned))
}

/// A cell's children, read to its end: its first `v` and `is`, whether it has an `f`.
fn read_cell(reader: &mut Scan<'_>, attributes: [Option<String>; 3]) -> Result<CellRead, XmlError> {
    let [reference, style, kind] = attributes;
    let mut cell = CellRead {
        reference,
        style,
        kind,
        value: None,
        formula: false,
        inline: None,
    };
    loop {
        match reader.next()? {
            None | Some(Token::End) => return Ok(cell),
            Some(Token::Start(tag)) if cell.value.is_none() && is_tag(&tag, "v") => {
                let mut text = String::new();
                cell.value = Some(lead(reader, &mut text)?.then_some(text));
            }
            Some(Token::Start(tag)) if cell.inline.is_none() && is_tag(&tag, "is") => {
                let mut text = String::new();
                item(reader, &mut text)?;
                cell.inline = Some(decode_xstring(&text));
            }
            Some(Token::Start(tag)) => {
                cell.formula |= is_tag(&tag, "f");
                reader.skip()?;
            }
            Some(_) => {}
        }
    }
}

/// A range as 0.1's `_RANGE` reads one (spaces around it aside): its top, left, bottom
/// and right, whichever corner each is written at.
fn range(text: &str) -> Option<(u32, u32, u32, u32)> {
    let text = text.trim_matches(py_space);
    let (first, last) = match text.split_once(':') {
        Some((a, b)) => (a, Some(b)),
        None => (text, None),
    };
    let corner = |t: &str| {
        if t.ends_with('\n') {
            return None;
        }
        cell_reference(t).map(|(letters, row)| (row, column_number(letters)))
    };
    let first = corner(first)?;
    let last = match last {
        Some(t) => corner(t)?,
        None => first,
    };
    Some((
        first.0.min(last.0),
        first.1.min(last.1),
        first.0.max(last.0),
        first.1.max(last.1),
    ))
}
