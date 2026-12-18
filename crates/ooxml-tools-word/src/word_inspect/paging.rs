//! Owns: `word_inspect`'s pages (round 70 B3): the units a page holds (a top-level block,
//! a block-level content control with all it holds), and the cursor that names where a page
//! starts, bound to the target and to the document's version: a cursor of another version
//! is refused with the first page's call (tool rule 2), never read against blocks that moved.
//!
//! Must not: write blocks (the writer does) or decide what fits (the tool does).

use ooxml_base::pyfmt::repr_str;
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_word_model::markdown::read::Record;
use std::ops::Range;

/// One unit of a page: the records of one of the call's record lists (by its index among
/// them) that make one top-level block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unit {
    pub(super) list: usize,
    pub(super) records: Range<usize>,
}

/// The units of `records`, the `list`th of the call's record lists, appended to `units`: a
/// paragraph or table at the top, or a content control from its start to its end (or to
/// the end of the records, where its end is not among them). A control's end met at the
/// top without its start goes with the unit before it.
pub(super) fn units_of(list: usize, records: &[Record], units: &mut Vec<Unit>) {
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (at, record) in records.iter().enumerate() {
        let begins = matches!(record, Record::Marker(m) if m.begin);
        if let Record::Marker(m) = record {
            if !m.begin && depth == 0 && start.is_none() {
                if let Some(last) = units.last_mut().filter(|u| u.list == list) {
                    last.records.end = at + 1;
                }
                continue;
            }
        }
        let from = *start.get_or_insert(at);
        match record {
            Record::Marker(m) if m.begin => depth += 1,
            Record::Marker(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && !begins {
            units.push(Unit {
                list,
                records: from..at + 1,
            });
            start = None;
        }
    }
    if let Some(from) = start {
        units.push(Unit {
            list,
            records: from..records.len(),
        });
    }
}

/// A target's mark in its cursors: FNV-1a of its text, as given.
fn mark(target: &str) -> u32 {
    target
        .bytes()
        .fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

/// The cursor of the page starting at unit `at` of `target` at `version`.
pub(super) fn cursor(version: u64, target: &str, at: usize) -> String {
    format!("w{version}.{:08x}.{at}", mark(target))
}

/// Where a page starts: `valid`'s start for an empty cursor; refused for a cursor this tool
/// did not give for `target`, one of another version than `version`, or one outside
/// `valid` (past the end), each with `first` (the first page's call) as the way out.
///
/// # Errors
/// `invalid_arguments` for a cursor not given for this target, or past the end; `refused`
/// for one of another version.
pub(super) fn start(
    given: &str,
    target: &str,
    version: u64,
    valid: Range<usize>,
    first: &TryCall,
) -> Result<usize, ToolError> {
    if given.is_empty() {
        return Ok(valid.start);
    }
    let refuse = |kind, message: String| ToolError::refusal(kind, message, WayOut::call(first.clone())).at("cursor");
    let parsed = given.strip_prefix('w').and_then(|rest| {
        let mut parts = rest.splitn(3, '.');
        let of = parts.next()?.parse::<u64>().ok()?;
        let marked = u32::from_str_radix(parts.next()?, 16).ok()?;
        let at = parts.next()?.parse::<usize>().ok()?;
        Some((of, marked, at))
    });
    let Some((of, _, at)) = parsed.filter(|(_, marked, _)| *marked == mark(target)) else {
        return Err(refuse(
            Refusal::InvalidArguments,
            format!(
                "cursor {} is not one this tool gave for target {}; start from the first page (cursor \"\")",
                repr_str(given),
                repr_str(target)
            ),
        ));
    };
    if of != version {
        return Err(refuse(
            Refusal::Refused,
            format!(
                "cursor {} is of version {of}; the document changed and is at version {version} now: start from the first page (cursor \"\")",
                repr_str(given)
            ),
        ));
    }
    if !valid.contains(&at) && !(valid.is_empty() && at == valid.start) {
        return Err(refuse(
            Refusal::InvalidArguments,
            format!(
                "cursor {} is past the end; start from the first page (cursor \"\")",
                repr_str(given)
            ),
        ));
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::{cursor, start};
    use ooxml_tools::TryCall;

    fn first() -> TryCall {
        TryCall {
            tool: "word_inspect".into(),
            arguments: serde_json::Map::new(),
            fill: Vec::new(),
        }
    }

    #[test]
    fn a_cursor_names_its_unit_and_is_refused_elsewhere() {
        let given = cursor(7, "body", 12);
        assert_eq!(start(&given, "body", 7, 0..20, &first()).unwrap_or(0), 12);
        assert_eq!(start("", "body", 7, 0..0, &first()).unwrap_or(1), 0);
        assert_eq!(start("", "body", 7, 5..9, &first()).unwrap_or(1), 5);
        let stale = start(&given, "body", 8, 0..20, &first()).unwrap_err().to_json();
        assert_eq!(stale["code"], "refused", "{stale}");
        let other = start(&given, "p:1", 7, 0..20, &first()).unwrap_err().to_json();
        assert_eq!(other["code"], "invalid_arguments", "{other}");
        let past = start(&given, "body", 7, 0..12, &first()).unwrap_err().to_json();
        assert_eq!(past["code"], "invalid_arguments", "{past}");
        assert!(start("c12", "body", 7, 0..20, &first()).is_err());
    }
}
