//! Owns: fills (xlsx-agent 0.1.43's `fill.fills`, `filled_table`, `_taken` and `Filled`): a
//! column's blank cells given the value of another column of the same row, each filled
//! value with the cells it came from and marked with that column.
//!
//! - **Which cells.** A cell of `column` is filled when it is blank (no value, or text of no
//!   characters) and the same row's `from` cell has a value. A fill never overwrites. A
//!   `from` cell that is blank, an error or a formula without a cached value fills nothing:
//!   the cell is counted `unfilled` by that reason.
//! - **coerce** (`number`, `date`): a value of that type is taken as it is; text the reader
//!   flags as a number or date stored as text as that number or date (a dataset's text whose
//!   locale is not known, no workbook read, as en-US reads it); any other value fills nothing
//!   (`wrong_type`). Without `coerce` a value is filled as it is.
//! - **Several fills** apply in order, each to the rows as the ones before left them; a fill
//!   from a filled cell carries its sources and its mark.
//! - **Provenance.** A filled value's sources are its `from` cell's; it is named by the blank
//!   cell, and marked with the column it came from.
//!
//! Must not: overwrite a value; name a cell's value in an error.

use super::join::Joined;
use super::pass::{counted, Numeral, Read};
use super::plan::{DeriveError, Stop};
use super::rows::RowsTable;
use crate::args::{DeriveFill, DeriveFillCoerce};
use ooxml_base::pystr::casefold;
use ooxml_sheets::cells::{text_date, text_number, ReadSettings};
use ooxml_tools::ArgEnum;
use serde_json::{Map, Value};

use super::super::query::Count;

/// The most fills in one derive.
const MAX_FILLS: usize = 20;

/// Why a blank cell was left blank (its `from` cell's), in the order the reply lists them.
const UNFILLED: [&str; 4] = ["blank", "error", "no_cached_value", "wrong_type"];

/// One fill as the caller gave it, its placeholders dropped.
pub(super) struct Wanted<'a> {
    pub(super) column: &'a str,
    pub(super) from: &'a str,
    pub(super) coerce: Option<DeriveFillCoerce>,
}

/// One fill planned: the offsets of the column filled and of the one it takes.
pub(super) struct Planned<'a> {
    wanted: &'a Wanted<'a>,
    target: usize,
    source: usize,
}

/// What one fill did (0.1's `Filled`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Filled {
    column: String,
    source: String,
    coerce: Option<&'static str>,
    filled: Count,
    coerced: Count,
    unfilled: Vec<(&'static str, Count)>,
    note: Option<String>,
}

impl Filled {
    /// As the reply gives it (0.1's `Filled.as_dict`).
    pub(super) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("column".into(), Value::from(self.column.as_str()));
        out.insert("from".into(), Value::from(self.source.as_str()));
        if let Some(coerce) = self.coerce {
            out.insert("coerce".into(), Value::from(coerce));
        }
        out.insert("filled".into(), self.filled.json());
        if self.coerced.count > 0 {
            out.insert("coerced".into(), self.coerced.json());
        }
        if !self.unfilled.is_empty() {
            let unfilled = self.unfilled.iter().map(|(k, c)| ((*k).to_owned(), c.json())).collect();
            out.insert("unfilled".into(), Value::Object(unfilled));
        }
        if let Some(note) = &self.note {
            out.insert("note".into(), Value::from(note.as_str()));
        }
        Value::Object(out)
    }
}

fn bad(message: impl Into<String>) -> DeriveError {
    DeriveError::new("bad_fill", message, "fill")
}

/// The caller's fills (0.1's `fills`): the entries a strict call sends as placeholders
/// (neither column nor from) dropped.
///
/// # Errors
/// An entry with one of column and from; more than [`MAX_FILLS`].
pub(super) fn wanted(fill: Option<&[DeriveFill]>) -> Result<Vec<Wanted<'_>>, Stop> {
    let mut out = Vec::new();
    for (n, item) in fill.unwrap_or_default().iter().enumerate() {
        match (item.column.is_empty(), item.from_.is_empty()) {
            (true, true) => continue,
            (false, false) => {}
            _ => {
                return Err(bad(format!(
                    "fill[{n}] needs both column (whose blanks are filled) and from (the column of the same row they take), as names: {{column: \"Limit\", from: \"Default limit\"}}"
                ))
                .into())
            }
        }
        out.push(Wanted {
            column: &item.column,
            from: &item.from_,
            coerce: item.coerce,
        });
    }
    if out.len() > MAX_FILLS {
        return Err(bad(format!("at most {MAX_FILLS} fills in one derive")).into());
    }
    Ok(out)
}

/// The columns a refusal of `name` offers (0.1's `_offset` and `split_table`): the nearest,
/// else the first 50.
pub(super) fn near(columns: &[String], name: &str) -> Vec<String> {
    let names: Vec<&str> = columns.iter().map(String::as_str).collect();
    let near = ooxml_sheets::address::nearest(name, &names);
    if near.is_empty() {
        columns.iter().take(50).cloned().collect()
    } else {
        near
    }
}

/// The columns listed in a refusal: the first 50, comma-separated.
pub(super) fn listed(columns: &[String]) -> String {
    columns
        .iter()
        .take(50)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

/// `wanted` planned on the rows' columns, each found by `index`.
///
/// # Errors
/// A column or from no column of the rows is.
pub(super) fn planned<'a>(
    wanted: &'a [Wanted<'a>],
    columns: &[String],
    index: impl Fn(&str) -> Option<usize>,
) -> Result<Vec<Planned<'a>>, Stop> {
    let offset = |name: &str, n: usize, key: &str| {
        index(name).ok_or_else(|| {
            bad(format!(
                "fill[{n}]'s {key} names a column of the rows filled (after a join, its columns too); there are {}: {}",
                columns.len(),
                listed(columns)
            ))
            .options(near(columns, name))
        })
    };
    let mut out = Vec::new();
    for (n, w) in wanted.iter().enumerate() {
        out.push(Planned {
            wanted: w,
            target: offset(w.column, n, "column")?,
            source: offset(w.from, n, "from")?,
        });
    }
    Ok(out)
}

/// Whether a value is blank to a fill: no value (not a formula without one), or empty text.
fn is_blank(value: &Read) -> bool {
    (value.t() == "blank" && value.issue() != Some("no_cached_value"))
        || (value.t() == "text" && value.v().as_str() == Some(""))
}

/// What `value` fills with (0.1's `_taken`): its value and type, or why it fills nothing.
/// `settings` the workbook's, `None` for rows no workbook was read for.
fn taken(
    value: &Read,
    coerce: Option<DeriveFillCoerce>,
    settings: Option<&ReadSettings>,
) -> Result<(Value, String), &'static str> {
    if value.issue() == Some("no_cached_value") {
        return Err("no_cached_value");
    }
    if is_blank(value) {
        return Err("blank");
    }
    if value.t() == "error" {
        return Err("error");
    }
    let t = value.t();
    let types: &[&str] = match coerce {
        None => return Ok((value.v().clone(), t.to_owned())),
        Some(DeriveFillCoerce::Number) => &["number", "percent"],
        Some(DeriveFillCoerce::Date) => &["date", "datetime"],
    };
    if types.contains(&t) {
        return Ok((value.v().clone(), t.to_owned()));
    }
    if let (Some(text), "text") = (value.v().as_str(), t) {
        let default = ReadSettings::default();
        match coerce {
            Some(DeriveFillCoerce::Number) => {
                let number = match value.number {
                    Numeral::Own(x) => x,
                    Numeral::Unknown(_) if settings.is_none() => text_number(text, &default),
                    Numeral::Pass if value.issue() == Some("number_as_text") => {
                        text_number(text, settings.unwrap_or(&default))
                    }
                    Numeral::Pass | Numeral::Unknown(_) => None,
                };
                if let Some(number) = number {
                    return Ok((Value::from(number), "number".to_owned()));
                }
            }
            Some(DeriveFillCoerce::Date) if value.issue() == Some("date_as_text") => {
                let dates = ReadSettings {
                    local_dates: true,
                    ..settings.unwrap_or(&default).clone()
                };
                if let Some(shown) = text_date(text, &dates) {
                    let t = if shown.contains('T') { "datetime" } else { "date" };
                    return Ok((Value::from(shown), t.to_owned()));
                }
            }
            _ => {}
        }
    }
    Err("wrong_type")
}

/// The filled value: `given`'s, coerced to `(v, t)`, named by the blank `cell`.
fn filled_value(given: &Read, cell: &Read, (v, t): (Value, String), position: u32) -> Read {
    let mut json = given.json.clone();
    let same = t == given.t();
    json.insert("a".into(), Value::from(cell.a()));
    if !same {
        json.insert("v".into(), v);
        json.insert("t".into(), Value::from(t));
        json.remove("issue");
    }
    if cell.flag("hidden") {
        json.insert("hidden".into(), Value::Bool(true));
    }
    Read {
        json,
        row: position,
        cleaned: given.cleaned,
        unmatched: given.unmatched && same,
        number: given.number,
    }
}

/// `table`'s blank cells filled as `plan` says (0.1's `filled_table` on rows read), in
/// place, with the marks; what each fill did. `joined` what a join did, if one made the
/// rows (a note names its renamed column); `settings` as for [`taken`].
pub(super) fn fill(
    table: &mut RowsTable,
    plan: &[Planned<'_>],
    joined: Option<&Joined>,
    settings: Option<&ReadSettings>,
) -> Vec<Filled> {
    let mut done = Vec::new();
    for item in plan {
        let column = table.columns.get(item.target).cloned().unwrap_or_default();
        let origin = table.columns.get(item.source).cloned().unwrap_or_default();
        let (mut filled, mut coerced) = (Count::default(), Count::default());
        let mut unfilled: Vec<(&'static str, Count)> = Vec::new();
        let note = (item.target == item.source).then(|| self_note(&column, item.wanted.from, joined));
        if note.is_none() {
            for (i, row) in table.rows.iter_mut().enumerate() {
                let (Some(cell), Some(given)) = (row.get(item.target), row.get(item.source)) else {
                    continue;
                };
                if !is_blank(cell) {
                    continue;
                }
                let position = i + 1;
                let made = match taken(given, item.wanted.coerce, settings) {
                    Ok(made) => made,
                    Err(reason) => {
                        match unfilled.iter_mut().find(|(r, _)| *r == reason) {
                            Some((_, count)) => counted(count, cell.a()),
                            None => {
                                let mut count = Count::default();
                                counted(&mut count, cell.a());
                                unfilled.push((reason, count));
                            }
                        }
                        continue;
                    }
                };
                if made.1 != given.t() {
                    counted(&mut coerced, cell.a());
                }
                counted(&mut filled, cell.a());
                let value = filled_value(given, cell, made, u32::try_from(position).unwrap_or(u32::MAX));
                if let Some(slot) = row.get_mut(item.target) {
                    *slot = value;
                }
                if let Some(held) = table.sources.get_mut(i) {
                    if let Some(from) = held.get(item.source).cloned() {
                        if let Some(slot) = held.get_mut(item.target) {
                            *slot = from;
                        }
                    }
                }
                let mark = table
                    .marks
                    .get(&(position, item.source))
                    .cloned()
                    .unwrap_or_else(|| origin.clone());
                table.marks.insert((position, item.target), mark);
            }
        }
        unfilled.sort_by_key(|(r, _)| UNFILLED.iter().position(|u| u == r));
        done.push(Filled {
            column,
            source: origin,
            coerce: item.wanted.coerce.map(|c| c.as_str()),
            filled,
            coerced,
            unfilled,
            note,
        });
    }
    done
}

/// The note of a fill from its own column: and, after a join, which joined column the
/// caller may have meant.
fn self_note(column: &str, from: &str, joined: Option<&Joined>) -> String {
    let mut note = format!("{column} is filled from itself (names match case aside): nothing to fill");
    let folded = casefold(from);
    let renamed = joined
        .into_iter()
        .flat_map(|j| j.columns.iter())
        .find(|(name, right)| casefold(right) == folded && name != right);
    if let Some((name, _)) = renamed {
        note.push_str(&format!("; the joined {from} is {name}"));
    }
    note
}

#[cfg(test)]
mod tests {
    // Tests may unwrap and index (docs/architecture/README.md, section 2.5).
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{taken, Numeral, Read};
    use crate::args::DeriveFillCoerce;
    use serde_json::{json, Value};

    fn read(t: &str, v: Value, issue: Option<&str>) -> Read {
        let mut json = json!({"a": "S!A1", "t": t, "v": v});
        if let Some(issue) = issue {
            json["issue"] = Value::from(issue);
        }
        Read {
            json: json.as_object().unwrap().clone(),
            row: 1,
            cleaned: false,
            unmatched: false,
            number: Numeral::Pass,
        }
    }

    #[test]
    fn what_a_value_fills_with_or_why_not() {
        let number = Some(DeriveFillCoerce::Number);
        assert_eq!(taken(&read("blank", Value::Null, None), None, None), Err("blank"));
        assert_eq!(taken(&read("text", json!(""), None), None, None), Err("blank"));
        assert_eq!(
            taken(&read("blank", Value::Null, Some("no_cached_value")), None, None),
            Err("no_cached_value")
        );
        assert_eq!(taken(&read("error", json!("#N/A"), None), None, None), Err("error"));
        assert_eq!(taken(&read("text", json!("x"), None), None, None).unwrap().1, "text");
        assert_eq!(taken(&read("bool", json!(true), None), number, None), Err("wrong_type"));
        // a dataset's text whose locale is not known is read as en-US reads it, with no workbook
        let of = |text: &str, number| Read {
            number,
            ..read("text", json!(text), None)
        };
        for (text, x) in [("3", 3.0), ("2.333", 2.333), ("1,234", 1234.0)] {
            let value = of(text, Numeral::Unknown(None));
            assert_eq!(taken(&value, number, None).unwrap().0, json!(x), "{text}");
        }
        assert_eq!(
            taken(&of("1,5", Numeral::Unknown(None)), number, None),
            Err("wrong_type")
        );
        // one whose locale is known, as that reads it
        let own = of("1,5", Numeral::Own(Some(1.5)));
        assert_eq!(taken(&own, number, None).unwrap().0, json!(1.5));
        let settings = ooxml_sheets::cells::ReadSettings::default();
        assert_eq!(
            taken(&read("text", json!("3"), None), number, Some(&settings)),
            Err("wrong_type")
        );
        let flagged = read("text", json!("3"), Some("number_as_text"));
        assert_eq!(taken(&flagged, number, Some(&settings)).unwrap().1, "number");
    }
}
