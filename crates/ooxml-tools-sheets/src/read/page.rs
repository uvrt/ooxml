//! Owns: a page of `xlsx_read` as 0.1 filled it: each cell as the result gives it
//! ([`ReadValue`], 0.1's `Value.as_dict`), its texts cut at the page's length ([`given`],
//! `_cell`), a first cell too big for the page cut until it fits (`_fit`), and the rows
//! filled within a budget of characters, a row too wide split ([`fill`], `_page`); what the
//! page left out of its texts ([`text_cut`]).
//!
//! Must not: read a workbook: the values come read.

use super::annotate::Annotations;
use super::size::size;
use ooxml_sheets::cells::{looks_like_date, looks_like_number, CellData, ReadSettings, TypedCell, ValueType};
use ooxml_sheets::clean::{Cleaned, UNMATCHED};
use ooxml_sheets::source::CleanedValue;
use ooxml_sheets::{Area, Cell};
use serde_json::{Map, Value};

/// Room left in a page for what the dispatcher adds to the envelope (version, warnings).
pub(crate) const MARGIN: usize = 400;
/// The most addresses `cut.text` lists, and a count's `first`.
pub(crate) const FIRST: usize = 3;

/// What a read shows of each cell besides its value.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shown {
    /// Its number format's code.
    pub(crate) formats: bool,
    /// A text as Markdown.
    pub(crate) markdown: bool,
}

/// One cell as a read gives it.
#[derive(Debug, Clone)]
pub(crate) struct ReadValue {
    /// Its own sheet, as an address writes it, and its cell.
    pub(crate) place: (String, Cell),
    /// What the result says of it, its texts whole (0.1's `as_dict`).
    pub(crate) json: Map<String, Value>,
    /// Its formula's text, when it has one given.
    pub(crate) formula_text: Option<String>,
    /// Its formula's text is withheld.
    pub(crate) formula_withheld: bool,
    /// A declared column's rule changed it.
    pub(crate) cleaned: bool,
    /// It holds a declared extract's label but no value the pattern found.
    pub(crate) unmatched: bool,
    /// A list given whole, never cut: a dataset's (0.1 held it as a tuple, which its page's
    /// cut, of text and lists, passed by).
    pub(crate) whole: bool,
}

impl ReadValue {
    /// The cell as 0.1 read it in a pass over `window` alone (each sheet's written form and
    /// its cells): a shared formula's cell whose group's first cell is outside it does not
    /// know its group (no `shared_from`, and not `volatile` or `external` by it), as 0.1's
    /// reader only knew the groups whose first cell it had passed.
    pub(crate) fn confined(mut self, window: &[(String, Area)]) -> ReadValue {
        let Some(from) = self.json.get("shared_from").and_then(Value::as_str) else {
            return self;
        };
        let first = from.rsplit_once('!').map_or(from, |(_, cell)| cell);
        let passed = Cell::parse(first).is_ok_and(|first| {
            window
                .iter()
                .any(|(sheet, area)| *sheet == self.place.0 && inside(*area, first))
        });
        if !passed {
            for name in ["shared_from", "volatile", "external"] {
                self.json.remove(name);
            }
        }
        self
    }

    /// The cell's address.
    pub(crate) fn a(&self) -> &str {
        self.json.get("a").and_then(Value::as_str).unwrap_or_default()
    }

    /// `cell` as 0.1 gives it, its number format's code with `formats`, cleaned as `cleaned`
    /// says (a changed text flagged again as the reader flags text, with `settings`); a text
    /// no rule changed given as its `markdown`, when given (0.1's `_as_markdown`).
    pub(crate) fn of(
        cell: &TypedCell,
        place: (String, Cell),
        formats: bool,
        cleaned: Option<CleanedValue<'_>>,
        settings: &ReadSettings,
        markdown: Option<String>,
    ) -> ReadValue {
        let mut json = Map::new();
        let formula = cell.formula.as_ref();
        let (mut v, mut t, mut issue) = (data(&cell.v), cell.t.as_str(), cell.issue.map(|i| i.as_str()));
        let (mut changed, mut unmatched) = (false, false);
        if let Some(rule) = cleaned {
            (changed, unmatched) = (rule.changed, rule.unmatched && rule.value.is_none());
            (v, t, issue) = cleaned_value(cell, &rule, (v, t, issue), settings);
        }
        if let Some(markdown) = markdown.filter(|_| t == ValueType::Text.as_str() && !changed) {
            v = Value::from(markdown);
        }
        json.insert("a".into(), Value::from(cell.address.as_str()));
        json.insert("v".into(), v);
        json.insert("t".into(), Value::from(t));
        if let Some(formula) = formula {
            json.insert("formula".into(), Value::Bool(true));
            let cache = if cell.issue.is_some_and(|i| i.as_str() == "no_cached_value") {
                "absent"
            } else {
                formula.cache.as_read()
            };
            json.insert("cache".into(), Value::from(cache));
        }
        if let Some(issue) = issue {
            json.insert("issue".into(), Value::from(issue));
        }
        if let Some(serial) = cell.serial {
            json.insert("serial".into(), Value::from(serial));
        }
        if formats {
            if let Some(code) = &cell.format {
                json.insert("format".into(), Value::from(&**code));
            }
        }
        if let Some(formula) = formula {
            if let Some(from) = &formula.shared_from {
                json.insert("shared_from".into(), Value::from(from.as_str()));
            }
            if let Some(array) = &formula.array {
                json.insert("array".into(), Value::from(array.as_str()));
            }
        }
        let flags = [
            ("hidden", cell.hidden),
            ("at_limit", cell.at_limit),
            ("volatile", formula.is_some_and(|f| f.volatile)),
            ("external", formula.is_some_and(|f| f.external)),
            ("cleaned", changed),
        ];
        for (name, on) in flags {
            if on {
                json.insert(name.into(), Value::Bool(true));
            }
        }
        ReadValue {
            place,
            json,
            formula_text: formula.and_then(|f| f.text.clone()),
            formula_withheld: formula.is_some_and(|f| f.withheld.is_some()),
            cleaned: changed,
            unmatched,
            whole: false,
        }
    }

    /// A cell the sheet does not store: blank at its place.
    pub(crate) fn blank(place: (String, Cell)) -> ReadValue {
        let a = ooxml_sheets::address::format_cell(&place.0, place.1.row, place.1.column);
        let mut json = Map::new();
        json.insert("a".into(), Value::from(a));
        json.insert("v".into(), Value::Null);
        json.insert("t".into(), Value::from(ValueType::Blank.as_str()));
        ReadValue {
            place,
            json,
            formula_text: None,
            formula_withheld: false,
            cleaned: false,
            unmatched: false,
            whole: false,
        }
    }
}

/// What a column's rules made of `cell`'s value, `t` and `issue` (0.1's `clean_value`): a
/// blank (unmatched, or a number whose shown text is not measured), a list, or a changed
/// text flagged again as the reader flags text.
fn cleaned_value(
    cell: &TypedCell,
    rule: &CleanedValue<'_>,
    (v, t, issue): (Value, &'static str, Option<&'static str>),
    settings: &ReadSettings,
) -> (Value, &'static str, Option<&'static str>) {
    let formula = cell.formula.is_some();
    match rule.value {
        None => {
            let issue = if rule.unmeasured {
                Some("unmeasured_format")
            } else if rule.unmatched {
                Some(UNMATCHED)
            } else {
                None
            };
            (Value::Null, ValueType::Blank.as_str(), issue)
        }
        Some(Cleaned::List(items)) => (items.iter().map(|i| Value::from(i.as_str())).collect(), "list", None),
        Some(Cleaned::Text(text)) if rule.changed => {
            let shown = matches!(cell.t, ValueType::Number | ValueType::Percent);
            let issue = match (shown, formula) {
                (true, true) => None,
                (true, false) | (false, false) => looks(text, settings),
                (false, true) => issue,
            };
            (Value::from(text.as_str()), ValueType::Text.as_str(), issue)
        }
        Some(Cleaned::Text(_)) => (v, t, issue),
    }
}

/// A value as 0.1's `v` holds it.
pub(super) fn data(v: &CellData) -> Value {
    match v {
        CellData::Blank => Value::Null,
        CellData::Integer(n) => i64::try_from(*n)
            .map(Value::from)
            .or_else(|_| u64::try_from(*n).map(Value::from))
            .unwrap_or_else(|_| {
                #[allow(clippy::cast_precision_loss)]
                let f = *n as f64;
                Value::from(f)
            }),
        CellData::Float(f) => Value::from(*f),
        CellData::Text(t) => Value::from(t.as_str()),
        CellData::Bool(b) => Value::from(*b),
    }
}

/// `number_as_text` or `date_as_text` when `text` reads as one, as the reader flags text.
fn looks(text: &str, settings: &ReadSettings) -> Option<&'static str> {
    if looks_like_number(text, settings) {
        Some("number_as_text")
    } else if looks_like_date(text, settings) {
        Some("date_as_text")
    } else {
        None
    }
}

/// What a page gives of its cells: the cells withheld from the model on each sheet,
/// whether formulas are asked for, and the comments and links asked for.
pub(crate) struct Giving<'a> {
    /// The areas withheld, by the sheet as an address writes it.
    pub(crate) withheld: &'a [(String, Vec<Area>)],
    /// Add each formula's text.
    pub(crate) formulas: bool,
    /// The comments and hyperlinks to give.
    pub(crate) annotations: &'a Annotations,
}

impl Giving<'_> {
    fn hidden(&self, place: &(String, Cell)) -> bool {
        self.withheld.iter().any(|(sheet, areas)| {
            *sheet == place.0
                && areas.iter().any(|a| {
                    (a.first.row..=a.last.row).contains(&place.1.row)
                        && (a.first.column..=a.last.column).contains(&place.1.column)
                })
        })
    }
}

/// The first `n` characters of `text`.
fn first_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// A value as the page gives it, its texts cut at `cap` (`None`: not cut), and whether any
/// was (0.1's `_cell`).
pub(crate) fn given(value: &ReadValue, giving: &Giving<'_>, cap: Option<usize>) -> (Map<String, Value>, bool) {
    if !giving.withheld.is_empty() && giving.hidden(&value.place) {
        let mut out = Map::new();
        out.insert("a".into(), Value::from(value.a()));
        out.insert("withheld".into(), Value::Bool(true));
        return (out, false);
    }
    let mut out = value.json.clone();
    let mut cut = false;
    if let Some(cap) = cap {
        match out.get("v") {
            Some(Value::String(text)) if text.chars().count() > cap => {
                let length = text.chars().count();
                let kept = first_chars(text, cap);
                out.insert("length".into(), Value::from(length));
                out.insert("v".into(), Value::from(kept));
                cut = true;
            }
            Some(Value::Array(items)) if !value.whole => {
                let texts: Vec<&str> = items.iter().map(|i| i.as_str().unwrap_or_default()).collect();
                let length: usize = texts.iter().map(|t| t.chars().count()).sum();
                if length > cap {
                    let mut left = cap;
                    let kept: Vec<Value> = texts
                        .iter()
                        .map(|t| {
                            let item = first_chars(t, left);
                            left = left.saturating_sub(t.chars().count());
                            Value::from(item)
                        })
                        .collect();
                    out.insert("length".into(), Value::from(length));
                    out.insert("v".into(), Value::Array(kept));
                    cut = true;
                }
            }
            _ => {}
        }
    }
    if giving.formulas && value.formula_withheld {
        out.insert("formula_withheld".into(), Value::Bool(true));
    }
    if let Some(text) = value.formula_text.as_deref().filter(|_| giving.formulas) {
        let length = text.chars().count();
        let shown = match cap {
            Some(cap) if length > cap => {
                out.insert("f_length".into(), Value::from(length));
                cut = true;
                first_chars(text, cap)
            }
            _ => text.to_owned(),
        };
        out.insert("f".into(), Value::from(shown));
    }
    cut |= giving.annotations.add(&value.place, &mut out, cap);
    (out, cut)
}

/// A page's first cell, too big for the page as it is: its text cut until it fits `room`
/// characters (at the least, to none).
fn fit(value: &ReadValue, giving: &Giving<'_>, room: isize) -> (Map<String, Value>, bool) {
    let room = usize::try_from(room).unwrap_or(0);
    let mut cap = room;
    loop {
        let (cell, cut) = given(value, giving, Some(cap));
        if size(&Value::Object(cell.clone())) < room || cap == 0 {
            return (cell, cut);
        }
        cap = if cap > 64 { cap / 2 } else { 0 };
    }
}

/// A page of rows filled within its budget.
#[derive(Debug, Default)]
pub(crate) struct Filled {
    /// The rows given, each with one cell at least.
    pub(crate) shown: Vec<Vec<Value>>,
    /// The addresses whose text was cut.
    pub(crate) cut_text: Vec<String>,
    /// Where the next page starts when the budget ran out: the row and its column.
    pub(crate) stop: Option<(usize, usize)>,
    /// Whether the budget ran out.
    pub(crate) full: bool,
    /// The cells given whose value a declared rule changed.
    pub(crate) cleaned: Vec<String>,
    /// Of those, the ones holding a declared extract's label but no value.
    pub(crate) unmatched: Vec<String>,
}

/// The page's rows from `rows` (the first at `start_row`, from its `start_column`) within
/// `budget` characters (0.1's `_page`): a first cell too big for the page cut to fit, a row
/// too wide for what is left split. No row after the one the budget ran out in is taken.
pub(crate) fn fill(
    rows: impl IntoIterator<Item = Vec<ReadValue>>,
    start: (usize, usize),
    budget: isize,
    giving: &Giving<'_>,
    cap: Option<usize>,
) -> Filled {
    let mut filler = Filler::new(start, budget, giving, cap);
    for values in rows {
        if !filler.push(&values) {
            break;
        }
    }
    filler.filled()
}

/// [`fill`] a row at a time, for a reader that reads no further than the page needs.
pub(crate) struct Filler<'g> {
    page: Filled,
    used: isize,
    budget: isize,
    /// The next row's number, and the column the first row starts at.
    row: usize,
    start_column: usize,
    index: usize,
    giving: &'g Giving<'g>,
    cap: Option<usize>,
}

impl<'g> Filler<'g> {
    /// A page starting at `start_row` (from its `start_column`) within `budget` characters.
    pub(crate) fn new(
        (start_row, start_column): (usize, usize),
        budget: isize,
        giving: &'g Giving<'g>,
        cap: Option<usize>,
    ) -> Filler<'g> {
        Filler {
            page: Filled::default(),
            used: 0,
            budget,
            row: start_row,
            start_column,
            index: 0,
            giving,
            cap,
        }
    }

    /// The next row's cells given, as far as the budget goes; whether the page takes more
    /// rows (false once the budget ran out).
    pub(crate) fn push(&mut self, values: &[ReadValue]) -> bool {
        let big = |n: usize| isize::try_from(n).unwrap_or(isize::MAX);
        let (page, giving, cap) = (&mut self.page, self.giving, self.cap);
        let first = if self.index == 0 { self.start_column } else { 0 };
        let mut out = Vec::new();
        self.used += 2;
        for (offset, value) in values.iter().enumerate().skip(first) {
            let (mut cell, mut cut) = given(value, giving, cap);
            let mut cell_size = big(size(&Value::Object(cell.clone())) + 1);
            if self.used + cell_size > self.budget {
                if !page.shown.is_empty() || !out.is_empty() {
                    page.stop = Some((self.row, offset));
                    page.full = true;
                    break;
                }
                (cell, cut) = fit(value, giving, self.budget - self.used);
                cell_size = big(size(&Value::Object(cell.clone())) + 1);
            }
            out.push(Value::Object(cell));
            self.used += cell_size;
            if cut {
                page.cut_text.push(value.a().to_owned());
            }
            if value.cleaned {
                page.cleaned.push(value.a().to_owned());
                if value.unmatched {
                    page.unmatched.push(value.a().to_owned());
                }
            }
        }
        if !out.is_empty() {
            page.shown.push(out);
        }
        self.row += 1;
        self.index += 1;
        page.stop.is_none()
    }

    /// The page as filled.
    pub(crate) fn filled(self) -> Filled {
        self.page
    }
}

/// How many, and the first [`FIRST`] addresses.
pub(crate) fn counted(addresses: &[String]) -> Value {
    let mut out = Map::new();
    out.insert("count".into(), Value::from(addresses.len()));
    out.insert(
        "first".into(),
        addresses.iter().take(FIRST).map(|a| Value::from(a.as_str())).collect(),
    );
    Value::Object(out)
}

/// The full length of a cell's longest cut text (its value, formula, comment, link).
fn longest(cell: &Value) -> usize {
    let n = |v: Option<&Value>| {
        v.and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    [
        n(cell.get("length")),
        n(cell.get("f_length")),
        n(cell.get("comment").and_then(|c| c.get("length"))),
        n(cell.get("link").and_then(|l| l.get("url_length"))),
    ]
    .into_iter()
    .max()
    .unwrap_or(0)
}

/// `cut.text` of a page whose texts at `addresses` were cut (rule 4): how many, the first,
/// the longest text's full length, and `call`: `arguments` with `text_chars` that long,
/// paged as any read (without a `max_chars` too small for it). A text longer than a page
/// holds (`most` characters) is cut to the page by every read: `notes` says so.
pub(crate) fn text_cut(
    addresses: &[String],
    shown: &[Vec<Value>],
    arguments: &Map<String, Value>,
    most: usize,
    notes: &mut Vec<String>,
) -> Value {
    let long = shown.iter().flatten().map(longest).max().unwrap_or(0);
    let mut again = arguments.clone();
    again.insert("text_chars".into(), Value::from(long));
    if again
        .get("max_chars")
        .and_then(Value::as_i64)
        .is_some_and(|m| i64::try_from(long + 2 * MARGIN).unwrap_or(i64::MAX) > m)
    {
        again.remove("max_chars");
    }
    if long + 2 * MARGIN > most {
        notes.push(format!(
            "a text of {long} characters is longer than a page holds (at most {most} characters): every read cuts it to the page"
        ));
    }
    let mut out = Map::new();
    out.insert("count".into(), Value::from(addresses.len()));
    out.insert(
        "first".into(),
        addresses.iter().take(FIRST).map(|a| Value::from(a.as_str())).collect(),
    );
    out.insert("longest".into(), Value::from(long));
    out.insert("call".into(), Value::Object(again));
    Value::Object(out)
}

/// The room a page keeps for its `cut`, at its longest: its `text.call` as long as a call
/// of `arguments` (0.1's `cut_room`).
pub(crate) fn cut_room(arguments: &Map<String, Value>) -> Value {
    let mut call = arguments.clone();
    call.insert("text_chars".into(), Value::from(100_000));
    let first = format!("'{}'!XFD1048576", "x".repeat(31));
    serde_json::json!({
        "rows": 1_048_576, "cells": 16_384, "chars": true,
        "text": {"count": 100_000, "first": [first, first, first], "longest": 100_000, "call": call},
    })
}

/// Whether `cell` is inside `area`.
fn inside(area: Area, cell: Cell) -> bool {
    (area.first.row..=area.last.row).contains(&cell.row)
        && (area.first.column..=area.last.column).contains(&cell.column)
}
