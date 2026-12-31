//! Owns: a filter's tests (xlsx-agent 0.1.43's `query._Test`, `_tests`, `_test`, `_operand`,
//! `_key` and the ISO and serial keys): each test as the tool's list form writes it, checked
//! for its form as it is read, then against its column's type once the pass knows it; whether
//! a value passes; and the key a value is compared and sorted by.
//!
//! Must not: read a cell (the pass hands each value in) or decide a column's type.

mod quoted;

use super::{QueryError, Seen, MOMENTS};
use ooxml_base::pystr::{casefold, decimal_value, is_decimal};
use serde_json::Value;
use std::cell::OnceCell;

/// Every test a filter can make.
pub(crate) const OPS: [&str; 11] = [
    "eq",
    "in",
    "gte",
    "lte",
    "contains",
    "contains_any",
    "words_gt",
    "blank",
    "not_blank",
    "is_true",
    "is_false",
];

const ORDERED: &[&str] = &["eq", "in", "gte", "lte", "blank", "not_blank"];
const ANY: &[&str] = &["eq", "in", "blank", "not_blank"];
const UNVALUED: &[&str] = &["blank", "not_blank", "is_true", "is_false"];
const TRUTH: &[&str] = &["is_true", "is_false"];
const LISTED: &[&str] = &["in", "contains_any"];

/// The tests `loose` loosens: those comparing text.
pub(crate) const LOOSENED: [&str; 4] = ["eq", "in", "contains", "contains_any"];

/// The most values an `in` or `contains_any` test takes.
const MAX_IN: usize = 1000;

const MS_PER_DAY: i64 = 86_400_000;

/// The tests each column type takes.
pub(crate) fn ops_by_type(t: &str) -> &'static [&'static str] {
    match t {
        "number" | "percent" | "date" | "time" | "datetime" => ORDERED,
        "text" => &["eq", "in", "contains", "contains_any", "words_gt", "blank", "not_blank"],
        "bool" => &["eq", "in", "is_true", "is_false", "blank", "not_blank"],
        "error" => ANY,
        "list" => &["eq", "in", "contains", "contains_any", "blank", "not_blank"],
        _ => &["blank", "not_blank"],
    }
}

/// What a value of each type is written as, for an error message.
fn form_of(t: &str) -> &'static str {
    match t {
        "number" => "a number",
        "percent" => "a number (the stored fraction: 25 % is 0.25)",
        "date" => "an ISO 8601 date (2026-01-05) or a serial",
        "time" => "an ISO 8601 time (10:30:00), an elapsed time (PT36H0M0S) or a serial",
        "datetime" => "an ISO 8601 date and time (2026-01-05T10:30:00) or a serial",
        "text" => "text",
        "bool" => "true or false",
        _ => "an error code (#N/A)",
    }
}

/// Whether Python's `str.isspace` counts `c`.
pub(crate) fn is_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | '\u{1c}'..='\u{20}'
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// `text` as a `loose` test compares it: every white space character and the zero-width
/// spaces U+200B and U+FEFF dropped, then case folded (0.1's `loose_text`).
pub(crate) fn loose_text(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| !is_space(*c) && *c != '\u{200b}' && *c != '\u{feff}')
        .collect();
    casefold(&kept)
}

/// `text` without the white space Python's `str.strip` drops.
pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// What a value is compared by: a number, a moment (days or milliseconds), a text (an error
/// code too), a truth or a list's items.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
    Number(f64),
    Moment(i64),
    Text(String),
    Bool(bool),
    List(Vec<String>),
}

/// A filter's value as given: none, `true` (a test that takes none), one, or a list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    None,
    True,
    One(Value),
    Many(Vec<Value>),
}

/// The operand read as a value of one type, as compared.
#[derive(Debug, Clone)]
enum Wanted {
    One(Key),
    Set(Vec<Key>),
    Any(Vec<String>),
    Words(u64),
    Bad,
}

/// One test of a filter (see the module's notes).
#[derive(Debug)]
pub(crate) struct Test {
    pub(crate) column: String,
    pub(crate) offset: usize,
    pub(crate) op: &'static str,
    operand: Operand,
    pub(crate) loose: bool,
    read_as: Option<&'static str>,
    /// What the test was read as besides `read_as`'s (a note for the result).
    said: Option<String>,
    /// Whether the test compares values (all but `blank` and `not_blank`).
    pub(crate) compares: bool,
    parsed: [OnceCell<Wanted>; 10],
    exact: OnceCell<Box<Test>>,
}

/// The index of type `t` among the types a value has.
fn type_index(t: &str) -> usize {
    super::TYPES.iter().position(|x| *x == t).unwrap_or(8)
}

impl Test {
    fn new(column: String, offset: usize, op: &'static str, operand: Operand, loose: bool) -> Test {
        Test {
            column,
            offset,
            op,
            operand,
            loose,
            read_as: None,
            said: None,
            compares: op != "blank" && op != "not_blank",
            parsed: Default::default(),
            exact: OnceCell::new(),
        }
    }

    /// The operand read as a value of type `t`, as compared.
    fn wanted(&self, t: &str, date1904: bool) -> &Wanted {
        match self.parsed.get(type_index(t)) {
            Some(cell) => cell.get_or_init(|| self.parse(t, date1904).unwrap_or(Wanted::Bad)),
            None => &Wanted::Bad,
        }
    }

    fn parse(&self, t: &str, date1904: bool) -> Option<Wanted> {
        let read_as = if t == "list" { "text" } else { t };
        let loose = self.loose && (t == "text" || t == "list");
        if LISTED.contains(&self.op) {
            let Operand::Many(items) = &self.operand else {
                return None;
            };
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(operand(item, read_as, date1904)?);
            }
            if self.op == "in" {
                if loose {
                    values = values.into_iter().map(|v| loosened(&v)).collect::<Option<_>>()?;
                }
                return Some(Wanted::Set(values));
            }
            let mut texts: Vec<String> = Vec::new();
            for value in values {
                let Key::Text(text) = value else { return None };
                let text = if loose { loose_text(&text) } else { casefold(&text) };
                if !texts.contains(&text) {
                    texts.push(text);
                }
            }
            return Some(Wanted::Any(texts));
        }
        let one = match &self.operand {
            Operand::One(v) => v.clone(),
            Operand::True => Value::Bool(true),
            Operand::None => Value::Null,
            Operand::Many(_) => return None,
        };
        if self.op == "words_gt" {
            return words(&one).map(Wanted::Words);
        }
        let mut key = operand(&one, read_as, date1904)?;
        if loose && LOOSENED.contains(&self.op) {
            key = loosened(&key)?;
        } else if self.op == "contains" {
            let Key::Text(text) = key else { return None };
            key = Key::Text(casefold(&text));
        }
        Some(Wanted::One(key))
    }

    /// Whether `value` passes the test as it would without `loose`.
    pub(crate) fn exactly(&self, value: &Seen<'_>, date1904: bool) -> bool {
        if !self.loose {
            return self.passes(value, date1904);
        }
        self.exact
            .get_or_init(|| {
                Box::new(Test::new(
                    self.column.clone(),
                    self.offset,
                    self.op,
                    self.operand.clone(),
                    false,
                ))
            })
            .passes(value, date1904)
    }

    /// What the test was read as, for the result's warnings.
    pub(crate) fn notes(&self, column_type: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(read_as) = self.read_as {
            out.push(format!(
                "{read_as} on {} was given a list: read as {}, any of them",
                self.column, self.op
            ));
        }
        if let Some(said) = &self.said {
            out.push(said.clone());
        }
        if self.loose && (!LOOSENED.contains(&self.op) || !matches!(column_type, "text" | "list")) {
            out.push(format!(
                "loose on {} changes nothing: it loosens text tests ({}), and this is {} on a {column_type} column",
                self.column,
                LOOSENED.join(", "),
                self.op
            ));
        }
        out
    }

    /// Whether `value` passes, were its type the column's.
    pub(crate) fn passes(&self, value: &Seen<'_>, date1904: bool) -> bool {
        match self.op {
            "blank" => return value.t == "blank",
            "not_blank" => return value.t != "blank",
            "is_true" | "is_false" => return value.t == "bool" && value.v.as_bool() == Some(self.op == "is_true"),
            _ => {}
        }
        let t = value.t;
        if t == "blank" || !ops_by_type(t).contains(&self.op) {
            return false;
        }
        let wanted = self.wanted(t, date1904);
        if matches!(wanted, Wanted::Bad) {
            return false;
        }
        if t == "list" {
            return value.v.as_array().is_some_and(|items| {
                items
                    .iter()
                    .any(|i| self.text_passes(i.as_str().unwrap_or_default(), wanted))
            });
        }
        let Some(key) = key(value, t, date1904) else {
            return false;
        };
        if t == "text" {
            let text = value.v.as_str().unwrap_or_default();
            if let Wanted::Words(n) = wanted {
                return u64::try_from(text.split(is_space).filter(|w| !w.is_empty()).count()).unwrap_or(u64::MAX) > *n;
            }
            return self.text_passes(text, wanted);
        }
        match (self.op, wanted) {
            ("eq", Wanted::One(w)) => same(&key, w),
            ("in", Wanted::Set(set)) => set.iter().any(|w| same(&key, w)),
            ("gte", Wanted::One(w)) => ordered(&key, w).is_some_and(|o| o.is_ge()),
            ("lte", Wanted::One(w)) => ordered(&key, w).is_some_and(|o| o.is_le()),
            _ => false,
        }
    }

    /// Whether a text (or a list's item) passes `eq`, `in`, `contains` or `contains_any`.
    fn text_passes(&self, text: &str, wanted: &Wanted) -> bool {
        let text = if self.loose {
            loose_text(text)
        } else if matches!(self.op, "contains" | "contains_any") {
            casefold(text)
        } else {
            text.to_owned()
        };
        match (self.op, wanted) {
            ("eq", Wanted::One(Key::Text(w))) => text == *w,
            ("in", Wanted::Set(set)) => set.iter().any(|w| matches!(w, Key::Text(w) if *w == text)),
            ("contains", Wanted::One(Key::Text(w))) => text.contains(w.as_str()),
            ("contains_any", Wanted::Any(parts)) => parts.iter().any(|p| text.contains(p.as_str())),
            _ => false,
        }
    }

    /// Refused unless the column's type takes the test, with a value of that type.
    pub(crate) fn check(&self, column_type: &str, date1904: bool) -> Result<(), QueryError> {
        let allowed = ops_by_type(column_type);
        let named = |code: &'static str, message: String, options: &[&str]| {
            QueryError::new(code, message)
                .column(&self.column)
                .column_type(column_type)
                .options(options)
        };
        if self.operand == Operand::None && self.op == "eq" {
            if column_type == "bool" {
                return Err(named(
                    "bad_filter",
                    format!(
                        "eq on {0} needs a value: {0} holds TRUE/FALSE, so use is_true or is_false (no value), or eq with value \"true\" or \"false\"",
                        self.column
                    ),
                    TRUTH,
                ));
            }
            return Err(named(
                "bad_filter",
                format!("eq on {} needs a value; for its empty cells use blank", self.column),
                allowed,
            ));
        }
        if !allowed.contains(&self.op) {
            let reason = if column_type == "blank" {
                "holds no values".to_owned()
            } else if TRUTH.contains(&self.op) {
                format!(
                    "holds no TRUE/FALSE values: is_true and is_false are for a TRUE/FALSE column{}",
                    if matches!(column_type, "text" | "list") {
                        "; eq matches its text exactly"
                    } else {
                        ""
                    }
                )
            } else if matches!(self.op, "gte" | "lte") {
                "is not ordered here: gte and lte compare numbers, dates and times".to_owned()
            } else {
                format!("has no text to search: {} is for text columns", self.op)
            };
            return Err(named(
                "wrong_type",
                format!(
                    "{} is a {column_type} column and {reason}; it takes {}",
                    self.column,
                    allowed.join(", ")
                ),
                allowed,
            ));
        }
        if self.compares && !TRUTH.contains(&self.op) && matches!(self.wanted(column_type, date1904), Wanted::Bad) {
            let what = if self.op == "in" {
                "each value of in".to_owned()
            } else {
                format!("the value of {}", self.op)
            };
            let form = if self.op == "words_gt" {
                "a whole number of words (150)"
            } else {
                form_of(column_type)
            };
            return Err(named(
                "wrong_type",
                format!("{} is a {column_type} column: {what} is to be {form}", self.column),
                allowed,
            ));
        }
        Ok(())
    }
}

/// Two keys equal as Python compares them.
pub(crate) fn same(key: &Key, wanted: &Key) -> bool {
    match (key, wanted) {
        (Key::Number(a), Key::Number(b)) => a == b,
        (Key::Moment(a), Key::Moment(b)) => a == b,
        (Key::Text(a), Key::Text(b)) => a == b,
        (Key::Bool(a), Key::Bool(b)) => a == b,
        _ => false,
    }
}

/// Two keys ordered, where they are of one ordered kind.
pub(crate) fn ordered(key: &Key, wanted: &Key) -> Option<std::cmp::Ordering> {
    match (key, wanted) {
        (Key::Number(a), Key::Number(b)) => a.partial_cmp(b),
        (Key::Moment(a), Key::Moment(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

/// A text key loosened; `None` for another kind.
fn loosened(key: &Key) -> Option<Key> {
    match key {
        Key::Text(text) => Some(Key::Text(loose_text(text))),
        _ => None,
    }
}

/// One filter of the tool's list form (`{column, op, value, values, loose}`), its column
/// already found (`name` as the region spells it, at `offset`).
#[derive(Debug, Clone)]
pub(crate) struct Given<'a> {
    pub(crate) name: String,
    pub(crate) offset: usize,
    pub(crate) op: &'a str,
    pub(crate) value: Option<&'a Value>,
    pub(crate) values: Option<&'a [Value]>,
    pub(crate) loose: bool,
}

/// A filter of the list form as a test (0.1's `_tests`, list form, and `_test`).
pub(crate) fn test_of(given: &Given<'_>) -> Result<Test, QueryError> {
    let name = &given.name;
    let bad = |message: String| QueryError::new("bad_filter", message).column(name);
    let op = given.op;
    if op == "contains" && given.values.is_some() && given.value.is_none() {
        let mut test = make(given, "contains_any", many(given.values))?;
        test.read_as = Some("contains");
        return Ok(test);
    }
    let operand = if LISTED.contains(&op) {
        if given.value.is_some() {
            return Err(bad(format!("{op} on {name} takes values, a list")));
        }
        many(given.values)
    } else if TRUTH.contains(&op) && given.value.is_some() && given.values.is_none() {
        let value = given.value.unwrap_or(&Value::Null);
        let said = truth(value);
        if let Some(said) = said {
            if said != (op == "is_true") {
                let other = if op == "is_true" { "is_false" } else { "is_true" };
                return Err(bad(format!(
                    "{op} on {name} takes no value, and this one says the other: use {other}, with no value"
                ))
                .options(&[other]));
            }
        }
        if said.is_none() && value.as_str() != Some("") {
            return Err(bad(format!("{op} on {name} takes no value: drop value")));
        }
        let mut test = make(given, op, Operand::True)?;
        test.said = Some(format!("{op} on {name} takes no value: its value changes nothing"));
        return Ok(test);
    } else if UNVALUED.contains(&op) {
        if given.value.is_some() || given.values.is_some() {
            let field = if given.value.is_some() { "value" } else { "values" };
            return Err(bad(format!("{op} on {name} takes no value: drop {field}")));
        }
        Operand::True
    } else {
        if given.values.is_some() {
            let options: &[&str] = if OPS.contains(&op) { &[] } else { &OPS };
            return Err(bad(format!("{op} on {name} takes one value, not values")).options(options));
        }
        given.value.map_or(Operand::None, |v| Operand::One(v.clone()))
    };
    make(given, op, operand)
}

fn many(values: Option<&[Value]>) -> Operand {
    values.map_or(Operand::None, |v| Operand::Many(v.to_vec()))
}

/// 0.1's `_test`: the test's own form checked.
fn make(given: &Given<'_>, op: &str, operand: Operand) -> Result<Test, QueryError> {
    let name = &given.name;
    let bad = |message: String| QueryError::new("bad_filter", message).column(name);
    let Some(op) = OPS.iter().copied().find(|o| *o == op) else {
        return Err(QueryError::new(
            "bad_filter",
            format!(
                "a filter on {name} has an unknown test; the tests are {}",
                OPS.join(", ")
            ),
        )
        .column(name)
        .options(&OPS));
    };
    let loose = given.loose;
    if UNVALUED.contains(&op) {
        if operand != Operand::True {
            let other = match op {
                "blank" => "not_blank",
                "not_blank" => "blank",
                "is_true" => "is_false",
                _ => "is_true",
            };
            return Err(bad(format!(
                "{op} on {name} is written {op}: true; for the other, use {other}"
            )));
        }
    } else if LISTED.contains(&op) {
        let Operand::Many(items) = &operand else {
            return Err(bad(format!("{op} on {name} takes a list of values")));
        };
        if items.is_empty() || items.len() > MAX_IN {
            return Err(bad(format!("{op} on {name} takes 1 to {MAX_IN} values")));
        }
        let empty =
            |v: &Value| v.as_str() == Some("") || (loose && v.as_str().is_some_and(|t| loose_text(t).is_empty()));
        if op == "contains_any" && items.iter().any(empty) {
            return Err(bad(format!("contains_any on {name} needs some text in each value")));
        }
    } else if operand == Operand::None && op != "eq" {
        return Err(bad(format!("{op} on {name} needs a value")));
    } else if op == "contains" {
        if let Operand::One(v) = &operand {
            if v.as_str() == Some("") || (loose && v.as_str().is_some_and(|t| loose_text(t).is_empty())) {
                return Err(bad(format!("contains on {name} needs some text")));
            }
        }
    }
    Ok(Test::new(given.name.clone(), given.offset, op, operand, loose))
}

/// A value given beside `is_true`/`is_false`, read as the truth it states.
fn truth(raw: &Value) -> Option<bool> {
    match raw {
        Value::Bool(b) => Some(*b),
        Value::String(text) => match casefold(strip(text)).as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// `words_gt`'s value: a whole number of words, 0 or more.
fn words(raw: &Value) -> Option<u64> {
    match raw {
        Value::Number(n) => n.as_u64(),
        Value::String(text) => {
            let text = strip(text);
            (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
                .then(|| text.parse::<u64>().ok())
                .flatten()
        }
        _ => None,
    }
}

/// Unicode decimal digits as ASCII ones (Python's `int` and `float` read either).
fn ascii_digits(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_digit() {
                c
            } else {
                decimal_value(c).and_then(|d| char::from_digit(d, 10)).unwrap_or(c)
            }
        })
        .collect()
}

/// Whether `text` is a number as 0.1's `_NUMBER` writes one.
fn is_number_text(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while chars.get(*i).is_some_and(|c| is_decimal(*c)) {
            *i += 1;
        }
        *i > start
    };
    if chars.get(i) == Some(&'-') {
        i += 1;
    }
    if digits(&mut i) {
        if chars.get(i) == Some(&'.') {
            i += 1;
            digits(&mut i);
        }
    } else if chars.get(i) == Some(&'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    } else {
        return false;
    }
    if matches!(chars.get(i), Some('e' | 'E')) {
        i += 1;
        if matches!(chars.get(i), Some('+' | '-')) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == chars.len()
}

/// A filter's value as a key of type `t`; `None` when it is not one (0.1's `_operand`).
pub(crate) fn operand(raw: &Value, t: &str, date1904: bool) -> Option<Key> {
    match t {
        "number" | "percent" => {
            let number = match raw {
                Value::Number(n) => n.as_f64()?,
                Value::String(text) if is_number_text(strip(text)) => ascii_digits(strip(text)).parse::<f64>().ok()?,
                _ => return None,
            };
            number.is_finite().then_some(Key::Number(number))
        }
        "date" | "time" | "datetime" => match raw {
            Value::Number(n) => {
                let serial = n.as_f64()?;
                (serial.is_finite() && serial >= 0.0)
                    .then(|| Key::Moment(serial_key(serial, t, serial >= 1.0 && t == "time")))
            }
            Value::String(text) => iso_key(strip(text), t, date1904).map(Key::Moment),
            _ => None,
        },
        "bool" => match raw {
            Value::Bool(b) => Some(Key::Bool(*b)),
            Value::String(text) => match casefold(strip(text)).as_str() {
                "true" => Some(Key::Bool(true)),
                "false" => Some(Key::Bool(false)),
                _ => None,
            },
            _ => None,
        },
        _ => raw.as_str().map(|s| Key::Text(s.to_owned())),
    }
}

/// What a value of type `t` is compared and sorted by; `None` when it has none.
pub(crate) fn key(value: &Seen<'_>, t: &str, date1904: bool) -> Option<Key> {
    if MOMENTS.contains(&t) {
        if let Some(serial) = value.serial {
            let elapsed = value.v.as_str().is_some_and(|v| v.starts_with("PT"));
            return Some(Key::Moment(serial_key(serial, t, elapsed)));
        }
        return value.v.as_str().and_then(|v| iso_key(v, t, date1904)).map(Key::Moment);
    }
    match value.v {
        Value::Number(n) => n.as_f64().map(Key::Number),
        Value::String(s) => Some(Key::Text(s.clone())),
        Value::Bool(b) => Some(Key::Bool(*b)),
        Value::Array(items) => Some(Key::List(
            items
                .iter()
                .map(|i| i.as_str().unwrap_or_default().to_owned())
                .collect(),
        )),
        Value::Null | Value::Object(_) => None,
    }
}

/// A serial as the reader shows it: the day, the millisecond of the day (of the whole
/// length when `elapsed`), the millisecond.
#[allow(clippy::cast_possible_truncation)]
fn serial_key(serial: f64, t: &str, elapsed: bool) -> i64 {
    let total = (serial * 86_400_000.0).round_ties_even() as i64;
    if t == "date" {
        return total.div_euclid(MS_PER_DAY);
    }
    if t == "time" && !elapsed {
        return total.rem_euclid(MS_PER_DAY);
    }
    total
}

/// The digits at the start of `text` (Unicode decimal digits), exactly `n` of them.
fn fixed(chars: &[char], at: usize, n: usize) -> Option<i64> {
    let part = chars.get(at..at + n)?;
    if !part.iter().all(|c| is_decimal(*c)) {
        return None;
    }
    ascii_digits(&part.iter().collect::<String>()).parse().ok()
}

/// A run of decimal digits from `at`: its text and where it ends.
fn run(chars: &[char], at: usize) -> (String, usize) {
    let mut end = at;
    while chars.get(end).is_some_and(|c| is_decimal(*c)) {
        end += 1;
    }
    (chars.get(at..end).map(|p| p.iter().collect()).unwrap_or_default(), end)
}

/// The milliseconds of a fraction of a second written after the point.
#[allow(clippy::cast_possible_truncation)]
fn fraction_ms(fraction: &str) -> i64 {
    if fraction.is_empty() {
        return 0;
    }
    format!("0.{}", ascii_digits(fraction))
        .parse::<f64>()
        .map_or(0, |f| (f * 1000.0).round_ties_even() as i64)
}

/// A clock `hh:mm(:ss(.fff))` from `at`, with an optional zone, to the end: its
/// milliseconds (`None` past 23:59:59), or `None` when it is not one.
fn clock(chars: &[char], at: usize) -> Option<Option<i64>> {
    let h = fixed(chars, at, 2)?;
    if chars.get(at + 2) != Some(&':') {
        return None;
    }
    let m = fixed(chars, at + 3, 2)?;
    let mut i = at + 5;
    let (mut s, mut fraction) = (0, String::new());
    if chars.get(i) == Some(&':') {
        s = fixed(chars, i + 1, 2)?;
        i += 3;
        if chars.get(i) == Some(&'.') {
            let (digits, end) = run(chars, i + 1);
            if digits.is_empty() {
                return None;
            }
            fraction = digits;
            i = end;
        }
    }
    if !zone(chars, i) {
        return None;
    }
    if h > 23 || m > 59 || s > 59 {
        return Some(None);
    }
    Some(Some(((h * 60 + m) * 60 + s) * 1000 + fraction_ms(&fraction)))
}

/// Whether the rest of `chars` from `at` is an optional zone: `Z` or `+hh:mm`.
fn zone(chars: &[char], at: usize) -> bool {
    match chars.get(at) {
        None => true,
        Some('Z') => at + 1 == chars.len(),
        Some('+' | '-') => {
            fixed(chars, at + 1, 2).is_some()
                && chars.get(at + 3) == Some(&':')
                && fixed(chars, at + 4, 2).is_some()
                && at + 6 == chars.len()
        }
        _ => false,
    }
}

/// ISO 8601 text as a serial is keyed, in the workbook's date system; `None` when it is not
/// a value of type `t` (0.1's `_iso_key`).
pub(crate) fn iso_key(text: &str, t: &str, date1904: bool) -> Option<i64> {
    let chars: Vec<char> = text.chars().collect();
    if t == "time" {
        if let Some(found) = clock(&chars, 0) {
            return found;
        }
        return duration(&chars);
    }
    let year = fixed(&chars, 0, 4)?;
    if chars.get(4) != Some(&'-') {
        return None;
    }
    let month = fixed(&chars, 5, 2)?;
    if chars.get(7) != Some(&'-') {
        return None;
    }
    let day_of_month = fixed(&chars, 8, 2)?;
    let mut clock_ms = None;
    match chars.get(10) {
        Some('T' | ' ') => clock_ms = Some(clock(&chars, 11)?),
        _ => {
            if !zone(&chars, 10) {
                return None;
            }
        }
    }
    let day = ooxml_sheets::cells::day_serial(year, month, day_of_month, date1904)?;
    if t == "date" {
        return Some(day);
    }
    let ms = match clock_ms {
        Some(found) => found?,
        None => 0,
    };
    Some(day * MS_PER_DAY + ms)
}

/// An elapsed time `PT36H0M0S` as milliseconds.
fn duration(chars: &[char]) -> Option<i64> {
    if chars.get(0..2) != Some(&['P', 'T']) || chars.len() == 2 {
        return None;
    }
    let mut i = 2;
    let mut parts = [0_i64; 3];
    let mut ms = 0;
    for (slot, unit) in [(0, 'H'), (1, 'M'), (2, 'S')] {
        let (digits, end) = run(chars, i);
        if digits.is_empty() {
            continue;
        }
        let mut after = end;
        let mut fraction = String::new();
        if unit == 'S' && chars.get(end) == Some(&'.') {
            let (f, e) = run(chars, end + 1);
            if f.is_empty() {
                return None;
            }
            fraction = f;
            after = e;
        }
        if chars.get(after) != Some(&unit) {
            if unit == 'S' {
                return None;
            }
            continue;
        }
        if let Some(part) = parts.get_mut(slot) {
            *part = ascii_digits(&digits).parse().ok()?;
        }
        if unit == 'S' {
            ms = fraction_ms(&fraction);
        }
        i = after + 1;
    }
    if i != chars.len() {
        return None;
    }
    let [h, m, s] = parts;
    Some(((h * 60 + m) * 60 + s) * 1000 + ms)
}
