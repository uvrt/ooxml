//! Owns: what a reply says of the formula cells its answer rests on that are not calculated
//! ([`Causes`]: `not_calculated`), once for each reason, within a quarter of its characters;
//! and the calculation of the cells a call asks for ([`served`], [`Calculating`], [`ByPlace`]),
//! by `ooxml_sheets`' one rule ([`Serving`]).
//!
//! Must not: decide which value a cell has, or say anything of a cell the page leaves out.

use super::page::ReadValue;
use super::read_error;
use super::size::size;
use crate::call::BookCall;
use ooxml_sheets::book::Cache;
use ooxml_sheets::calculated::{Serving, Unserved};
use ooxml_sheets::cells::TypedCell;
use ooxml_sheets::source::{Served, SourceError, TableCells, Uncalculable, Uncalculated};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};

/// The most entries `not_calculated` lists.
const LISTED: usize = 10;
/// The most cells a call calculates that reads a whole workbook: those past it are given as saved,
/// by its `limit`. What asks for it is counted, in the order read, not what is left to calculate,
/// so that no answer depends on what was read before.
pub(super) const WHOLE_WORKBOOK: usize = 200_000;
/// The cells [`ByPlace`] is given at once.
pub(super) const BATCH: usize = 4_096;
/// The characters [`list_said`] takes a quarter of.
const LIST_CHARS: usize = 2_000;
/// The room `cut.not_calculated` takes.
const CUT_ROOM: isize = 28;

/// Every cell of `cells`' columns `offsets` read from here on with its calculated value, where
/// it has no saved one a read keeps.
///
/// # Errors
/// The call was cancelled, or the workbook cannot be read.
pub(super) fn served(
    call: &BookCall<'_>,
    cells: &mut TableCells<'_>,
    offsets: impl IntoIterator<Item = usize>,
) -> Result<(), ToolError> {
    cells.serve_columns(offsets).map_err(|e| read_error(call, e))
}

/// `data` given `not_calculated`, what `why` says, for a reply of `chars` characters; the cells
/// it says nothing of are for its `cut` ([`cut`]).
pub(super) fn say(data: &mut Map<String, Value>, why: &Uncalculated, chars: usize) -> usize {
    let causes = Causes::of(why, isize::try_from(chars).unwrap_or(isize::MAX));
    let (listed, more) = causes.given();
    data.extend(listed.map(|l| ("not_calculated".to_owned(), l)));
    more
}

/// [`say`], in a reply that cuts nothing else.
pub(super) fn said(data: &mut Map<String, Value>, why: &Uncalculated, chars: usize) {
    let mut left = Map::new();
    cut(&mut left, say(data, why, chars));
    if !left.is_empty() {
        data.insert("cut".into(), Value::Object(left));
    }
}

/// `data`, a validation list or a write checked against one, given `not_calculated`: why the
/// list's values are not.
pub(crate) fn list_said(data: &mut Map<String, Value>, why: &Uncalculated) {
    let more = say(data, why, LIST_CHARS);
    if more > 0 {
        data.insert("more_not_calculated".into(), Value::from(more));
    }
}

/// `cut` given the cells not calculated that `not_calculated` says nothing of.
pub(super) fn cut(cut: &mut Map<String, Value>, more: usize) {
    if more > 0 {
        cut.insert("not_calculated".into(), Value::from(more));
    }
}

/// The calculation of cells known by their place alone ([`TypedCell::formula_at`], [`TypedCell::filled_at`]), of one
/// workbook, `room` of them at most.
pub(super) struct ByPlace<'c> {
    calculating: Calculating<'c>,
    room: usize,
    /// Why the others are not calculated.
    pub(super) why: Uncalculated,
}

impl<'c> ByPlace<'c> {
    pub(super) fn new(call: &BookCall<'c>, room: usize) -> Self {
        ByPlace {
            calculating: Calculating::new(call),
            room,
            why: Uncalculated::default(),
        }
    }

    /// `cells`, each asking for it ([`Serving::wants`]) and shown to the model, given their
    /// calculated values; one that still asks has none.
    ///
    /// # Errors
    /// As [`served`].
    pub(super) fn serve(&mut self, call: &BookCall<'_>, cells: &mut [TypedCell]) -> Result<(), ToolError> {
        let fits = cells.len().min(self.room);
        self.room -= fits;
        let mut why = self.calculating.serve(call, cells.iter_mut().take(fits))?;
        why.extend((fits..cells.len()).map(|at| (at, Unserved::Limit)));
        for (at, why) in why {
            let Some(cell) = cells.get(at) else { continue };
            let old = cell.formula.as_ref().is_none_or(|f| f.cache != Cache::Absent);
            self.why.count(Uncalculable::of(&why, &cell.address, old));
        }
        Ok(())
    }
}

/// One read's calculation, as its rows ask for it.
pub(super) struct Calculating<'c>(Serving<'c>);

impl<'c> Calculating<'c> {
    pub(super) fn new(call: &BookCall<'c>) -> Self {
        Calculating(call.tables().serving())
    }

    /// One whose cells do not depend on the page they are on ([`Serving::renewing`]).
    pub(super) fn renewing(call: &BookCall<'c>) -> Self {
        Calculating(call.tables().serving().renewing())
    }

    /// The cells of `row` that ask for it given their calculated values; for each not
    /// calculated, its place in `row` and why.
    ///
    /// # Errors
    /// As [`served`].
    pub(super) fn serve<'t>(
        &mut self,
        call: &BookCall<'_>,
        row: impl Iterator<Item = &'t mut TypedCell>,
    ) -> Result<Vec<(usize, Unserved)>, ToolError> {
        self.0.serve(row).map_err(|e| read_error(call, SourceError::from(e)))
    }

    /// The cells of a table's row `position` (its columns `offsets`) that ask for it, each
    /// with its calculated value; and why the others have none.
    ///
    /// # Errors
    /// As [`served`].
    pub(super) fn table_row(
        &mut self,
        call: &BookCall<'_>,
        cells: &TableCells<'_>,
        position: usize,
        offsets: impl Iterator<Item = usize>,
    ) -> Result<Served, ToolError> {
        let served = cells.served_row(&mut self.0, position, offsets);
        served.map_err(|e| read_error(call, e))
    }
}

/// Why the cells a page gives are not calculated: an entry for each reason and name, with the
/// first cell it arose in and how many cells of the page it leaves so.
#[derive(Clone)]
pub(super) struct Causes {
    entries: Vec<Uncalculable>,
    /// The cells no entry says it of.
    more: usize,
    /// The characters the entries take, and the most they may.
    size: isize,
    most: isize,
}

/// `entry` as a reply gives it.
fn entry_json(entry: &Uncalculable) -> Value {
    let mut out = Map::new();
    out.insert("reason".into(), Value::from(entry.reason));
    if !entry.name.is_empty() {
        out.insert("name".into(), Value::from(entry.name.as_str()));
    }
    out.insert("at".into(), Value::from(entry.at.as_str()));
    out.insert("count".into(), Value::from(entry.count));
    if entry.old > 0 {
        out.insert("old_values".into(), Value::from(entry.old));
    }
    if entry.outdated > 0 {
        out.insert("outdated".into(), Value::from(entry.outdated));
    }
    Value::Object(out)
}

/// Every entry of `why`, as a reply gives it.
pub(super) fn listed(why: &Uncalculated) -> Vec<Value> {
    why.entries.iter().map(entry_json).collect()
}

/// The characters `entry` takes, whatever it counts.
fn room(entry: &Uncalculable) -> isize {
    let mut most = entry.clone();
    (most.count, most.old, most.outdated) = (9_999_999, 9_999_999, 9_999_999);
    isize::try_from(size(&entry_json(&most)) + 1).unwrap_or(isize::MAX)
}

impl Causes {
    /// None yet, for a page of `budget` characters: they take a quarter of it at most.
    pub(super) fn within(budget: isize) -> Causes {
        Causes {
            entries: Vec::new(),
            more: 0,
            size: 0,
            most: budget / 4,
        }
    }

    /// Those of `why`, for a page of `budget` characters.
    pub(super) fn of(why: &Uncalculated, budget: isize) -> Causes {
        let mut out = Causes::within(budget);
        out.rest_on(why);
        out
    }

    /// Those of `why` too: what the whole answer rests on, beside the cells a page gives.
    pub(super) fn rest_on(&mut self, why: &Uncalculated) {
        self.more += why.more;
        for entry in &why.entries {
            self.add(entry.clone());
        }
    }

    /// The characters they take now.
    pub(super) fn size(&self) -> isize {
        self.size
    }

    /// These with the cells of `row` the page may give, hidden ones aside; `None` where no
    /// cell of it adds any.
    pub(super) fn with<'v>(&self, row: impl Iterator<Item = &'v ReadValue>) -> Option<Causes> {
        let mut out: Option<Causes> = None;
        for value in row {
            let Some(why) = &value.why else { continue };
            let old = value.json.get("v").is_some_and(|v| !v.is_null());
            let entry = Uncalculable::of(why, value.a(), old);
            out.get_or_insert_with(|| self.clone()).add(entry);
        }
        out
    }

    fn add(&mut self, entry: Uncalculable) {
        let same = |e: &&mut Uncalculable| e.reason == entry.reason && e.name == entry.name;
        if let Some(known) = self.entries.iter_mut().find(same) {
            known.count += entry.count;
            known.old += entry.old;
            known.outdated += entry.outdated;
            return;
        }
        if self.size == 0 {
            self.size = isize::try_from(size(&Value::from("not_calculated"))).unwrap_or(isize::MAX) + 4 + CUT_ROOM;
        }
        let room = room(&entry);
        if self.entries.len() < LISTED && self.size.saturating_add(room) <= self.most {
            self.size += room;
            self.entries.push(entry);
        } else {
            self.more += entry.count;
        }
    }

    /// `not_calculated` (`None`: nothing to say), and the cells it says nothing of.
    pub(super) fn given(&self) -> (Option<Value>, usize) {
        let listed = (!self.entries.is_empty()).then(|| self.entries.iter().map(entry_json).collect());
        (listed, self.more)
    }
}
