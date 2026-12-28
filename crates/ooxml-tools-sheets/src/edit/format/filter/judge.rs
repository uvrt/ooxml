//! Owns: a filter's criteria as they are written, the rows they keep, and the one refusal for the
//! rows Excel is not known to keep or hide alike everywhere.
//!
//! Must not: read or write the workbook.

use super::{header_of_column, label, Column, Place, Problems, Reading, Wanted};
use ooxml_sheets::address::format_cell;
use ooxml_sheets::filter::{bool_text, parse_day, same, Criterion, Day, Doubt, Letters, Shown};
use serde_json::{Map, Value};

/// The most cells a refusal of a comparison names.
const MAX_NAMED: usize = 3;

/// The criteria to write, and what they keep.
pub(super) struct Judged {
    pub(super) columns: Vec<(u32, Criterion)>,
    /// The values given that no cell shows, by header.
    pub(super) unmatched: Map<String, Value>,
    /// Whether each row below the header passes.
    pub(super) kept: Vec<bool>,
}

/// The criteria for `wanted` over the cells read, and the rows they keep.
pub(super) fn judge(
    place: &Place<'_>,
    wanted: &[Wanted],
    reading: &Reading,
    letters: Letters,
    problems: &mut Problems,
) -> Judged {
    let (columns, unmatched) = criteria(wanted, reading);
    let kept = kept(place, &columns, reading, letters, problems);
    Judged {
        columns,
        unmatched,
        kept,
    }
}

/// Which rows the criteria keep. A row is in doubt only where a criterion Excel is not known to
/// answer one way decides it, not where another column's leaves it out: those are refused
/// together, with how many there are and the way that works.
fn kept(
    place: &Place<'_>,
    columns: &[(u32, Criterion)],
    reading: &Reading,
    letters: Letters,
    problems: &mut Problems,
) -> Vec<bool> {
    let rows = place.area.rows().saturating_sub(1) as usize;
    let mut kept = Vec::with_capacity(rows);
    let mut unsure: Vec<(u32, usize)> = Vec::new();
    let mut first = None;
    for (row, at) in (place.area.first.row + 1..).zip(0..rows) {
        let mut passes = true;
        let mut doubt = None;
        for ((column, criterion), read) in columns.iter().zip(&reading.columns) {
            match read
                .cells
                .get(at)
                .map_or(Ok(false), |cell| criterion.passes(cell, letters))
            {
                Ok(true) => {}
                Ok(false) => {
                    passes = false;
                    break;
                }
                Err(why) => doubt = doubt.or(Some((*column, why))),
            }
        }
        if let Some((column, why)) = doubt.filter(|_| passes) {
            unsure.push((row, column as usize));
            first = first.or(Some((column, why)));
        }
        kept.push(passes);
    }
    if let Some((column, why)) = first {
        let sheet = label(place.target.sheet);
        let named: Vec<String> = unsure
            .iter()
            .take(MAX_NAMED)
            .map(|(row, at)| {
                let column = place.area.first.column + u32::try_from(*at).unwrap_or(0);
                format_cell(&sheet, *row, column)
            })
            .collect();
        let header = header_of_column(place, column);
        problems.add(
            "filter_unmeasured",
            named.first().map_or("target", String::as_str),
            format!(
                "{} of {rows} rows ({}{}) are not known to be kept or hidden alike in every Excel: {}. Give the texts to keep as the cells hold them: {}",
                unsure.len(),
                named.join(", "),
                if unsure.len() > named.len() { ", ..." } else { "" },
                doubted(why),
                serde_json::json!({"column": header, "values": ["...", "..."]})
            ),
        );
    }
    kept
}

/// Why a comparison is in doubt, as a refusal says it.
fn doubted(why: Doubt) -> String {
    match why {
        Doubt::Character(c) => format!("Excel's order for the character {c:?} is not measured"),
        Doubt::Marks => "two different marks decide, which Excel for Windows and for Mac order differently".into(),
        Doubt::Hyphen => "a hyphen, dash or apostrophe decides, which Excel for Windows passes over".into(),
        Doubt::Accents => {
            "an accented letter decides, whose place in the order depends on the language and the system Excel runs in"
                .into()
        }
        Doubt::Alike => {
            "the texts are alike but for two letters written as one (ae, th, aa), or a no-break space".into()
        }
    }
}

/// Each column's criterion as written, and the values given that no cell of it shows (by
/// header).
fn criteria(wanted: &[Wanted], reading: &Reading) -> (Vec<(u32, Criterion)>, Map<String, Value>) {
    let mut columns = Vec::new();
    let mut unmatched = Map::new();
    for (want, read) in wanted.iter().zip(&reading.columns) {
        let (criterion, missing) = written(want, read);
        if !missing.is_empty() {
            unmatched.insert(want.header.clone(), Value::from(missing));
        }
        columns.push((want.at, criterion));
    }
    (columns, unmatched)
}

/// The criterion written for `want` over its column's cells, and the values no cell matched:
/// a value list's texts as given (as Excel writes them), a day where the value is a date and
/// the column holds dates.
fn written(want: &Wanted, read: &Column) -> (Criterion, Vec<Value>) {
    if let Some((first, second, or)) = &want.custom {
        return (
            Criterion::Custom {
                first: first.clone(),
                second: second.clone(),
                or: *or,
            },
            Vec::new(),
        );
    }
    let values = want.values.clone().unwrap_or_default();
    let has_dates = read
        .cells
        .iter()
        .any(|c| matches!(c, Shown::Number { day: Some(_), .. }));
    let mut texts: Vec<String> = Vec::new();
    let mut days: Vec<Day> = Vec::new();
    let mut blanks = false;
    let mut missing = Vec::new();
    for value in values {
        if value.trim().is_empty() {
            blanks = true;
            if !read.cells.iter().any(Shown::is_blank) {
                missing.push(Value::from(value));
            }
            continue;
        }
        if has_dates {
            if let Some(day) = parse_day(&value) {
                if !days.contains(&day) {
                    days.push(day);
                }
                if !read
                    .cells
                    .iter()
                    .any(|c| matches!(c, Shown::Number { day: Some(d), .. } if *d == day))
                {
                    missing.push(Value::from(value));
                }
                continue;
            }
        }
        let seen = read.cells.iter().any(|c| match c {
            Shown::Text(t) => same(t, &value) == Ok(true),
            Shown::Bool(b) => same(bool_text(*b), &value) == Ok(true),
            Shown::Number { text, day: None, .. } => same(text, &value) == Ok(true),
            _ => false,
        });
        if !seen {
            missing.push(Value::from(value.clone()));
        }
        // written as given, as Excel writes a value list (measured)
        if !texts.iter().any(|t| same(t, &value) == Ok(true)) {
            texts.push(value);
        }
    }
    (Criterion::Values { texts, blanks, days }, missing)
}
