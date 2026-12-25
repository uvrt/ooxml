//! Owns: a block of a sheet's rows decoded into untyped cells ([`RowBlock`], [`RawCell`]),
//! read on from the index's mark ([`decode`]): each `c` of each row (SpreadsheetML's,
//! transitional or strict) with its place, kind, style, the text its value is read from and
//! its formula; and where ooxml-edit reads a cell otherwise than 0.1 (the first transitional
//! `v` or `is` rather than the last of either namespace, its own reading of an inline
//! string), what ooxml-edit reads, beside it.
//!
//! Must not: type a value (that is `cells`' and the chart reader's).

use super::columns::{Columns, Run, CELLS};
use super::traits::Traits;
use super::RowView;
use crate::address::names::{cell_parts, column_number, number};
use crate::address::{MAX_COLUMN, MAX_ROW};
use crate::items::is_tag;
use crate::read::stream::lead;
use crate::store::RowEntry;
use crate::SML_NS;
use ooxml_base::pystr::py_int;
use ooxml_xml::{Scan, Tag, Token, XmlError};
use std::sync::OnceLock;

/// A cell's kind, from its `t` (no `t`, an empty one or one 0.1 does not name: a number).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `n`, or no kind named.
    Number,
    /// `s`: a shared string's index.
    Shared,
    /// `str`: a formula's text.
    Str,
    /// `inlineStr`.
    Inline,
    /// `b`.
    Bool,
    /// `e`.
    Error,
    /// `d`: an ISO 8601 date.
    Date,
}

impl Kind {
    /// The kind a `c`'s `t` names.
    pub(super) fn of(t: Option<&str>) -> Kind {
        match t {
            Some("s") => Kind::Shared,
            Some("str") => Kind::Str,
            Some("inlineStr") => Kind::Inline,
            Some("b") => Kind::Bool,
            Some("e") => Kind::Error,
            Some("d") => Kind::Date,
            _ => Kind::Number,
        }
    }
}

/// A formula's kind, from its `t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormulaKind {
    /// A normal formula (no `t`, or one other than these).
    Normal,
    /// `shared`.
    Shared,
    /// `array`.
    Array,
    /// `dataTable`.
    DataTable,
}

impl FormulaKind {
    /// Whether a formula of it fills a block of cells, written as a whole.
    pub(crate) fn fills(self) -> bool {
        matches!(self, FormulaKind::Array | FormulaKind::DataTable)
    }

    /// The kind an `f`'s `t` names.
    pub(super) fn of(t: Option<&str>) -> FormulaKind {
        match t {
            Some("shared") => FormulaKind::Shared,
            Some("array") => FormulaKind::Array,
            Some("dataTable") => FormulaKind::DataTable,
            _ => FormulaKind::Normal,
        }
    }
}

/// A data table's `r1`, `r2`, `dt2D`, `dtr`, `del1` and `del2` ([`FormulaRef::table`]).
pub(crate) const TABLE_ATTRIBUTES: [&str; 6] = ["r1", "r2", "dt2D", "dtr", "del1", "del2"];
/// Between a data table's attributes as kept: no XML text holds it.
const TABLE_SEPARATOR: char = '\u{0}';
/// A data table's attribute not given, as kept: no XML text holds it.
const TABLE_ABSENT: &str = "\u{1}";

/// A text kept in a block's formula texts: its start and length; `NONE` for none.
#[derive(Debug, Clone, Copy)]
struct Slot {
    at: u32,
    len: u32,
}

impl Slot {
    const NONE: Slot = Slot { at: u32::MAX, len: 0 };

    fn keep(texts: &mut String, text: Option<&str>) -> Slot {
        match text {
            None => Slot::NONE,
            Some(text) => {
                let at = u32::try_from(texts.len()).unwrap_or(u32::MAX - 1);
                texts.push_str(text);
                Slot {
                    at,
                    len: u32::try_from(text.len()).unwrap_or(0),
                }
            }
        }
    }

    fn get(self, texts: &str) -> Option<&str> {
        if self.at == u32::MAX {
            return None;
        }
        let at = self.at as usize;
        texts.get(at..at + self.len as usize)
    }
}

/// A cell's last `f` (0.1 reads the last): its kind, `si`, `ref`, a data table's attributes
/// and text (when not empty).
#[derive(Debug, Clone, Copy)]
struct RawFormula {
    /// Its `ca`: Excel calculates it whenever it opens the workbook.
    marked: bool,
    kind: FormulaKind,
    group: Slot,
    reference: Slot,
    table: Slot,
    text: Slot,
}

/// The mark takes no room: a million formulas are as large as without it.
const _: () = assert!(size_of::<RawFormula>() == 36);

/// A cell, untyped: about 20 bytes, its texts in its block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RawCell {
    /// Its column as 0.1 places it (past the grid kept as read).
    column: u32,
    /// Where the text its value is read from starts in the block's texts; it ends where the
    /// next cell's starts.
    text: u32,
    /// Its `s`, read as 0.1 reads it (when it fits; else [`Extra::style`]).
    style: u32,
    /// Its formula, in the block's formulas; `u32::MAX` for none.
    formula: u32,
    kind: Kind,
    flags: u8,
}

/// The value's text is its last `v`'s.
const FROM_V: u8 = 1;
/// The value's text is its last `is`'s (an inline string).
const FROM_IS: u8 = 2;
/// No `r` (or an empty one).
const NO_REF: u8 = 4;
/// Off the grid, as 0.1 places it: 0.1 leaves it out.
const OFF_GRID: u8 = 8;
/// Not a transitional `c`: ooxml-edit does not see it.
const EDIT_HIDDEN: u8 = 16;
/// The block's extras hold more of it.
const EXTRA: u8 = 32;

/// What a cell holds beyond the compact form, rarely: kept beside the block's cells.
#[derive(Debug, Clone, Default)]
struct Extra {
    /// Its row as 0.1 places it, when not its own row's number.
    row: Option<u64>,
    /// Its `r` as written, when not `A1` in its plainest form.
    reference: Option<Box<str>>,
    /// Its `s` read as 0.1 reads it, when it does not fit the compact form.
    style: Option<i64>,
    /// What ooxml-edit reads as its value text, when not what the compact form gives it.
    edit: Option<Option<Box<str>>>,
    /// An inline string's rich runs, when its `is` has any (see [`InlineRun`]).
    runs: Option<Box<[InlineRun]>>,
}

/// A rich inline string's run as ooxml-edit's `rich_runs` reads it: its `t`s' text, escapes
/// not decoded, and its marks ([`RUN_BOLD`], [`RUN_ITALIC`], [`RUN_STRIKE`]).
pub(crate) type InlineRun = (Box<str>, u8);
/// A run's `rPr` `b`.
pub(crate) const RUN_BOLD: u8 = 1;
/// A run's `rPr` `i`.
pub(crate) const RUN_ITALIC: u8 = 2;
/// A run's `rPr` `strike`.
pub(crate) const RUN_STRIKE: u8 = 4;

/// A block of rows, decoded.
#[derive(Debug, Default)]
pub(crate) struct RowBlock {
    /// Its rows' entries.
    entries: Vec<RowEntry>,
    cells: Vec<RawCell>,
    /// Each row's first cell, and the cells' end.
    cuts: Vec<u32>,
    /// The cells' value texts.
    text: String,
    formulas: Vec<RawFormula>,
    formula_text: String,
    /// The cells holding more than the compact form, in order.
    extras: Vec<(u32, Extra)>,
    /// Which columns its cells are in, once a search asked.
    columns: OnceLock<Columns>,
    /// What its cells are, once a calculation asked.
    traits: OnceLock<Traits>,
}

impl RowBlock {
    /// The block's `k`th row, if it has one, where its first is the row at `before` of its part.
    pub(super) fn row(&self, before: usize, k: usize) -> Option<RowView<'_>> {
        let entry = self.entries.get(k)?;
        let first = self.cuts.get(k).copied().unwrap_or(0);
        let end = self.cuts.get(k + 1).copied().unwrap_or(first);
        Some(RowView {
            index: before + k,
            entry,
            block: self,
            cells: (first, end),
        })
    }

    /// The cell at `at`.
    pub(crate) fn cell(&self, at: u32) -> CellRef<'_> {
        CellRef { block: self, at }
    }

    fn raw(&self, at: u32) -> RawCell {
        self.cells.get(at as usize).copied().unwrap_or(RawCell {
            column: 0,
            text: 0,
            style: 0,
            formula: u32::MAX,
            kind: Kind::Number,
            flags: OFF_GRID | EDIT_HIDDEN,
        })
    }

    fn extra(&self, at: u32) -> Option<&Extra> {
        let found = self.extras.binary_search_by_key(&at, |(i, _)| *i).ok()?;
        self.extras.get(found).map(|(_, extra)| extra)
    }

    /// How many cells it holds.
    pub(crate) fn cells(&self) -> usize {
        self.cells.len()
    }

    /// Its first cell at `row` and `column` or after them, by its place (how many cells it holds
    /// where there is none), its rows and each one's cells in order.
    pub(crate) fn first_from(&self, row: u32, column: u32) -> u32 {
        let k = self.entries.partition_point(|e| e.number() < row);
        let cut = |k: usize| self.cuts.get(k).copied().unwrap_or(0);
        let (first, end) = (cut(k), cut((k + 1).min(self.rows())));
        let within = self.entries.get(k).is_some_and(|e| e.number() == row);
        let cells = self.cells.get(first as usize..end as usize).filter(|_| within);
        let before = cells.map_or(0, |cells| cells.partition_point(|c| c.column < column));
        first + u32::try_from(before).unwrap_or(0)
    }

    /// The row the cell at `at` is in.
    pub(crate) fn row_of(&self, at: u32) -> Option<&RowEntry> {
        let next = self.cuts.partition_point(|cut| *cut <= at);
        self.entries.get(next.checked_sub(1)?)
    }

    /// Its first cell at `from` or after it in one of `columns`.
    pub(crate) fn next_in(&self, from: u32, columns: (u32, u32)) -> Option<u32> {
        let is_in = |cell: &RawCell| (columns.0..=columns.1).contains(&cell.column);
        let within = |from: usize, to: usize| {
            let cells = self.cells.get(from..to.min(self.cells.len()))?;
            cells.iter().position(is_in).map(|at| from + at)
        };
        let (from, set) = (from as usize, from as usize / CELLS + 1);
        let found = within(from, set * CELLS).or_else(|| {
            let set = self.columns().next(set, narrow(columns))?;
            within(set * CELLS, (set + 1) * CELLS)
        });
        u32::try_from(found?).ok()
    }

    /// What its cells are, together.
    pub(crate) fn traits(&self) -> &Traits {
        self.traits.get_or_init(|| Traits::of(self))
    }

    /// Which columns its cells are in.
    pub(crate) fn columns(&self) -> &Columns {
        self.columns
            .get_or_init(|| Columns::of_cells(&mut self.cells.iter().map(|c| c.column)))
    }

    /// How many formulas it holds ([`CellRef::formula_at`]).
    pub(crate) fn formulas(&self) -> usize {
        self.formulas.len()
    }

    /// The bytes it holds: its cells, texts, formulas and extras.
    pub(crate) fn bytes(&self) -> usize {
        self.cells.capacity() * std::mem::size_of::<RawCell>()
            + self.cuts.capacity() * 4
            + self.entries.capacity() * std::mem::size_of::<RowEntry>()
            + self.text.capacity()
            + self.formulas.capacity() * std::mem::size_of::<RawFormula>()
            + self.formula_text.capacity()
            + self.extras.capacity() * std::mem::size_of::<(u32, Extra)>()
            + self.columns.get().map_or(0, Columns::bytes)
            + self.traits.get().map_or(0, Traits::bytes)
    }
}

/// Columns of the grid as [`Columns`] takes them.
pub(crate) fn narrow((first, last): (u32, u32)) -> Run {
    let column = |c: u32| u16::try_from(c).unwrap_or(u16::MAX);
    (column(first), column(last))
}

/// How ooxml-edit finds a cell's column: the one after the one before, the column its `r`
/// names, or its `r` read as a cell (which may fail).
pub(crate) enum EditRef<'b> {
    Next,
    Column(u32),
    Text(&'b str),
}

/// A cell of a block.
#[derive(Clone, Copy)]
pub(crate) struct CellRef<'b> {
    block: &'b RowBlock,
    at: u32,
}

impl<'b> CellRef<'b> {
    fn raw(&self) -> RawCell {
        self.block.raw(self.at)
    }

    fn extra(&self) -> Option<&'b Extra> {
        (self.raw().flags & EXTRA != 0)
            .then(|| self.block.extra(self.at))
            .flatten()
    }

    /// Its place in its block.
    pub(crate) fn at(&self) -> u32 {
        self.at
    }

    /// Its column as 0.1 places it.
    pub(crate) fn column(&self) -> u32 {
        self.raw().column
    }

    /// Its row as 0.1 places it, in the row `entry`.
    pub(crate) fn row(&self, entry: &RowEntry) -> u32 {
        match self.extra().and_then(|e| e.row) {
            Some(row) => u32::try_from(row).unwrap_or(u32::MAX),
            None => entry.number(),
        }
    }

    /// Whether 0.1 places it off the grid (and leaves it out).
    pub(crate) fn off_grid(&self) -> bool {
        self.raw().flags & OFF_GRID != 0
    }

    /// Its kind.
    pub(crate) fn kind(&self) -> Kind {
        self.raw().kind
    }

    /// Its `s` as 0.1 reads it (`0` for none, or one that is not a number).
    pub(crate) fn style(&self) -> i64 {
        match self.extra().and_then(|e| e.style) {
            Some(style) => style,
            None => i64::from(self.raw().style),
        }
    }

    fn value(&self) -> &'b str {
        let start = self.raw().text as usize;
        let end = match self.block.cells.get(self.at as usize + 1) {
            Some(next) => next.text as usize,
            None => self.block.text.len(),
        };
        self.block.text.get(start..end).unwrap_or_default()
    }

    /// Its last `v`'s text (empty when it has none), when its value is read from it.
    pub(crate) fn v(&self) -> Option<&'b str> {
        (self.raw().flags & FROM_V != 0).then(|| self.value())
    }

    /// Its last `is`'s text, escapes not decoded, for an inline string that has one.
    pub(crate) fn is(&self) -> Option<&'b str> {
        (self.raw().flags & FROM_IS != 0).then(|| self.value())
    }

    /// Its last `is`'s rich runs, for an inline string whose `is` has a run (any namespace's
    /// `r`, as ooxml-edit's `rich_runs` reads them).
    pub(crate) fn is_runs(&self) -> Option<&'b [InlineRun]> {
        self.extra().and_then(|e| e.runs.as_deref())
    }

    /// Its last `f`.
    pub(crate) fn formula(&self) -> Option<FormulaRef<'b>> {
        let raw = self.block.formulas.get(self.raw().formula as usize)?;
        Some(FormulaRef {
            texts: &self.block.formula_text,
            raw: *raw,
        })
    }

    /// Its formula's place among its block's.
    pub(crate) fn formula_at(&self) -> Option<u32> {
        let at = self.raw().formula;
        (at != u32::MAX).then_some(at)
    }

    /// Whether ooxml-edit does not see it (it is not a transitional `c`).
    pub(crate) fn edit_hidden(&self) -> bool {
        self.raw().flags & EDIT_HIDDEN != 0
    }

    /// How ooxml-edit finds its column.
    pub(crate) fn edit_ref(&self) -> EditRef<'b> {
        if let Some(text) = self.extra().and_then(|e| e.reference.as_deref()) {
            return EditRef::Text(text);
        }
        if self.raw().flags & NO_REF != 0 {
            EditRef::Next
        } else {
            EditRef::Column(self.raw().column)
        }
    }

    /// The text ooxml-edit reads its value from: for an inline string its first
    /// transitional `is`'s text as ooxml-edit reads it, otherwise its first transitional `v`'s
    /// text when not empty.
    pub(crate) fn edit_value(&self) -> Option<&'b str> {
        if let Some(edit) = self.extra().and_then(|e| e.edit.as_ref()) {
            return edit.as_deref();
        }
        if self.kind() == Kind::Inline {
            self.is()
        } else {
            self.v().filter(|v| !v.is_empty())
        }
    }
}

/// A cell's last `f`.
#[derive(Clone, Copy)]
pub(crate) struct FormulaRef<'b> {
    texts: &'b str,
    raw: RawFormula,
}

impl<'b> FormulaRef<'b> {
    /// Its kind, from its `t`.
    pub(crate) fn kind(&self) -> FormulaKind {
        self.raw.kind
    }

    /// Whether Excel marked it as one it calculates on open (its `ca`).
    pub(crate) fn marked(&self) -> bool {
        self.raw.marked
    }

    /// Its `si`.
    pub(crate) fn group(&self) -> Option<&'b str> {
        self.raw.group.get(self.texts)
    }

    /// Its `ref`.
    pub(crate) fn reference(&self) -> Option<&'b str> {
        self.raw.reference.get(self.texts)
    }

    /// Its text, when not empty.
    pub(crate) fn text(&self) -> Option<&'b str> {
        self.raw.text.get(self.texts)
    }

    /// A data table's attributes, in [`TABLE_ATTRIBUTES`] order (`None`: not given); empty
    /// for another kind.
    pub(crate) fn table(&self) -> Vec<Option<&'b str>> {
        self.raw.table.get(self.texts).map_or_else(Vec::new, |kept| {
            kept.split(TABLE_SEPARATOR)
                .map(|value| (value != TABLE_ABSENT).then_some(value))
                .collect()
        })
    }
}

/// What a block held before a row was read into it: kept to take the row back out when its
/// reading fails.
struct Before {
    cells: usize,
    text: usize,
    formulas: usize,
    formula_text: usize,
    extras: usize,
}

impl RowBlock {
    /// An empty block to hold `rows` rows, its buffers
    /// sized as `like` (the block before it) would need for that many rows.
    pub(super) fn sized(rows: usize, like: &RowBlock) -> RowBlock {
        let per = like.rows().max(1);
        let scaled = |len: usize| (len / per * rows + len % per) * 17 / 16;
        RowBlock {
            entries: Vec::with_capacity(rows),
            cells: Vec::with_capacity(scaled(like.cells.len())),
            cuts: Vec::with_capacity(rows + 1),
            text: String::with_capacity(scaled(like.text.len())),
            formulas: Vec::with_capacity(scaled(like.formulas.len())),
            formula_text: String::with_capacity(scaled(like.formula_text.len())),
            extras: Vec::new(),
            columns: OnceLock::new(),
            traits: OnceLock::new(),
        }
    }

    /// How many rows it holds.
    pub(crate) fn rows(&self) -> usize {
        self.entries.len()
    }

    /// Its rows' entries.
    pub(crate) fn entries(&self) -> &[RowEntry] {
        &self.entries
    }

    /// The row after its last, read now from `reader` (its start handed out
    /// last, `entry` made of it), up to and with its end. On an error the block is as it was.
    ///
    /// # Errors
    /// The part's XML error.
    pub(super) fn read_row(
        &mut self,
        reader: &mut Scan<'_>,
        entry: RowEntry,
        cell: &mut CellRead,
    ) -> Result<(), XmlError> {
        let before = Before {
            cells: self.cells.len(),
            text: self.text.len(),
            formulas: self.formulas.len(),
            formula_text: self.formula_text.len(),
            extras: self.extras.len(),
        };
        match read_row(reader, &entry, self, cell) {
            Ok(()) => {
                self.cuts.push(u32::try_from(before.cells).unwrap_or(u32::MAX));
                self.entries.push(entry);
                Ok(())
            }
            Err(error) => {
                self.cells.truncate(before.cells);
                self.text.truncate(before.text);
                self.formulas.truncate(before.formulas);
                self.formula_text.truncate(before.formula_text);
                self.extras.truncate(before.extras);
                Err(error)
            }
        }
    }

    /// The row `entry` after its last, its cells to come ([`CellRead::commit`]).
    pub(super) fn start_row(&mut self, entry: RowEntry) {
        self.cuts.push(u32::try_from(self.cells.len()).unwrap_or(u32::MAX));
        self.entries.push(entry);
    }

    /// Whether it holds what `other` does, both filled the same way.
    pub(super) fn is_as(&self, other: &RowBlock) -> bool {
        let told = |b: &RowBlock| format!("{:?}{:?}{:?}{:?}", b.entries, b.cells, b.formulas, b.extras);
        (&self.text, &self.formula_text, &self.cuts) == (&other.text, &other.formula_text, &other.cuts)
            && told(self) == told(other)
    }

    /// The `k`th row of `block`, made ready to share, copied after its last.
    pub(super) fn copy_row(&mut self, block: &RowBlock, k: usize) {
        let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let (Some(entry), Some(from), Some(to)) = (block.entries.get(k), block.cuts.get(k), block.cuts.get(k + 1))
        else {
            return;
        };
        self.cuts.push(small(self.cells.len()));
        self.entries.push(*entry);
        for at in *from..*to {
            let mut raw = block.raw(at);
            let own = small(self.cells.len());
            raw.text = small(self.text.len());
            self.text.push_str(block.cell(at).value());
            if let Some(formula) = block.formulas.get(raw.formula as usize) {
                raw.formula = small(self.formulas.len());
                let mut copied = |slot: Slot| Slot::keep(&mut self.formula_text, slot.get(&block.formula_text));
                self.formulas.push(RawFormula {
                    marked: formula.marked,
                    kind: formula.kind,
                    group: copied(formula.group),
                    reference: copied(formula.reference),
                    table: copied(formula.table),
                    text: copied(formula.text),
                });
            }
            if let Some(extra) = block.extra(at) {
                self.extras.push((own, extra.clone()));
            }
            self.cells.push(raw);
        }
    }

    /// The block made ready to share: its cells' end kept, a buffer fitted when it has more
    /// than an eighth to spare (a block sized from the one before mostly has less: fitting it
    /// would copy it for little).
    pub(super) fn finish(mut self) -> RowBlock {
        self.cuts.push(u32::try_from(self.cells.len()).unwrap_or(u32::MAX));
        fit(&mut self.cells);
        fit(&mut self.cuts);
        fit(&mut self.entries);
        fit(&mut self.formulas);
        fit(&mut self.extras);
        if self.text.capacity() > self.text.len() + self.text.len() / 8 {
            self.text.shrink_to_fit();
        }
        if self.formula_text.capacity() > self.formula_text.len() + self.formula_text.len() / 8 {
            self.formula_text.shrink_to_fit();
        }
        self
    }
}

/// Fit `buffer` when it has more than an eighth to spare.
fn fit<T>(buffer: &mut Vec<T>) {
    if buffer.capacity() > buffer.len() + buffer.len() / 8 {
        buffer.shrink_to_fit();
    }
}

/// The next token inside an element: its end comes before the scanner runs out.
pub(super) fn next<'s>(reader: &'s mut Scan<'_>) -> Result<Token<'s>, XmlError> {
    reader.next()?.ok_or(XmlError::Syntax {
        offset: 0,
        message: "premature end of data",
    })
}

/// The row whose start was handed out last, up to and with its end: each `c` decoded.
fn read_row(
    reader: &mut Scan<'_>,
    entry: &RowEntry,
    block: &mut RowBlock,
    cell: &mut CellRead,
) -> Result<(), XmlError> {
    let mut column = 0u32;
    loop {
        match next(reader)? {
            Token::End => return Ok(()),
            Token::Start(tag) if is_tag(&tag, "c") => {
                let given = ["r", "s", "t"].map(|name| tag.attribute(None, name));
                cell.start(!tag.is(Some(SML_NS), "c"), given);
                cell.read(reader)?;
                column = cell.commit(entry.number(), column, block);
            }
            Token::Start(_) => reader.skip()?,
            _ => {}
        }
    }
}

/// A `c` as it is read, its texts in buffers reused from cell to cell.
#[derive(Default)]
pub(super) struct CellRead {
    edit_hidden: bool,
    reference: Text,
    style: Text,
    kind: Text,
    /// The last `v`'s text.
    v: Text,
    v_count: usize,
    /// The first transitional `v`'s text, as ooxml-edit reads it, when it is not `v`'s.
    edit_v: Text,
    /// Whether the first transitional `v` is the last `v` (the one in `v`).
    edit_v_last: bool,
    /// The last `is`'s text, as 0.1 reads it.
    is: Text,
    is_count: usize,
    /// The first transitional `is`'s text, as ooxml-edit reads it.
    edit_is: Text,
    /// Whether a `v` or an `is` is strict.
    strict_child: bool,
    /// The last `f`, when the cell has one.
    f: FormulaRead,
    has_f: bool,
    scratch: String,
    edit_scratch: String,
    /// The last `is`'s rich runs, when it has a run.
    is_runs: Option<Vec<InlineRun>>,
}

/// A text read, or none: its buffer kept from cell to cell, so reading a cell allocates
/// nothing once the buffers have grown.
#[derive(Default)]
struct Text {
    buffer: String,
    set: bool,
}

impl Text {
    fn put(&mut self, text: Option<&str>) {
        self.buffer.clear();
        self.set = text.is_some();
        if let Some(text) = text {
            self.buffer.push_str(text);
        }
    }

    /// Take the text in `from`, handing back this one's buffer to reuse.
    fn take(&mut self, from: &mut String) {
        std::mem::swap(&mut self.buffer, from);
        self.set = true;
    }

    fn get(&self) -> Option<&str> {
        self.set.then_some(self.buffer.as_str())
    }
}

/// A cell's `f` as read: its `ca`, `t`, `si`, `ref`, a data table's attributes and text.
#[derive(Default)]
struct FormulaRead {
    marked: bool,
    kind: Text,
    group: Text,
    reference: Text,
    table: Text,
    text: String,
}

impl FormulaRead {
    /// Keep it in `block`; its place in the block's formulas.
    fn keep(&self, block: &mut RowBlock) -> u32 {
        let kind = FormulaKind::of(self.kind.get());
        let texts = &mut block.formula_text;
        let raw = RawFormula {
            marked: self.marked,
            kind,
            group: Slot::keep(texts, self.group.get()),
            reference: Slot::keep(texts, self.reference.get()),
            table: Slot::keep(texts, self.table.get()),
            text: Slot::keep(texts, Some(self.text.as_str()).filter(|t| !t.is_empty())),
        };
        block.formulas.push(raw);
        u32::try_from(block.formulas.len() - 1).unwrap_or(u32::MAX)
    }
}

impl CellRead {
    /// A cell starts, its `r`, `s` and `t` given; `edit_hidden`: it is not a transitional `c`.
    pub(super) fn start(&mut self, edit_hidden: bool, [reference, style, kind]: [Option<&str>; 3]) {
        self.edit_hidden = edit_hidden;
        self.reference.put(reference);
        self.style.put(style);
        self.kind.put(kind);
        self.v.put(None);
        self.edit_v.put(None);
        self.edit_v_last = false;
        self.is.put(None);
        self.edit_is.put(None);
        self.is_runs = None;
        (self.v_count, self.is_count, self.strict_child) = (0, 0, false);
        self.has_f = false;
    }

    /// The cell's children, up to and with its end.
    fn read(&mut self, reader: &mut Scan<'_>) -> Result<(), XmlError> {
        loop {
            match next(reader)? {
                Token::End => return Ok(()),
                Token::Start(tag) if is_tag(&tag, "v") => {
                    let transitional = tag.is(Some(SML_NS), "v");
                    self.scratch.clear();
                    lead(reader, &mut self.scratch)?;
                    self.value(transitional);
                }
                Token::Start(tag) if is_tag(&tag, "f") => {
                    self.formula(|name| tag.attribute(None, name));
                    lead(reader, &mut self.f.text)?;
                }
                Token::Start(tag) if is_tag(&tag, "is") => {
                    let transitional = tag.is(Some(SML_NS), "is");
                    self.scratch.clear();
                    self.edit_scratch.clear();
                    self.is_runs = inline_item(reader, &mut self.scratch, &mut self.edit_scratch)?;
                    self.inline(transitional);
                }
                Token::Start(_) => reader.skip()?,
                _ => {}
            }
        }
    }

    /// The `v` whose text is in the scratch ends.
    fn value(&mut self, transitional: bool) {
        self.v_count += 1;
        self.strict_child |= !transitional;
        let first = transitional && !self.edit_v.set && !self.edit_v_last;
        if self.edit_v_last {
            // the `v` read before is ooxml-edit's: keep it before `v` moves on
            self.edit_v.put(self.v.get());
            self.edit_v_last = false;
        }
        self.v.take(&mut self.scratch);
        self.edit_v_last = first;
    }

    /// An `f` starts, `attribute` its attributes: its text is read next.
    pub(super) fn formula<'t>(&mut self, attribute: impl Fn(&str) -> Option<&'t str>) {
        let f = &mut self.f;
        f.marked = crate::book::on(attribute("ca"));
        f.kind.put(attribute("t"));
        f.group.put(attribute("si"));
        f.reference.put(attribute("ref"));
        f.table.put(None);
        if f.kind.get() == Some("dataTable") {
            let kept = TABLE_ATTRIBUTES.map(|name| attribute(name).unwrap_or(TABLE_ABSENT));
            f.table.put(Some(&kept.join(&TABLE_SEPARATOR.to_string())));
        }
        f.text.clear();
        self.has_f = true;
    }

    /// The `is` whose texts are in the scratches ends.
    fn inline(&mut self, transitional: bool) {
        self.is_count += 1;
        self.strict_child |= !transitional;
        if transitional && !self.edit_is.set {
            self.edit_is.take(&mut self.edit_scratch);
        }
        self.is.take(&mut self.scratch);
    }

    /// The text of the `f` read now, to fill.
    pub(super) fn formula_text(&mut self) -> &mut String {
        &mut self.f.text
    }

    /// The text of the `v` read now, or of an `is` of one `t`, to fill.
    pub(super) fn text(&mut self) -> &mut String {
        &mut self.scratch
    }

    /// The transitional `v` whose text was filled ends; or (`inline`) the `is`.
    pub(super) fn filled(&mut self, inline: bool) {
        if inline {
            self.edit_scratch.clone_from(&self.scratch);
            self.inline(true);
        } else {
            self.value(true);
        }
    }

    /// Keep the cell read in `block`, in the row numbered `row`, after the column `before` (0.1's);
    /// its column (0.1's).
    pub(super) fn commit(&mut self, row: u32, before: u32, block: &mut RowBlock) -> u32 {
        let at = u32::try_from(block.cells.len()).unwrap_or(u32::MAX);
        let mut extra = Extra::default();
        let (column, mut flags) = self.place(row, before, &mut extra);
        if self.edit_hidden {
            flags |= EDIT_HIDDEN;
        }
        let style = self.style.get().and_then(py_int).unwrap_or(0);
        let compact_style = u32::try_from(style).ok();
        if compact_style.is_none() {
            extra.style = Some(style);
        }
        let kind = Kind::of(self.kind.get().filter(|t| !t.is_empty()));
        let text = u32::try_from(block.text.len()).unwrap_or(u32::MAX);
        let value = match (kind, self.is.get(), self.v.get()) {
            (Kind::Inline, Some(item), _) => {
                flags |= FROM_IS;
                Some(item)
            }
            (_, _, Some(v)) => {
                flags |= FROM_V;
                Some(v)
            }
            _ => None,
        };
        if let Some(value) = value {
            block.text.push_str(value);
        }
        if !self.edit_hidden {
            extra.edit = self.edit_differs(kind);
        }
        if kind == Kind::Inline && self.is.get().is_some() {
            extra.runs = self.is_runs.take().map(Vec::into_boxed_slice);
        }
        let formula = if self.has_f { self.f.keep(block) } else { u32::MAX };
        if extra.row.is_some()
            || extra.reference.is_some()
            || extra.style.is_some()
            || extra.edit.is_some()
            || extra.runs.is_some()
        {
            flags |= EXTRA;
            block.extras.push((at, extra));
        }
        block.cells.push(RawCell {
            column,
            text,
            style: compact_style.unwrap_or(0),
            formula,
            kind,
            flags,
        });
        column
    }

    /// Where 0.1 places the cell, in the row numbered `own` after the column `before`: its column,
    /// and its flags so far (no `r`, off the grid); its row and its `r` kept in `extra` when
    /// the compact form does not give them.
    fn place(&self, own: u32, before: u32, extra: &mut Extra) -> (u32, u8) {
        let mut flags = 0u8;
        let reference = self.reference.get().filter(|r| !r.is_empty());
        let (row, column, off_grid) = placed_in(reference, own, before);
        match reference {
            None => flags |= NO_REF,
            Some(text) if !plain(text) => extra.reference = Some(Box::from(text)),
            Some(_) => {}
        }
        if off_grid {
            flags |= OFF_GRID;
        }
        if row != u64::from(own) {
            extra.row = Some(row);
        }
        (u32::try_from(column).unwrap_or(u32::MAX), flags)
    }

    /// The first transitional `v`'s text.
    fn edit_v(&self) -> Option<&str> {
        if self.edit_v_last {
            self.v.get()
        } else {
            self.edit_v.get()
        }
    }

    /// What ooxml-edit reads as the value text of a cell of `kind`, when the compact form
    /// would give it something else.
    fn edit_differs(&self, kind: Kind) -> Option<Option<Box<str>>> {
        let (read, given) = if kind == Kind::Inline {
            (self.edit_is.get(), self.is.get())
        } else {
            (
                self.edit_v().filter(|v| !v.is_empty()),
                self.v.get().filter(|v| !v.is_empty()),
            )
        };
        (read != given).then(|| read.map(Box::from))
    }
}

/// Where 0.1 places a cell whose `r` is `reference` (`None`: none, or an empty one) in the row
/// `entry`, after the column `before`: its row, its column, and whether that is off the grid.
pub(super) fn placed(reference: Option<&str>, entry: &RowEntry, before: u32) -> (u64, u64, bool) {
    placed_in(reference, entry.number(), before)
}

/// [`placed`], in the row 0.1 numbers `number`.
pub(super) fn placed_in(reference: Option<&str>, number_of_row: u32, before: u32) -> (u64, u64, bool) {
    let (row, column) = match reference.and_then(cell_parts) {
        Some((letters, digits)) => (number(digits), u64::from(column_number(letters))),
        None => (u64::from(number_of_row), u64::from(before) + 1),
    };
    let off_grid = !(1..=u64::from(MAX_ROW)).contains(&row) || !(1..=u64::from(MAX_COLUMN)).contains(&column);
    (row, column, off_grid)
}

/// Whether `text` is a cell reference in its plainest form on the grid (`A1`: capitals, no
/// `$`, no leading zero), which 0.1 and ooxml-edit read alike.
fn plain(text: &str) -> bool {
    let letters = text.bytes().take_while(u8::is_ascii_uppercase).count();
    let Some(digits) = text.get(letters..) else {
        return false;
    };
    if !(1..=3).contains(&letters)
        || digits.is_empty()
        || digits.len() > 7
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let column = text.get(..letters).map_or(0, column_number);
    column <= MAX_COLUMN && number(digits) <= u64::from(MAX_ROW)
}

/// Where the leading text of an element of an inline string goes.
#[derive(Clone, Copy, Default)]
struct Feeds {
    /// 0.1's text: a `t` of the item, or of one of its runs.
    item: bool,
    /// ooxml-edit's plain text: the item's first transitional `t`.
    first: bool,
    /// ooxml-edit's runs: a transitional `t` in a transitional `r`, at any depth.
    runs: bool,
}

/// An element open inside an inline string.
struct Frame {
    transitional_run: bool,
    run: bool,
    /// What it is to the rich runs: a run (any namespace's `r` of the item), a run's `t` or
    /// `rPr`.
    rich: Rich,
    feeds: Feeds,
    /// Whether its leading text is still being read.
    leading: bool,
}

/// What an element of an inline string is to its rich runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rich {
    None,
    Run,
    Text,
    Properties,
}

/// A run's mark a property of its `rPr` sets (`b`, `i`, `strike`), by local name.
fn run_mark(local: &str) -> u8 {
    match local {
        "b" => RUN_BOLD,
        "i" => RUN_ITALIC,
        "strike" => RUN_STRIKE,
        _ => 0,
    }
}

/// What an element of an inline string starting at `depth` (its parent's [`Rich`] given) is
/// to the item's rich runs: a run started, its marks set.
fn start_rich(rich: &mut Option<Vec<InlineRun>>, depth: usize, parent: Rich, tag: &Tag<'_>) -> Rich {
    match (depth, parent, tag.name().local()) {
        (1, _, "r") => {
            rich.get_or_insert_with(Vec::new).push((Box::from(""), 0));
            Rich::Run
        }
        (2, Rich::Run, "t") => Rich::Text,
        (2, Rich::Run, "rPr") => Rich::Properties,
        (3, Rich::Properties, mark) => {
            let bit = run_mark(mark);
            if let Some(run) = rich.as_mut().and_then(|r| r.last_mut()).filter(|_| bit != 0) {
                let val = tag.attribute(None, "val").unwrap_or("true").trim();
                let on = val == "1" || val.eq_ignore_ascii_case("true");
                run.1 = if on { run.1 | bit } else { run.1 & !bit };
            }
            Rich::None
        }
        _ => Rich::None,
    }
}

/// `text` added to the last rich run's.
fn rich_text(rich: &mut Option<Vec<InlineRun>>, text: &str) {
    if let Some(run) = rich.as_mut().and_then(|r| r.last_mut()) {
        let mut joined = String::from(std::mem::take(&mut run.0));
        joined.push_str(text);
        run.0 = joined.into_boxed_str();
    }
}

/// A cell's `is` (whose start was handed out last), read up to and with its end: its text as
/// 0.1 reads it (`read::stream::item`) appended to `out`, and as ooxml-edit reads it
/// (`items::item_text`: its first `t` when it has no run, else the `t` of its runs at any
/// depth, transitional only) to `edit`; its rich runs as ooxml-edit's `rich_runs` reads them
/// (each `r` of the item, any namespace: its `t`s' text and its `rPr`'s `b`, `i` and
/// `strike`, a `val` of `1` or `true`, or none), when it has a run.
fn inline_item(reader: &mut Scan<'_>, out: &mut String, edit: &mut String) -> Result<Option<Vec<InlineRun>>, XmlError> {
    let mut rich: Option<Vec<InlineRun>> = None;
    let mut stack: Vec<Frame> = Vec::new();
    let (mut first, mut seen_first, mut has_run) = (String::new(), false, false);
    let mut runs = String::new();
    loop {
        match next(reader)? {
            Token::Start(tag) => {
                let parent = stack.last_mut();
                let (parent_run, parent_transitional_run) = match parent {
                    Some(frame) => {
                        frame.leading = false;
                        (frame.run, frame.transitional_run)
                    }
                    None => (false, false),
                };
                let parent_rich = stack.last().map_or(Rich::None, |f| f.rich);
                let depth = stack.len() + 1;
                let rich_kind = start_rich(&mut rich, depth, parent_rich, &tag);
                let (t, transitional_t) = (is_tag(&tag, "t"), tag.is(Some(SML_NS), "t"));
                let (run, transitional_run) = (is_tag(&tag, "r"), tag.is(Some(SML_NS), "r"));
                let feeds = Feeds {
                    item: t && (depth == 1 || (depth == 2 && parent_run)),
                    first: depth == 1 && transitional_t && !seen_first,
                    runs: transitional_t && parent_transitional_run,
                };
                seen_first |= feeds.first;
                has_run |= depth == 1 && transitional_run;
                stack.push(Frame {
                    transitional_run,
                    run,
                    rich: rich_kind,
                    feeds,
                    leading: true,
                });
            }
            Token::Text(text) => {
                if let Some(frame) = stack.last().filter(|f| f.leading) {
                    if frame.feeds.item {
                        out.push_str(text);
                    }
                    if frame.feeds.first {
                        first.push_str(text);
                    }
                    if frame.feeds.runs {
                        runs.push_str(text);
                    }
                    if frame.rich == Rich::Text {
                        rich_text(&mut rich, text);
                    }
                }
            }
            Token::Comment(_) | Token::Pi { .. } | Token::Entity(_) => {
                if let Some(frame) = stack.last_mut() {
                    frame.leading = false;
                }
            }
            Token::End => {
                if stack.pop().is_none() {
                    edit.push_str(if seen_first && !has_run { &first } else { &runs });
                    return Ok(rich);
                }
            }
        }
    }
}
