//! Owns: `xlsx_write_table`'s `from: d:<id>` as xlsx-agent 0.1.43's tool layer reads it
//! (`tools/edit.py`): the session's dataset (`call.dataset`), its columns as the headers (a note
//! where the call gave others), its rows as the values written, each as 0.1 handed a dataset's
//! Python value to `write_table` (`""` a blank, a date, a date and time or a time a date
//! written).
//!
//! Must not: name a value in a refusal or a note.

use crate::args::XlsxWriteTable;
use crate::edit::set_cells::Given;
use crate::BookCall;
use ooxml_tools::sources::{Cell, Clock, Day};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};

/// Rows of values as given, `None` a blank.
type Rows = Vec<Vec<Option<Given>>>;

/// The note where the call's headers are not the dataset's columns.
const REPLACED: &str = "headers replaced by the dataset's columns";
/// The largest whole number a cell holds exactly (2^53).
const EXACT: u64 = 1 << 53;

/// The rows and headers `source` (`d:<id>`) gives the call: the dataset's rows and columns;
/// a note in `notes` where `headers` were given otherwise.
///
/// # Errors
/// `rows` given too (`invalid_arguments` at `from`); the dataset's refusal (`not_found`
/// naming the ids there are).
pub(super) fn dataset_rows(
    call: &BookCall<'_>,
    source: &str,
    args: &XlsxWriteTable,
    notes: &mut Vec<String>,
) -> Result<(Rows, Vec<String>), ToolError> {
    let headers = args.headers.as_deref();
    let rows_given = args.rows.as_ref().is_some_and(|rows| !rows.rows().is_empty());
    if rows_given {
        // the call without rows (its arguments: the rows are read apart from them), its last
        // argument in the place rows held, as the way out has always given it
        let mut arguments = call.arguments.clone();
        let place = arguments
            .keys()
            .take_while(|k| ["doc", "at", "headers"].contains(&k.as_str()))
            .count();
        let last = arguments
            .keys()
            .next_back()
            .filter(|_| place + 1 < arguments.len())
            .cloned();
        if let Some((key, value)) = last.and_then(|key| arguments.shift_remove_entry(&key)) {
            arguments.shift_insert(place, key, value);
        }
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "give rows or from, not both",
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            }),
        )
        .at("from"));
    }
    let access = call.datasets.ok_or_else(|| crate::read::no_datasets(call.tool))?;
    let named = access.dataset(source, Some("from"))?;
    let columns = named.dataset.columns().to_vec();
    if headers.is_some_and(|h| !h.is_empty() && h != columns.as_slice()) {
        notes.push(REPLACED.to_owned());
    }
    let rows = named
        .dataset
        .rows()
        .iter()
        .map(|row| row.iter().map(given).collect())
        .collect();
    Ok((rows, columns))
}

/// A dataset's value as 0.1 wrote it: `None` and `""` a blank; a whole number past 2^53 not
/// held exactly; a date, a date and time or a time of day written as a date is.
fn given(value: &Cell) -> Option<Given> {
    Some(match value {
        Cell::Blank => return None,
        Cell::Text(text) if text.is_empty() => return None,
        Cell::Text(text) => Given::Text(text.clone()),
        Cell::Bool(b) => Given::Bool(*b),
        Cell::Int(digits) => whole(digits),
        Cell::Float(n) => Given::Number(*n),
        Cell::Date(day) => Given::Date(day_text(day), None),
        Cell::DateTime(day, clock) => Given::Date(format!("{}T{}", day_text(day), clock_text(clock)), None),
        Cell::Time(clock) => Given::Date(clock_text(clock), None),
        Cell::Other(kind) => Given::Unheld(kind.clone()),
    })
}

/// A whole number's digits as a number, or [`Given::Inexact`] past 2^53.
fn whole(digits: &str) -> Given {
    let (negative, magnitude) = match digits.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, digits),
    };
    match magnitude.parse::<u64>() {
        Ok(n) if n <= EXACT => {
            #[allow(clippy::cast_precision_loss)] // at most 2^53: exact
            let n = n as f64;
            Given::Number(if negative { -n } else { n })
        }
        _ => Given::Inexact,
    }
}

/// `YYYY-MM-DD`.
fn day_text(day: &Day) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}

/// `hh:mm:ss.ffffff`.
fn clock_text(clock: &Clock) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:06}",
        clock.hour, clock.minute, clock.second, clock.micro
    )
}

#[cfg(test)]
mod tests {
    use super::{given, whole};
    use crate::edit::set_cells::Given;
    use ooxml_tools::sources::{Cell, Clock, Day};

    #[test]
    fn a_datasets_values_are_written_as_0_1_wrote_them() {
        let day = Day {
            year: 2026,
            month: 3,
            day: 4,
        };
        let clock = Clock::new(14, 30, 5, 250_000).unwrap();
        assert!(given(&Cell::Blank).is_none());
        assert!(given(&Cell::Text(String::new())).is_none());
        assert!(matches!(given(&Cell::Date(day)), Some(Given::Date(t, None)) if t == "2026-03-04"));
        assert!(
            matches!(given(&Cell::DateTime(day, clock)), Some(Given::Date(t, None)) if t == "2026-03-04T14:30:05.250000")
        );
        assert!(matches!(given(&Cell::Time(clock)), Some(Given::Date(t, None)) if t == "14:30:05.250000"));
        assert!(matches!(given(&Cell::Other("a Decimal".into())), Some(Given::Unheld(k)) if k == "a Decimal"));
        assert!(matches!(whole("-12"), Given::Number(n) if n == -12.0));
        assert!(matches!(whole("9007199254740992"), Given::Number(_)));
        assert!(matches!(whole("9007199254740993"), Given::Inexact));
        assert!(matches!(whole("123456789012345678901234567890"), Given::Inexact));
    }
}
