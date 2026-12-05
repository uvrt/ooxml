//! Owns: the stages before the pipeline (xlsx-agent 0.1.43's `derive._join` up to the
//! engine): a join ([`super::join`]), then the fills ([`super::fill`]), then a split
//! ([`super::split`]), each on the rows the one before left, read once into a
//! [`RowsTable`]; and what each did, for the reply and the dataset.
//!
//! Every column a fill or split names and every limit is checked before the rows are read
//! (a join's rows are read by the join). A fill's or split's column is found as the rows
//! name it: case aside, a table's header too where nothing before changed its rows.
//!
//! Must not: change the table or dataset read.

use super::fill::{self, Filled};
use super::join::{joined, Joined, Side};
use super::plan::{DeriveError, Stop};
use super::rows::{Kept, RowsTable, MAX_HELD};
use super::split::{self, Split};
use crate::args::XlsxDerive;
use ooxml_base::pystr::casefold;
use ooxml_sheets::cells::ReadSettings;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// What the stages did: the join, each fill, the split; and the values a fill gave in the
/// result's rows, by row (from 1) and column (from 0), the column each came from.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Staged {
    pub(super) joined: Option<Joined>,
    pub(super) filled: Vec<Filled>,
    pub(super) split: Option<Split>,
    pub(super) filled_from: HashMap<(usize, usize), String>,
}

impl Staged {
    /// What made the rows, as the refusals name it (0.1: a join, else a split, else a fill).
    pub(super) fn kept(&self) -> Kept {
        if self.joined.is_some() {
            Kept::Join
        } else if self.split.is_some() {
            Kept::Split
        } else {
            Kept::Fill
        }
    }

    /// Adds what the stages did to the reply's `data` (`joined`, `filled`, `split`).
    pub(super) fn reply(&self, data: &mut Map<String, Value>) {
        if let Some(joined) = &self.joined {
            data.insert("joined".into(), joined.json());
        }
        if !self.filled.is_empty() {
            data.insert("filled".into(), self.filled.iter().map(Filled::json).collect());
        }
        if let Some(split) = &self.split {
            data.insert("split".into(), split.json());
        }
    }
}

/// Whether a derive has a stage: a join, a fill (not a strict call's placeholder) or a split
/// naming a column.
pub(super) fn wanted(args: &XlsxDerive) -> bool {
    args.join.is_some()
        || args
            .fill
            .as_ref()
            .is_some_and(|f| f.iter().any(|i| !i.column.is_empty() || !i.from_.is_empty()))
        || args.split.as_ref().is_some_and(|s| !s.column.is_empty())
}

/// `left`'s rows joined with `right`'s (when there is a join), filled and split as `args`
/// says; what each stage did. `settings` the workbook's a fill reads text under, `None` for
/// rows no workbook was read for.
///
/// # Errors
/// As [`joined`]'s; a fill or split naming no column of the rows, or malformed; a limit passed.
pub(super) fn staged(
    args: &XlsxDerive,
    left: &Side<'_, '_>,
    right: Option<&Side<'_, '_>>,
    settings: Option<&ReadSettings>,
) -> Result<(RowsTable, Staged), Stop> {
    let joined = match (right, args.join.as_ref()) {
        (Some(right), Some(join)) => Some(joined(left, right, join)?),
        _ => None,
    };
    let wanted = fill::wanted(args.fill.as_deref())?;
    let split = args.split.as_ref().filter(|s| !s.column.is_empty());
    let (columns, count) = match &joined {
        Some((table, _)) => (table.columns.clone(), table.rows.len()),
        None => (left.columns().to_vec(), left.count()),
    };
    let width = columns.len();
    // a table's rows are found by its own lookup until a stage made them rows of their own
    let index = |name: &str, own: bool| {
        if own {
            return left.index(name).ok();
        }
        let folded = casefold(name);
        columns.iter().position(|c| casefold(c) == folded)
    };
    let plan = fill::planned(&wanted, &columns, |name| index(name, joined.is_none()))?;
    if !wanted.is_empty() && count.saturating_mul(width) > MAX_HELD {
        return Err(DeriveError::new(
            "too_many_cells",
            format!(
                "a fill of {} values, more than {MAX_HELD}: fill a smaller table (a derived dataset)",
                count.saturating_mul(width)
            ),
            "fill",
        )
        .into());
    }
    let target = match split {
        Some(split) => Some(
            index(&split.column, joined.is_none() && wanted.is_empty()).ok_or_else(|| {
                DeriveError::new(
                    "bad_split",
                    format!(
                    "split's column names a column of the rows (after a join, its columns too); there are {width}: {}",
                    fill::listed(&columns)
                ),
                    "split",
                )
                .options(fill::near(&columns, &split.column))
            })?,
        ),
        None => None,
    };
    if target.is_some() {
        split::held(count, width, false)?;
    }
    let (mut table, joined) = match joined {
        Some((table, made)) => (table, Some(made)),
        None => (left.read()?, None),
    };
    let filled = fill::fill(&mut table, &plan, joined.as_ref(), settings);
    let (table, split) = match (target, split) {
        (Some(target), Some(split)) => {
            let by = split.by.as_deref().filter(|b| !b.is_empty());
            let (table, made) = split::split(table, target, by)?;
            (table, Some(made))
        }
        _ => (table, None),
    };
    let staged = Staged {
        joined,
        filled,
        split,
        filled_from: HashMap::new(),
    };
    Ok((table, staged))
}
