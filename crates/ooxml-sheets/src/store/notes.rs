//! Owns: what a pass over a sheet's rows that does not read its facts notes of its cells
//! ([`CellNotes`], cell by cell, into [`CellFacts`]): what a whole pass's facts give of the
//! cells ([`crate::cells::SheetFacts`]'s array blocks, used range and missing strings), found
//! as that pass finds them ([`super::facts`]'s reading of a cell, `cells::whole`'s noting): a
//! `c`'s last `v` and its `t`, whether it has an `is`, its last `f` directly in it (an
//! `array` one's block its `ref`, or the cell where it has none), the cell placed by 0.1's
//! rule ([`super::block::placed_in`]), off the grid left out.
//!
//! Both row passes note through it: the token pass hands it each token ([`CellNotes::token`],
//! as `facts` reads them), the plain pass ([`super::quick`]) the same steps from the bytes.
//! The shared strings are not read: a shared-string cell is noted by the index it names, and
//! the facts are told once the table is known ([`CellFacts::sheet_facts`]).
//!
//! Must not: note anything else of a cell, keep a cell, or read the shared strings.

use super::block::{placed_in, FormulaKind, Kind};
use crate::cells::{area_of, holding, Holding, SheetFacts};
use crate::items::{is_main, is_tag};
use crate::{Area, Cell};
use ooxml_xml::{Element, Token};

/// What a row pass found of a sheet's cells, apart from the shared strings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CellFacts {
    /// The blocks its array formulas fill, in reading order.
    pub(crate) arrays: std::sync::Arc<[Area]>,
    /// The smallest area holding every cell with a formula or a value whatever the table.
    held: Option<Area>,
    /// The smallest area holding every shared-string cell without a formula whose `v` names
    /// an index: each holds a value where the table has its item.
    shared: Option<Area>,
    /// The largest index a shared-string cell names.
    most: Option<usize>,
    /// A shared-string cell names no index (a missing string whatever the table).
    unnamed: bool,
}

impl CellFacts {
    /// The facts a whole pass finds of the sheet whose root, without `sheetData`'s rows, is
    /// `root`, the shared strings holding `strings` items; `None` where only a whole pass can
    /// tell: a cell names an item past the table's end (whether it counts in the used range),
    /// or the root has another `sheetData` (whose rows a whole pass reads too).
    pub(crate) fn sheet_facts(&self, root: &Element, strings: usize) -> Option<SheetFacts> {
        if self.most.is_some_and(|most| most >= strings)
            || root.child_elements().filter(|e| is_main(e, "sheetData")).count() > 1
        {
            return None;
        }
        Some(SheetFacts {
            used: match (self.held, self.shared) {
                (Some(a), Some(b)) => Some(grown(grown(a, b.first), b.last)),
                (a, b) => a.or(b),
            },
            arrays: self.arrays.to_vec(),
            strings_missing: self.unnamed,
            ..SheetFacts::outline(root)
        })
    }
}

/// `area` grown to hold `cell`.
fn grown(area: Area, cell: Cell) -> Area {
    Area {
        first: Cell {
            row: area.first.row.min(cell.row),
            column: area.first.column.min(cell.column),
        },
        last: Cell {
            row: area.last.row.max(cell.row),
            column: area.last.column.max(cell.column),
        },
    }
}

/// `area` (where there is one) grown to hold `cell`.
fn grow(area: &mut Option<Area>, cell: Cell) {
    *area = Some(match *area {
        None => Area {
            first: cell,
            last: cell,
        },
        Some(area) => grown(area, cell),
    });
}

/// The facts noted so far, and the cell being read (its texts in buffers reused from cell to
/// cell).
#[derive(Debug, Default)]
pub(crate) struct CellNotes {
    found: CellFacts,
    arrays: Vec<Area>,
    /// The row being read, as 0.1 numbers it.
    row: u32,
    /// The column 0.1 gave the row's cell read last.
    before: u32,
    /// Whether the row's child open is a `c`.
    in_cell: bool,
    reference: String,
    has_reference: bool,
    kind: String,
    has_kind: bool,
    v: String,
    has_v: bool,
    /// Whether the `v` being read still takes text: up to its first token that is not text.
    taking: bool,
    is: bool,
    formula: Option<FormulaKind>,
    formula_ref: String,
    has_formula_ref: bool,
}

impl CellNotes {
    /// A row numbered `number` (0.1's) starts.
    pub(crate) fn row(&mut self, number: u32) {
        self.row = number;
        self.before = 0;
    }

    /// A row's token, met with `open` elements open inside the row (its children's starts at
    /// 0), as `facts` reads a row's tokens.
    pub(crate) fn token(&mut self, token: &Token<'_>, open: usize) {
        match (token, open) {
            (Token::Start(tag), 0) => {
                if is_tag(tag, "c") {
                    self.cell(tag.attribute(None, "r"), tag.attribute(None, "t"));
                } else {
                    self.other_child();
                }
            }
            (Token::Start(tag), 1) if is_tag(tag, "v") => self.value(),
            (Token::Start(tag), 1) if is_tag(tag, "f") => {
                self.formula(tag.attribute(None, "t"), tag.attribute(None, "ref"));
            }
            (Token::Start(tag), 1) if is_tag(tag, "is") => self.inline(),
            (Token::Text(run), 2) if self.taking => self.v.push_str(run),
            (Token::End, 1) if self.in_cell => self.cell_end(),
            _ => self.taking = false,
        }
    }

    /// A cell starts (a `c` directly in the row), its `r` `reference` and its `t` `kind`.
    pub(crate) fn cell(&mut self, reference: Option<&str>, kind: Option<&str>) {
        self.in_cell = true;
        put(&mut self.reference, &mut self.has_reference, reference);
        put(&mut self.kind, &mut self.has_kind, kind);
        (self.has_v, self.is, self.formula, self.taking) = (false, false, None, false);
        self.has_formula_ref = false;
    }

    /// A child of the row other than a `c` starts.
    pub(crate) fn other_child(&mut self) {
        self.in_cell = false;
        self.taking = false;
    }

    /// A `v` directly in the cell starts: its text, up to its first token that is not text, is
    /// its value's.
    pub(crate) fn value(&mut self) {
        self.v.clear();
        self.has_v = true;
        self.taking = true;
    }

    /// Whether the `v` being read takes text now (where the caller reads it into
    /// [`CellNotes::value_text`]).
    pub(crate) fn taking(&self) -> bool {
        self.taking
    }

    /// The buffer the `v` being read takes its text into.
    pub(crate) fn value_text(&mut self) -> &mut String {
        &mut self.v
    }

    /// An `f` directly in the cell starts, its `t` `kind` and its `ref` `reference`.
    pub(crate) fn formula(&mut self, kind: Option<&str>, reference: Option<&str>) {
        self.formula = Some(FormulaKind::of(kind));
        put(&mut self.formula_ref, &mut self.has_formula_ref, reference);
    }

    /// An `is` directly in the cell starts.
    pub(crate) fn inline(&mut self) {
        self.is = true;
    }

    /// Anything else met in the row: the `v` being read takes no more text.
    pub(crate) fn other(&mut self) {
        self.taking = false;
    }

    /// The cell ends.
    pub(crate) fn cell_end(&mut self) {
        self.in_cell = false;
        self.taking = false;
        let reference = self
            .has_reference
            .then_some(self.reference.as_str())
            .filter(|r| !r.is_empty());
        let (row, column, off_grid) = placed_in(reference, self.row, self.before);
        let column = u32::try_from(column).unwrap_or(u32::MAX);
        self.before = column;
        if off_grid {
            return;
        }
        let row = u32::try_from(row).unwrap_or(u32::MAX);
        let cell = Cell { row, column };
        if self.formula.is_some_and(FormulaKind::fills) {
            let written = match self.has_formula_ref.then_some(self.formula_ref.as_str()) {
                Some(given) if !given.is_empty() => given.to_owned(),
                _ => crate::address::column_letters(column).unwrap_or_default() + &row.to_string(),
            };
            if let Some(block) = area_of(&written) {
                self.arrays.push(block);
            }
        }
        let kind = Kind::of(self.has_kind.then_some(self.kind.as_str()).filter(|t| !t.is_empty()));
        // an inline string's value is its `is`, as the store reads it
        let is = kind == Kind::Inline && self.is;
        let v = (self.has_v && !is).then_some(self.v.as_str());
        let formula = self.formula.is_some();
        match holding(kind, v, is) {
            Holding::Shared(None) => {
                self.found.unnamed = true;
                if formula {
                    grow(&mut self.found.held, cell);
                }
            }
            Holding::Shared(Some(index)) => {
                self.found.most = Some(self.found.most.map_or(index, |most| most.max(index)));
                grow(
                    if formula {
                        &mut self.found.held
                    } else {
                        &mut self.found.shared
                    },
                    cell,
                );
            }
            Holding::Value(holds) => {
                if holds || formula {
                    grow(&mut self.found.held, cell);
                }
            }
        }
    }

    /// What was noted.
    pub(crate) fn facts(self) -> CellFacts {
        CellFacts {
            arrays: self.arrays.into(),
            ..self.found
        }
    }
}

/// `text` into `buffer`, and whether there is one.
fn put(buffer: &mut String, set: &mut bool, text: Option<&str>) {
    buffer.clear();
    *set = text.is_some();
    if let Some(text) = text {
        buffer.push_str(text);
    }
}
