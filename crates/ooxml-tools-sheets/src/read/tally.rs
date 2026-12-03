//! Owns: a column's profile, counted in one pass over its values as a read gives them
//! (xlsx-agent 0.1.43's `profile._Tally`, `_Measure` and `ColumnStats.as_dict`): the cells,
//! the values and formulas; each type's count and the majority type (a tie going to the type
//! listed first); min, max and mean over the majority type's values (an exact sum, as
//! `math.fsum` sums; dates by their serials, or as ISO text where a value has none); the
//! distinct values (type and value, at most [`DISTINCT_CAP`], listed with their counts when
//! [`FEW_VALUES`] or fewer); text lengths in characters and words (median and longest); the
//! range of dates stored as text; and each flag -- a value's issue, `at_limit`, `volatile`,
//! `hidden`, `cleaned`, `external_formula`, `mixed_types` -- with its first addresses.
//!
//! Must not: read a workbook (the values come read), or cut what it gives.

use super::page::ReadValue;
use ooxml_sheets::book::FormatKind;
use ooxml_sheets::cells::{serial_text, text_date, ReadSettings};
use ooxml_xml::view::py_space;
use serde_json::{Map, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Distinct values are listed when there are this many or fewer.
const FEW_VALUES: usize = 12;
/// The most distinct values counted per column; past it the count is not kept.
const DISTINCT_CAP: usize = 10_000;
/// The most addresses a count keeps: its first ones, in reading order.
const FIRST_ADDRESSES: usize = 3;
/// Text longer than this (in characters) is kept as a digest in the distinct set.
const KEY_TEXT: usize = 64;
/// The value types, in the order a tie between them goes.
pub(super) const TYPES: [&str; 10] = [
    "number", "percent", "date", "time", "datetime", "text", "bool", "error", "blank", "list",
];
/// The types min, max and mean are given for.
const MEASURED: [&str; 5] = ["number", "percent", "date", "time", "datetime"];
/// A formula's cache statuses, in their order.
const CACHE_STATUSES: [&str; 3] = ["cached_unverified", "invalidated", "absent"];

/// A count with its first addresses.
#[derive(Debug, Default, Clone)]
struct Counter {
    count: usize,
    first: Vec<String>,
}

impl Counter {
    fn add(&mut self, address: &str) {
        self.count += 1;
        if self.first.len() < FIRST_ADDRESSES {
            self.first.push(address.to_owned());
        }
    }

    fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("count".into(), Value::from(self.count));
        out.insert(
            "first".into(),
            self.first.iter().map(|a| Value::from(a.as_str())).collect(),
        );
        Value::Object(out)
    }
}

/// A value as a distinct key: its type and its value, equal as Python compares them (`1` and
/// `1.0` alike), long text by a digest.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Held {
    Int(i128),
    Float(u64),
    Text(String),
    Digest(u64, u64),
    Bool(bool),
    Other(String),
}

fn held(v: &Value) -> Held {
    match v {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Held::Int(i128::from(i))
            } else if let Some(u) = n.as_u64() {
                Held::Int(i128::from(u))
            } else {
                let f = n.as_f64().unwrap_or_default();
                if f.fract() == 0.0 && f.abs() < 1e38 {
                    #[allow(clippy::cast_possible_truncation)]
                    Held::Int(f as i128)
                } else {
                    Held::Float(f.to_bits())
                }
            }
        }
        Value::String(text) if text.chars().count() > KEY_TEXT => {
            let digest = |salt: u8| {
                let mut hasher = DefaultHasher::new();
                salt.hash(&mut hasher);
                text.hash(&mut hasher);
                hasher.finish()
            };
            Held::Digest(digest(0), digest(1))
        }
        Value::String(text) => Held::Text(text.clone()),
        Value::Bool(b) => Held::Bool(*b),
        other => Held::Other(other.to_string()),
    }
}

/// A distinct value: its type and its value.
type Key = (&'static str, Held);

/// A measured value's order key: its number, or its ISO text where it has no serial.
#[derive(Debug, Clone)]
enum Order {
    Number(f64),
    Text(String),
}

/// `a < b` as 0.1 orders them: numbers before text.
fn less(a: &Order, b: &Order) -> bool {
    match (a, b) {
        (Order::Number(x), Order::Number(y)) => x < y,
        (Order::Text(x), Order::Text(y)) => x < y,
        (Order::Number(_), Order::Text(_)) => true,
        (Order::Text(_), Order::Number(_)) => false,
    }
}

/// Min, max and the exact sum of one type's values.
#[derive(Debug, Default)]
struct Measure {
    partials: Vec<f64>,
    count: usize,
    low: Option<(Order, Value)>,
    high: Option<(Order, Value)>,
    /// Some value had no serial.
    textual: bool,
    elapsed: bool,
    clock: bool,
}

impl Measure {
    fn add(&mut self, t: &str, value: &ReadValue) {
        self.count += 1;
        let v = value.json.get("v").cloned().unwrap_or(Value::Null);
        let number = if matches!(t, "date" | "time" | "datetime") {
            if v.as_str().is_some_and(|s| s.starts_with("PT")) {
                self.elapsed = true;
            } else {
                self.clock = true;
            }
            let serial = value.json.get("serial").and_then(Value::as_f64);
            if serial.is_none() {
                self.textual = true;
            }
            serial
        } else {
            v.as_f64()
        };
        if let Some(number) = number {
            add_partial(&mut self.partials, number);
        }
        let key = match number {
            Some(n) => Order::Number(n),
            None => Order::Text(v.as_str().unwrap_or_default().to_owned()),
        };
        if self.low.as_ref().is_none_or(|(low, _)| less(&key, low)) {
            self.low = Some((key.clone(), v.clone()));
        }
        if self.high.as_ref().is_none_or(|(high, _)| less(high, &key)) {
            self.high = Some((key, v));
        }
    }

    /// Min, max and mean for type `t`.
    fn result(&self, t: &str, date1904: bool) -> (Value, Value, Value) {
        let (Some((low_key, low)), Some((high_key, high))) = (&self.low, &self.high) else {
            return (Value::Null, Value::Null, Value::Null);
        };
        #[allow(clippy::cast_precision_loss)]
        let mean = fsum(&self.partials) / self.count as f64;
        let kind = match t {
            "date" => FormatKind::Date,
            "time" => FormatKind::Time,
            "datetime" => FormatKind::DateTime,
            _ => return (low.clone(), high.clone(), Value::from(mean)),
        };
        if self.textual {
            let numeric = matches!(low_key, Order::Number(_)) || matches!(high_key, Order::Number(_));
            if self.elapsed || numeric {
                return (Value::Null, Value::Null, Value::Null);
            }
            return (low.clone(), high.clone(), Value::Null);
        }
        if self.elapsed && self.clock {
            return (low.clone(), high.clone(), Value::Null);
        }
        let shown = serial_text(mean, kind, date1904, self.elapsed).map_or(Value::Null, Value::from);
        (low.clone(), high.clone(), shown)
    }
}

/// Shewchuk's exact running sum, one value at a time (what `math.fsum` keeps).
fn add_partial(partials: &mut Vec<f64>, value: f64) {
    let mut x = value;
    let mut kept = Vec::with_capacity(partials.len() + 1);
    for y in partials.iter().copied() {
        let (big, small) = if x.abs() < y.abs() { (y, x) } else { (x, y) };
        let hi = big + small;
        let lo = small - (hi - big);
        if lo != 0.0 {
            kept.push(lo);
        }
        x = hi;
    }
    kept.push(x);
    *partials = kept;
}

/// The correctly rounded sum of `values` (CPython's `math.fsum`).
fn fsum(values: &[f64]) -> f64 {
    let mut partials: Vec<f64> = Vec::new();
    for value in values {
        add_partial(&mut partials, *value);
    }
    // from the greatest partial down, until the sum is no longer exact
    let mut rest = partials.iter().rev().copied();
    let Some(mut hi) = rest.next() else {
        return 0.0;
    };
    let mut lo = 0.0;
    let mut next: Option<f64> = None;
    while let Some(y) = rest.next() {
        let x = hi;
        hi = x + y;
        lo = y - (hi - x);
        if lo != 0.0 {
            next = rest.next();
            break;
        }
    }
    // round half to even where the partials below make the halfway case lean one way
    if let Some(below) = next {
        if (lo < 0.0 && below < 0.0) || (lo > 0.0 && below > 0.0) {
            let y = lo * 2.0;
            let x = hi + y;
            if y == x - hi {
                hi = x;
            }
        }
    }
    hi
}

/// The median and the greatest of a histogram of lengths; `None` for none.
fn median(lengths: &HashMap<usize, usize>) -> Option<(Value, usize)> {
    let total: usize = lengths.values().sum();
    if total == 0 {
        return None;
    }
    let mut ordered: Vec<(usize, usize)> = lengths.iter().map(|(k, v)| (*k, *v)).collect();
    ordered.sort_unstable();
    let middle = [(total - 1) / 2, total / 2];
    let mut found: Vec<usize> = Vec::new();
    let mut seen = 0;
    for (length, n) in &ordered {
        while middle.get(found.len()).is_some_and(|m| *m < seen + n) {
            found.push(*length);
        }
        seen += n;
        if found.len() == 2 {
            break;
        }
    }
    let sum = found.iter().sum::<usize>();
    let median = if sum % 2 == 0 {
        Value::from(sum / 2)
    } else {
        #[allow(clippy::cast_precision_loss)]
        Value::from(sum as f64 / 2.0)
    };
    Some((median, ordered.last().map_or(0, |(l, _)| *l)))
}

/// The row of an address, `Stock!F12`'s 12.
fn row_of(address: &str) -> u64 {
    let digits: String = address
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().unwrap_or(0)
}

/// The types a column's values have, in their order, its majority type, and its flags.
struct Typed<'t> {
    types: Vec<(&'static str, &'t Counter)>,
    majority: &'static str,
    flags: Vec<(String, Counter)>,
}

/// What one column's pass keeps.
pub(super) struct Tally<'s> {
    settings: &'s ReadSettings,
    cells: usize,
    filled: usize,
    formulas: usize,
    cache: HashMap<String, usize>,
    types: HashMap<&'static str, Counter>,
    flags: Vec<(String, Counter)>,
    measures: HashMap<&'static str, Measure>,
    seen: Option<HashSet<Key>>,
    few: Option<Vec<(Key, Value, usize)>>,
    lengths: HashMap<usize, usize>,
    words: HashMap<usize, usize>,
    longest: Option<(usize, String)>,
    dates: Option<(String, String, usize)>,
}

impl<'s> Tally<'s> {
    /// A column's tally, dates stored as text read in `settings`' locale (local dates too).
    pub(super) fn new(settings: &'s ReadSettings) -> Tally<'s> {
        Tally {
            settings,
            cells: 0,
            filled: 0,
            formulas: 0,
            cache: HashMap::new(),
            types: HashMap::new(),
            flags: Vec::new(),
            measures: HashMap::new(),
            seen: Some(HashSet::new()),
            few: Some(Vec::new()),
            lengths: HashMap::new(),
            words: HashMap::new(),
            longest: None,
            dates: None,
        }
    }

    fn flag(&mut self, code: &str, address: &str) {
        match self.flags.iter_mut().find(|(c, _)| c == code) {
            Some((_, counter)) => counter.add(address),
            None => {
                let mut counter = Counter::default();
                counter.add(address);
                self.flags.push((code.to_owned(), counter));
            }
        }
    }

    /// Count `value`.
    pub(super) fn add(&mut self, value: &ReadValue) {
        let json = &value.json;
        let on = |name: &str| json.get(name) == Some(&Value::Bool(true));
        let address = value.a().to_owned();
        let issue = json.get("issue").and_then(Value::as_str);
        if on("hidden") {
            self.flag("hidden", &address);
        }
        if let Some(issue) = issue {
            self.flag(issue, &address);
        }
        for (name, code) in [
            ("at_limit", "at_limit"),
            ("volatile", "volatile"),
            ("cleaned", "cleaned"),
            ("external", "external_formula"),
        ] {
            if on(name) {
                self.flag(code, &address);
            }
        }
        let formula = on("formula");
        if formula {
            self.formulas += 1;
            if let Some(cache) = json.get("cache").and_then(Value::as_str) {
                *self.cache.entry(cache.to_owned()).or_default() += 1;
            }
        }
        let given = json.get("t").and_then(Value::as_str).unwrap_or("blank");
        let Some(t) = TYPES.iter().copied().find(|t| *t == given) else {
            return;
        };
        if t == "blank" {
            if formula {
                self.cells += 1;
            }
            return;
        }
        self.cells += 1;
        self.filled += 1;
        self.types.entry(t).or_default().add(&address);
        if MEASURED.contains(&t) {
            self.measures.entry(t).or_default().add(t, value);
        } else if t == "text" {
            let text = json.get("v").and_then(Value::as_str).unwrap_or_default();
            let length = text.chars().count();
            *self.lengths.entry(length).or_default() += 1;
            let words = text.split(py_space).filter(|w| !w.is_empty()).count();
            *self.words.entry(words).or_default() += 1;
            if self.longest.as_ref().is_none_or(|(l, _)| length > *l) {
                self.longest = Some((length, address.clone()));
            }
            if issue == Some("date_as_text") {
                self.date_text(text);
            }
        }
        self.distinct(t, json.get("v").unwrap_or(&Value::Null));
    }

    fn date_text(&mut self, text: &str) {
        let settings = ReadSettings {
            local_dates: true,
            ..self.settings.clone()
        };
        let Some(shown) = text_date(text, &settings) else {
            return;
        };
        match &mut self.dates {
            None => self.dates = Some((shown.clone(), shown, 1)),
            Some((low, high, count)) => {
                if shown < *low {
                    low.clone_from(&shown);
                }
                if shown > *high {
                    *high = shown;
                }
                *count += 1;
            }
        }
    }

    fn distinct(&mut self, t: &'static str, v: &Value) {
        if self.seen.is_none() {
            return;
        }
        let key = (t, held(v));
        if let Some(few) = &mut self.few {
            if let Some(entry) = few.iter_mut().find(|(k, ..)| *k == key) {
                entry.2 += 1;
                return;
            }
            if few.len() < FEW_VALUES {
                few.push((key.clone(), v.clone(), 1));
            } else {
                self.few = None;
            }
        }
        let Some(seen) = &mut self.seen else { return };
        if !seen.contains(&key) {
            if seen.len() >= DISTINCT_CAP {
                self.seen = None;
                return;
            }
            seen.insert(key);
        }
    }

    /// The types counted (in their order), the majority type, and the flags (`mixed_types`
    /// with them), by code.
    fn typed(&self) -> Typed<'_> {
        let types: Vec<(&'static str, &Counter)> = TYPES
            .iter()
            .filter_map(|t| self.types.get(t).map(|c| (*t, c)))
            .collect();
        let majority = types
            .iter()
            .filter(|(t, c)| c.count > 0 && *t != "blank")
            .max_by(|(a, x), (b, y)| {
                let at = |t: &str| TYPES.iter().position(|x| *x == t).unwrap_or(0);
                x.count.cmp(&y.count).then(at(b).cmp(&at(a)))
            })
            .map_or("blank", |(t, _)| *t);
        let mut flags: Vec<(String, Counter)> = self.flags.clone();
        if types.len() > 1 {
            let mut first: Vec<String> = types
                .iter()
                .filter(|(t, _)| *t != majority)
                .flat_map(|(_, c)| c.first.iter().cloned())
                .collect();
            first.sort_by_key(|a| row_of(a));
            first.truncate(FIRST_ADDRESSES);
            let count = types.iter().filter(|(t, _)| *t != majority).map(|(_, c)| c.count).sum();
            flags.push(("mixed_types".to_owned(), Counter { count, first }));
        }
        flags.sort_by(|a, b| a.0.cmp(&b.0));
        Typed { types, majority, flags }
    }

    /// The distinct values with their counts, most common first, when they are few.
    fn listed(&self) -> Option<Value> {
        let (Some(_), Some(few)) = (&self.seen, &self.few) else {
            return None;
        };
        let mut ordered: Vec<&(Key, Value, usize)> = few.iter().collect();
        ordered.sort_by_key(|a| std::cmp::Reverse(a.2));
        let values = ordered
            .into_iter()
            .map(|((t, _), v, n)| {
                let mut item = Map::new();
                item.insert("v".into(), v.clone());
                item.insert("t".into(), Value::from(*t));
                item.insert("count".into(), Value::from(*n));
                Value::Object(item)
            })
            .collect();
        Some(Value::Array(values))
    }

    /// The text lengths: median and longest, in characters and words, and the longest's address.
    fn lengths(&self) -> Option<Value> {
        if let (Some((median_chars, longest)), Some((median_words, most_words))) =
            (median(&self.lengths), median(&self.words))
        {
            let mut lengths = Map::new();
            lengths.insert("median".into(), median_chars);
            lengths.insert("max".into(), Value::from(longest));
            lengths.insert("median_words".into(), median_words);
            lengths.insert("max_words".into(), Value::from(most_words));
            lengths.insert(
                "longest".into(),
                self.longest
                    .as_ref()
                    .map_or(Value::Null, |(_, a)| Value::from(a.as_str())),
            );
            return Some(Value::Object(lengths));
        }
        None
    }

    /// The column's profile as plain data, after `head` (its address, name and range) and
    /// with `tail` (header, description, derived_from) and `allowed` placed as 0.1 places
    /// them (`ColumnStats.as_dict`).
    pub(super) fn stats(
        &self,
        head: Map<String, Value>,
        tail: Map<String, Value>,
        allowed: Vec<Value>,
        date1904: bool,
    ) -> Map<String, Value> {
        let Typed { types, majority, flags } = self.typed();
        let mut out = head;
        out.insert("cells".into(), Value::from(self.cells));
        out.insert("filled".into(), Value::from(self.filled));
        let rows = out.get("rows").and_then(Value::as_u64).unwrap_or(0);
        #[allow(clippy::cast_precision_loss)]
        let fill = if rows > 0 {
            self.filled as f64 / rows as f64
        } else {
            0.0
        };
        out.insert("fill".into(), Value::from(fill));
        out.insert("formulas".into(), Value::from(self.formulas));
        #[allow(clippy::cast_precision_loss)]
        let share = if self.cells > 0 {
            self.formulas as f64 / self.cells as f64
        } else {
            0.0
        };
        out.insert("formula_share".into(), Value::from(share));
        out.insert("type".into(), Value::from(majority));
        out.insert(
            "types".into(),
            Value::Object(types.iter().map(|(t, c)| ((*t).to_owned(), c.json())).collect()),
        );
        out.insert(
            "distinct".into(),
            self.seen.as_ref().map_or(Value::Null, |s| Value::from(s.len())),
        );
        out.extend(tail);
        if let Some(measure) = self.measures.get(majority).filter(|m| m.count > 0) {
            let (low, high, mean) = measure.result(majority, date1904);
            out.insert("min".into(), low);
            out.insert("max".into(), high);
            out.insert("mean".into(), mean);
            out.insert("measured".into(), Value::from(measure.count));
        }
        if let Some(values) = self.listed() {
            out.insert("values".into(), values);
        }
        if let Some(lengths) = self.lengths() {
            out.insert("text_length".into(), lengths);
        }
        if let Some((low, high, count)) = &self.dates {
            let mut dates = Map::new();
            dates.insert("min".into(), Value::from(low.as_str()));
            dates.insert("max".into(), Value::from(high.as_str()));
            dates.insert("measured".into(), Value::from(*count));
            out.insert("date_text".into(), Value::Object(dates));
        }
        if !allowed.is_empty() {
            out.insert("validation".into(), Value::Array(allowed));
        }
        if !flags.is_empty() {
            out.insert(
                "flags".into(),
                Value::Object(flags.iter().map(|(code, c)| (code.clone(), c.json())).collect()),
            );
        }
        let cache: Map<String, Value> = CACHE_STATUSES
            .iter()
            .filter_map(|k| self.cache.get(*k).map(|n| ((*k).to_owned(), Value::from(*n))))
            .collect();
        if !cache.is_empty() {
            out.insert("cache".into(), Value::Object(cache));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_medians_as_python_gives_them() {
        assert_eq!(fsum(&[0.1; 10]), 1.0);
        assert_eq!(fsum(&[1e100, 1.0, -1e100, 1e-100]), 1.0);
        let lengths: HashMap<usize, usize> = [(3, 1), (4, 1)].into_iter().collect();
        assert_eq!(median(&lengths), Some((Value::from(3.5), 4)));
        let lengths: HashMap<usize, usize> = [(3, 2), (9, 1)].into_iter().collect();
        assert_eq!(median(&lengths), Some((Value::from(3), 9)));
        assert_eq!(row_of("'My Sheet'!AB120"), 120);
        assert_eq!(held(&Value::from(1)), held(&Value::from(1.0)));
    }
}
