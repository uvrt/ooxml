//! Owns: a page of an application's paged bulk read of a workbook's cells (round 69, PR3:
//! xlsx-agent's `read_rows`, [`rows_page`]): `xlsx_read`'s target read as `xlsx_read` reads it
//! (the same [`Found`], tables, key sets, columns picked, cells withheld from the model,
//! formulas withheld, declared columns' rules), a page of a number of rows rather than of a
//! reply's characters: every cell whole, no text cut or given in parts. The rows as typed
//! values ([`RowsForm::Values`], decoded from each cell as it is read, one row held at a
//! time besides the page), or as `xlsx_read` gives each cell, with the page's data around
//! them as `xlsx_read`'s ([`RowsForm::Cells`]).
//!
//! Must not: change the workbook, or give a cell withheld from the model.

use super::calculate::{cut, listed, Calculating, BATCH};
use super::found::Found;
use super::page::{given, Giving, ReadValue};
use super::size::{cursor_at, At};
use super::PageRows as PagedRows;
use super::{
    address_error, again, annotations, covered, head, held, past_values, read_error, rows_for_cells, Held, Page,
};
use super::{MIN_CHARS, TEXT_SHOWN};
use crate::args::XlsxRead;
use crate::call::BookCall;
use ooxml_sheets::address::{column_letters, parse_address, Address, DATASET_PREFIX};
use ooxml_sheets::book::Cache;
use ooxml_sheets::calculated::Serving;
use ooxml_sheets::cells::{read_area_rows, CellData, TypedCell};
use ooxml_sheets::clean::UNMATCHED;
use ooxml_sheets::source::{SourceError, Uncalculable, Uncalculated};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::rows::{Clock, Counted, Day, PageRows, RowValue, RowsForm, RowsPage};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// The page of `args`' target from its row `first` (from 0), at most `rows` rows, in `form`,
/// and where the next page starts (`None`: this is the last).
///
/// # Errors
/// What `xlsx_read` refuses of the target; a dataset (`d:`), which `xlsx_read` reads.
pub fn rows_page(
    call: &BookCall<'_>,
    args: &XlsxRead,
    first: usize,
    rows: usize,
    form: RowsForm,
) -> Result<(RowsPage, Option<usize>), ToolError> {
    if args.target.starts_with(DATASET_PREFIX) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "{}: a bulk read reads a workbook's cells; a dataset is read with xlsx_read",
                args.target
            ),
            WayOut::one(Value::from("xlsx_read")),
        )
        .at("target"));
    }
    if args.sources == Some(true) {
        return Err(again(
            call.asked(),
            Refusal::InvalidArguments,
            "sources works on a dataset (d:) only; a bulk read gives each cell its own address: read it without sources",
            "sources",
        ));
    }
    let address = parse_address(&args.target).map_err(address_error)?;
    let cells_only = args.cells_only == Some(true);
    let held = held(call, &address).map(|(table, rows)| Held {
        table,
        rows,
        cells: (!cells_only).then(|| args.target.clone()),
    });
    let address = match &held {
        Some(held) if !cells_only => Address::Table(held.rows.clone()),
        _ => address,
    };
    let found = Found::of(call, &address, args)?.calculating(Calculating::renewing(call));
    let reading = Reading {
        call,
        args,
        found: &found,
        held: held.as_ref(),
        first,
    };
    reading.page(rows, form)
}

/// One page's read of `found`.
struct Reading<'r, 'c> {
    call: &'r BookCall<'c>,
    args: &'r XlsxRead,
    found: &'r Found<'c>,
    held: Option<&'r Held>,
    first: usize,
}

impl Reading<'_, '_> {
    fn page(&self, limit: usize, form: RowsForm) -> Result<(RowsPage, Option<usize>), ToolError> {
        let (call, args, found) = (self.call, self.args, self.found);
        let opening = self.first == 0;
        let mut out = RowsPage {
            first_row: self.first + 1,
            columns: columns(found),
            rows: PageRows::Values(Vec::new()),
            formulas: (args.formulas == Some(true)).then(Vec::new),
            version: call.version,
            warnings: Vec::new(),
            withheld: Counted::default(),
            formula_withheld: Counted::default(),
            cleaned: Counted::default(),
            unmatched: Counted::default(),
            calculated: Counted::default(),
            not_calculated: Vec::new(),
            more_not_calculated: 0,
            data: None,
            next_cursor: None,
        };
        if opening {
            out.warnings.clone_from(&found.notes);
            out.warnings
                .extend(self.held.and_then(|held| rows_for_cells(call, held)));
        }
        let wanted = |n: Option<i64>| n.and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
        let chars = wanted(args.max_chars)
            .unwrap_or(call.limits.result_chars)
            .min(call.limits.result_chars)
            .max(MIN_CHARS);
        let (mut data, _) = head(call, args, found, (chars, opening), self.held)?;
        // the rows' place: the page's rows are given beside its data
        data.insert("rows".into(), Value::Null);
        let annotations = annotations(call, args, found)?;
        let beyond = past_values(call, args, found, &annotations, opening)?;
        if found.area.is_none() && found.rows.as_ref().is_none_or(Vec::is_empty) {
            beyond.give(&mut data);
            out.data = (form == RowsForm::Cells).then_some(data);
            out.rows = empty(form);
            return Ok((out, None));
        }
        let page = Page::of(found, self.first, limit.max(1));
        let withheld = found.withheld(call);
        let giving = Giving {
            withheld: &withheld,
            formulas: args.formulas == Some(true),
            annotations: &annotations,
        };
        let cap = wanted(args.text_chars).or(if page.single { None } else { Some(TEXT_SHOWN) });
        let mut taken = Taken::new(form, out.formulas.is_some());
        if !self.typed(&page, &withheld, &mut taken, &mut out)? {
            page.each_row(call, args, found, &mut |row| {
                taken.row(&row, &giving, cap, &mut out);
                true
            })?;
        }
        let shown = taken.rows.len();
        out.rows = taken.rows;
        out.formulas = taken.formulas;
        out.not_calculated = listed(&taken.why);
        out.more_not_calculated = taken.why.more;
        let next = page.next.map(|n| self.first + n);
        out.next_cursor = next.map(|row| cursor_at(&found.token, At::row(row)));
        if form == RowsForm::Cells {
            self.data(&mut data, &out, &covered(found, &page.areas, shown), next)?;
            beyond.give(&mut data);
            out.data = Some(data);
        }
        Ok((out, next))
    }

    /// The page's data as `xlsx_read` places it, `covered` being what its rows cover: the rows'
    /// place, the counts (the page's: the reader gives the whole read's), the extras over the
    /// rows given, the cut that says more follow.
    fn data(
        &self,
        data: &mut serde_json::Map<String, Value>,
        out: &RowsPage,
        covered: &[Area],
        next: Option<usize>,
    ) -> Result<(), ToolError> {
        if out.cleaned.count > 0 {
            data.insert("cleaned".into(), out.cleaned.to_json());
        }
        if out.unmatched.count > 0 {
            data.insert(UNMATCHED.into(), out.unmatched.to_json());
        }
        let merges = self.args.merges == Some(true);
        data.extend(self.found.extras(self.call, covered, merges)?);
        if !out.not_calculated.is_empty() {
            data.insert("not_calculated".into(), Value::from(out.not_calculated.clone()));
        }
        let mut left = serde_json::Map::new();
        if let Some(row) = next {
            let (total, _) = self.found.extent();
            left.insert("rows".into(), Value::from(total.saturating_sub(row)));
        }
        cut(&mut left, out.more_not_calculated);
        if !left.is_empty() {
            data.insert("cut".into(), Value::Object(left));
        }
        Ok(())
    }
}

impl Reading<'_, '_> {
    /// A sheet's area read as values without formulas, each cell typed as it is read (no
    /// cell made as a read gives it first): whether the page was read so.
    fn typed(
        &self,
        page: &Page,
        withheld: &[(String, Vec<Area>)],
        taken: &mut Taken,
        out: &mut RowsPage,
    ) -> Result<bool, ToolError> {
        let (PageRows::Values(rows), None, PagedRows::Area(area)) = (&mut taken.rows, &taken.formulas, &page.rows)
        else {
            return Ok(false);
        };
        let Some((sheet, written)) = self.found.sheet_read().filter(|_| self.found.pick.is_none()) else {
            return Ok(false);
        };
        let hidden: &[Area] = withheld
            .iter()
            .find(|(w, _)| w == written)
            .map_or(&[], |(_, areas)| areas.as_slice());
        let call = self.call;
        let mut asking = Asking {
            calculating: Calculating::renewing(call),
            cells: Vec::new(),
        };
        let mut failed = None;
        read_area_rows(call.book, sheet, *area, call.settings, &mut |cells, _| {
            if !cells.is_empty() {
                let place = rows.len();
                let row = cells
                    .into_iter()
                    .enumerate()
                    .map(|(at, cell)| {
                        if hidden.iter().any(|a| inside(*a, cell.cell)) {
                            out.withheld.add(&cell.address);
                            RowValue::Blank
                        } else if Serving::wants(&cell) {
                            asking.cells.push(((place, at), cell));
                            RowValue::Blank // until it is calculated
                        } else {
                            typed(cell)
                        }
                    })
                    .collect();
                rows.push(row);
                if asking.cells.len() >= BATCH {
                    failed = asking.give(call, rows, &mut taken.why, out).err();
                }
            }
            failed.is_none()
        })
        .map_err(|e| read_error(call, SourceError::from(e)))?;
        match failed {
            Some(error) => Err(error),
            None => asking.give(call, rows, &mut taken.why, out).map(|()| true),
        }
    }
}

/// The cells of a page's rows that ask for their calculated values, each at its place in them.
struct Asking<'c> {
    calculating: Calculating<'c>,
    cells: Vec<((usize, usize), TypedCell)>,
}

impl Asking<'_> {
    /// Those met so far calculated and put in their places in `rows`: one that is not, as saved,
    /// and said in `why`.
    fn give(
        &mut self,
        call: &BookCall<'_>,
        rows: &mut [Vec<RowValue>],
        why: &mut Uncalculated,
        out: &mut RowsPage,
    ) -> Result<(), ToolError> {
        let cells = self.cells.iter_mut().map(|(_, cell)| cell);
        for (at, reason) in self.calculating.serve(call, cells)? {
            if let Some((_, cell)) = self.cells.get(at) {
                why.count(Uncalculable::of(&reason, &cell.address, cell.v != CellData::Blank));
            }
        }
        for ((row, at), cell) in self.cells.drain(..) {
            if cell
                .formula
                .as_ref()
                .is_some_and(|f| matches!(f.cache, Cache::Calculated(_)))
            {
                out.calculated.add(&cell.address);
            }
            if let Some(slot) = rows.get_mut(row).and_then(|row| row.get_mut(at)) {
                *slot = typed(cell);
            }
        }
        Ok(())
    }
}

/// Whether `cell` is inside `area`.
fn inside(area: Area, cell: Cell) -> bool {
    (area.first.row..=area.last.row).contains(&cell.row)
        && (area.first.column..=area.last.column).contains(&cell.column)
}

/// A cell as the sheet holds it, typed, as [`row_value`] types what a read gives of it.
fn typed(cell: TypedCell) -> RowValue {
    match cell.v {
        CellData::Blank => RowValue::Blank,
        CellData::Bool(b) => RowValue::Bool(b),
        CellData::Float(f) => RowValue::Float(f),
        #[allow(clippy::cast_precision_loss)] // as a read gives a number past i64: a float
        CellData::Integer(n) => i64::try_from(n).map_or(RowValue::Float(n as f64), RowValue::Int),
        CellData::Text(text) => text_value(text, cell.t.as_str()),
    }
}

fn empty(form: RowsForm) -> PageRows {
    match form {
        RowsForm::Values => PageRows::Values(Vec::new()),
        RowsForm::Cells => PageRows::Cells(Vec::new()),
    }
}

/// The target's columns: a table's names, else the sheet's column letters.
fn columns(found: &Found<'_>) -> Vec<String> {
    if let Some(names) = &found.columns {
        return match &found.pick {
            Some(pick) => pick.iter().filter_map(|p| names.get(*p).cloned()).collect(),
            None => names.clone(),
        };
    }
    found.area.map_or_else(Vec::new, |area| {
        (area.first.column..=area.last.column)
            .filter_map(|c| column_letters(c).ok())
            .collect()
    })
}

/// The rows a page took so far.
struct Taken {
    rows: PageRows,
    formulas: Option<Vec<Vec<Option<String>>>>,
    /// Why formula cells of theirs are not calculated.
    why: Uncalculated,
}

impl Taken {
    fn new(form: RowsForm, formulas: bool) -> Taken {
        Taken {
            rows: empty(form),
            formulas: formulas.then(Vec::new),
            why: Uncalculated::default(),
        }
    }

    /// `row`'s cells taken, as the page's form gives them; what is counted of them counted in
    /// `out`. A row with no cell (none picked) is not given, as `xlsx_read` gives none.
    fn row(&mut self, row: &[ReadValue], giving: &Giving<'_>, cap: Option<usize>, out: &mut RowsPage) {
        if row.is_empty() {
            return;
        }
        for value in row {
            if value.cleaned {
                out.cleaned.add(value.a());
                if value.unmatched {
                    out.unmatched.add(value.a());
                }
            }
            match &value.why {
                Some(why) if !giving.hides(value) => {
                    let old = value.json.get("v").is_some_and(|v| !v.is_null());
                    self.why.count(Uncalculable::of(why, value.a(), old));
                }
                None if value.calculated && !giving.hides(value) => out.calculated.add(value.a()),
                _ => {}
            }
        }
        match &mut self.rows {
            PageRows::Cells(rows) => {
                rows.push(
                    row.iter()
                        .map(|value| Value::Object(given(value, giving, cap).0))
                        .collect(),
                );
            }
            PageRows::Values(rows) => {
                let mut texts = Vec::new();
                let values = row
                    .iter()
                    .map(|value| {
                        let hidden = giving.hides(value);
                        if hidden {
                            out.withheld.add(value.a());
                        } else if value.formula_withheld && self.formulas.is_some() {
                            out.formula_withheld.add(value.a());
                        }
                        texts.push(value.formula_text.clone().filter(|_| !hidden));
                        if hidden {
                            RowValue::Blank
                        } else {
                            row_value(value.json.get("v"), value.json.get("t").and_then(Value::as_str))
                        }
                    })
                    .collect();
                rows.push(values);
                if let Some(formulas) = &mut self.formulas {
                    formulas.push(texts);
                }
            }
        }
    }
}

/// A cell's value `v` of type `t`, as a read gives them, typed: a date, a time or a date and
/// time read from its ISO 8601 text (a day no calendar has, 1900-02-29, as its text).
pub(crate) fn row_value(v: Option<&Value>, t: Option<&str>) -> RowValue {
    match v {
        None | Some(Value::Null) => RowValue::Blank,
        Some(Value::Bool(b)) => RowValue::Bool(*b),
        Some(Value::Number(n)) => n
            .as_i64()
            .map_or_else(|| RowValue::Float(n.as_f64().unwrap_or(f64::NAN)), RowValue::Int),
        Some(Value::Array(items)) => RowValue::List(
            items
                .iter()
                .map(|i| i.as_str().unwrap_or_default().to_owned())
                .collect(),
        ),
        Some(Value::Object(_)) => RowValue::Blank,
        Some(Value::String(text)) => text_value(text.clone(), t.unwrap_or_default()),
    }
}

/// A text of type `t`: an error's code, a date, a time, a date and time read from its ISO
/// 8601 text (a day no calendar has as its text), else the text.
fn text_value(text: String, t: &str) -> RowValue {
    let typed = match t {
        "error" => return RowValue::Error(text),
        "date" => day(&text).map(RowValue::Date),
        "datetime" => text
            .split_once('T')
            .and_then(|(d, c)| Some(RowValue::DateTime(day(d)?, clock(c)?))),
        "time" => clock(&text)
            .map(RowValue::Time)
            .or_else(|| duration(&text).map(RowValue::Duration)),
        _ => None,
    };
    typed.unwrap_or(RowValue::Text(text))
}

/// `yyyy-mm-dd`, a day the calendar has.
fn day(text: &str) -> Option<Day> {
    let mut parts = text.splitn(3, '-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    ((1..=9999).contains(&year) && (1..=last).contains(&day)).then_some(Day { year, month, day })
}

/// `hh:mm:ss`, with `.mmm` where there are milliseconds.
fn clock(text: &str) -> Option<Clock> {
    let (whole, milli) = text.split_once('.').unwrap_or((text, "0"));
    let mut parts = whole.splitn(3, ':');
    let hour: u8 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next()?.parse().ok()?;
    let second: u8 = parts.next()?.parse().ok()?;
    let milli: u16 = milli.parse().ok()?;
    (hour < 24 && minute < 60 && second < 60 && milli < 1000).then_some(Clock {
        hour,
        minute,
        second,
        milli,
    })
}

/// An elapsed time, `PT{h}H{m}M{s}S` (seconds with up to three decimals), in milliseconds.
fn duration(text: &str) -> Option<i64> {
    let rest = text.strip_prefix("PT")?.strip_suffix('S')?;
    let (hours, rest) = rest.split_once('H')?;
    let (minutes, seconds) = rest.split_once('M')?;
    let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if fraction.len() > 3 {
        return None;
    }
    let milli: i64 = format!("{fraction:0<3}").parse().ok()?;
    let seconds = hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60 + whole.parse::<i64>().ok()?;
    seconds.checked_mul(1000)?.checked_add(milli)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_are_typed_from_what_a_read_gives() {
        let typed = |v: Value, t: &str| row_value(Some(&v), Some(t));
        assert_eq!(typed(json!(null), "blank"), RowValue::Blank);
        assert_eq!(typed(json!(3), "number"), RowValue::Int(3));
        assert_eq!(typed(json!(2.5), "number"), RowValue::Float(2.5));
        assert_eq!(typed(json!(true), "bool"), RowValue::Bool(true));
        assert_eq!(typed(json!("#N/A"), "error"), RowValue::Error("#N/A".into()));
        assert_eq!(typed(json!("x"), "text"), RowValue::Text("x".into()));
        assert_eq!(
            typed(json!(["a", "b"]), "list"),
            RowValue::List(vec!["a".into(), "b".into()])
        );
        let day = Day {
            year: 2026,
            month: 1,
            day: 5,
        };
        assert_eq!(typed(json!("2026-01-05"), "date"), RowValue::Date(day));
        let clock = Clock {
            hour: 9,
            minute: 30,
            second: 15,
            milli: 250,
        };
        assert_eq!(
            typed(json!("2026-01-05T09:30:15.250"), "datetime"),
            RowValue::DateTime(day, clock)
        );
        assert_eq!(typed(json!("09:30:15.250"), "time"), RowValue::Time(clock));
        assert_eq!(typed(json!("PT36H0M1.5S"), "time"), RowValue::Duration(129_601_500));
        // 1900-02-29, which the 1900 date system has and no calendar does, stays text
        assert_eq!(typed(json!("1900-02-29"), "date"), RowValue::Text("1900-02-29".into()));
        assert_eq!(typed(json!(i64::MAX), "number"), RowValue::Int(i64::MAX));
        assert_eq!(typed(json!(u64::MAX), "number"), RowValue::Float(u64::MAX as f64));
    }
}
