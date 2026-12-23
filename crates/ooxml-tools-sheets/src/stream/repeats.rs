//! Owns: how a run of identical rows is written ([`RepeatedRows`]) and the run a table has
//! open ([`Run`]): its first row and the last one that repeats it, never the repeats, so a
//! run of any length holds one row's cells, across windows too. A register's formulas or
//! defaults filled down past its last entry are such a run.
//!
//! The note that stands for the repeats must be true of the sheet: a run holds only rows
//! whose own numbers follow each other by one, so a row left out (it shows nothing), a gap
//! and a row out of order each end it.
//!
//! Must not: know the table's columns, or write.

/// The fewest repeats a note stands for: fewer are written in full.
const MIN_REPEATS: u32 = 3;

/// How rows that show the same as the row before them are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepeatedRows {
    /// Each in full.
    #[default]
    All,
    /// A run of them once: its first row, then one row that says which rows it stands for
    /// (`(rows 303–10301: the same as row 302)`), from 3 repeats on.
    Once,
}

impl RepeatedRows {
    /// The names callers give, in the variants' order.
    pub const NAMES: [&'static str; 2] = ["all", "once"];

    /// The variant `name` names.
    #[must_use]
    pub fn named(name: &str) -> Option<RepeatedRows> {
        match name {
            "all" => Some(RepeatedRows::All),
            "once" => Some(RepeatedRows::Once),
            _ => None,
        }
    }
}

/// A row written and the rows after it that repeat it, not yet written.
pub(super) struct Run {
    /// The first row's cells as written (Markdown), by column.
    pub(super) cells: Vec<(u32, String)>,
    first: u32,
    last: u32,
}

impl Run {
    /// The run row `number`, just written, starts.
    pub(super) fn new(number: u32, cells: Vec<(u32, String)>) -> Run {
        Run {
            cells,
            first: number,
            last: number,
        }
    }

    /// Whether row `number`, showing `cells`, repeats the run's row right after its last
    /// one; if so it is the last now.
    pub(super) fn takes(&mut self, number: u32, cells: &[(u32, String)]) -> bool {
        let goes_on = self.last.checked_add(1) == Some(number) && self.cells == cells;
        if goes_on {
            self.last = number;
        }
        goes_on
    }

    /// The rows after the first.
    pub(super) fn repeats(&self) -> usize {
        (self.last - self.first) as usize
    }

    /// The note that stands for the repeats, where there are enough of them.
    pub(super) fn note(&self) -> Option<String> {
        (self.last - self.first >= MIN_REPEATS).then(|| {
            format!(
                "(rows {}\u{2013}{}: the same as row {})",
                self.first + 1,
                self.last,
                self.first
            )
        })
    }
}
