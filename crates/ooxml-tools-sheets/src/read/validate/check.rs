//! Owns: one column's checks, cell by cell (xlsx-agent 0.1.43's `schema._Check`): a formula
//! without a cached value, a blank where a value is required, the type (nothing coerced: a
//! declared column's list checked as text, item by item, each code once per cell), the range,
//! the step on the decimals, the allowed values and the column's own drop-down list (text
//! compared exactly or case aside, with a hint where it would match but for case or outer
//! space), the pattern, and a repeated value, cells keyed as a table's keys are.
//!
//! Must not: give a cell's content in a problem.

use super::super::page::ReadValue;
use super::super::query::filter::{key, operand, ordered, strip, Key};
use super::super::query::Seen;
use super::report::{number, Details};
use super::schema::ColumnSpec;
use crate::dataset::key_text_of;
use ooxml_base::pyfmt::repr_float;
use ooxml_base::pystr::casefold;
use ooxml_sheets::exact::{on_step, Ratio};
use ooxml_tools::pyre::Unsupported;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// What a cell is the same as another by (0.1's `_identity`): its key text (text exactly, a
/// whole number's digits), else its type and value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Identity {
    Key(String),
    Typed(String, String),
}

impl Identity {
    pub(super) fn of(t: &str, v: &Value) -> Identity {
        if let Some(text) = key_text_of(t, v) {
            return Identity::Key(text);
        }
        let value = match v {
            Value::String(text) => text.clone(),
            Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), |f| repr_float(f + 0.0)),
            other => other.to_string(),
        };
        Identity::Typed(t.to_owned(), value)
    }
}

/// An allowed value as a set holds it: a key Python's `==` and `hash` would find.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Member {
    Number(u64),
    Moment(i64),
    Text(String),
    Bool(bool),
}

impl Member {
    fn of(key: &Key) -> Option<Member> {
        Some(match key {
            Key::Number(n) => Member::Number((n + 0.0).to_bits()),
            Key::Moment(m) => Member::Moment(*m),
            Key::Text(t) => Member::Text(t.clone()),
            Key::Bool(b) => Member::Bool(*b),
            Key::List(_) => return None,
        })
    }
}

/// The allowed values of one list, read as values of one type: as given (folded when case
/// is ignored), folded, and stripped and folded.
#[derive(Debug, Default)]
struct Sets {
    own: HashSet<Member>,
    folded: HashSet<String>,
    stripped: HashSet<String>,
}

impl Sets {
    /// `allowed` read as values of type `t` (those that are not one left out).
    fn of(allowed: &[Value], t: &str, ignore: bool, date1904: bool) -> Sets {
        let mut sets = Sets::default();
        for key in allowed.iter().filter_map(|raw| operand(raw, t, date1904)) {
            match (&key, t) {
                (Key::Text(text), "text") => {
                    sets.folded.insert(casefold(text));
                    sets.stripped.insert(casefold(strip(text)));
                    let own = if ignore { casefold(text) } else { text.clone() };
                    sets.own.insert(Member::Text(own));
                }
                _ => {
                    if let Some(member) = Member::of(&key) {
                        sets.own.insert(member);
                    }
                }
            }
        }
        sets
    }

    /// Whether `value` is among them, else the hint (0.1's `_member`).
    fn among(&self, value: &Seen<'_>, ignore: bool, date1904: bool) -> Among {
        let t = value.t;
        if t == "text" {
            let Some(text) = value.v.as_str() else {
                return Among::No(None);
            };
            let folded = casefold(text);
            let own = if ignore { folded.clone() } else { text.to_owned() };
            if self.own.contains(&Member::Text(own)) {
                return Among::Yes;
            }
            if !ignore && self.folded.contains(&folded) {
                return Among::No(Some("case_differs"));
            }
            if self.stripped.contains(&casefold(strip(text))) {
                return Among::No(Some("space_differs"));
            }
            return Among::No(None);
        }
        match key(value, t, date1904).as_ref().and_then(Member::of) {
            Some(member) if self.own.contains(&member) => Among::Yes,
            _ => Among::No(None),
        }
    }
}

/// Whether a value is among the allowed: it is, or the hint why not (`case_differs`,
/// `space_differs`), or not.
enum Among {
    Yes,
    No(Option<&'static str>),
}

/// Which list a value is checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Which {
    Enum,
    List,
}

/// One column's checks.
pub(super) struct Check {
    pub(super) spec: ColumnSpec,
    /// The column as the table spells it.
    pub(super) name: String,
    /// Its place among the table's columns.
    pub(super) offset: usize,
    required: bool,
    date1904: bool,
    /// The values of the column's own drop-down lists.
    list: Option<Vec<Value>>,
    enum_values: Option<Vec<Value>>,
    /// The values met, each with the first cell holding it (`unique`).
    seen: Option<HashMap<Identity, String>>,
    sets: HashMap<(Which, String), Sets>,
}

/// A problem a check found in a cell: its code and details.
pub(super) type Found = Vec<(&'static str, Details)>;

impl Check {
    pub(super) fn new(
        spec: ColumnSpec,
        (name, offset): (String, usize),
        required: bool,
        list: Option<Vec<Value>>,
        date1904: bool,
    ) -> Check {
        let enum_values = spec
            .allowed
            .as_ref()
            .map(|values| values.iter().map(|v| Value::from(v.as_str())).collect());
        let seen = spec.unique.then(HashMap::new);
        Check {
            spec,
            name,
            offset,
            required,
            date1904,
            list,
            enum_values,
            seen,
            sets: HashMap::new(),
        }
    }

    /// The problems of `value`, in the order 0.1 met them.
    ///
    /// # Errors
    /// A pattern whose search gave up.
    pub(super) fn run(&mut self, value: &ReadValue) -> Result<Found, Unsupported> {
        let json = &value.json;
        let mut found = Found::new();
        if json.get("issue").and_then(Value::as_str) == Some("no_cached_value") {
            found.push(("no_cached_value", Vec::new()));
            return Ok(found);
        }
        let seen = Seen::of(json);
        if seen.t == "blank" {
            if self.required {
                found.push(("required_blank", Vec::new()));
            }
            return Ok(found);
        }
        if let Some(expected) = self.spec.column_type {
            if seen.t != expected && !(seen.t == "list" && expected == "text") {
                let mut details: Details = vec![("expected", Value::from(expected)), ("found", Value::from(seen.t))];
                if let Some(issue) = json.get("issue").filter(|i| !i.is_null()) {
                    details.push(("issue", issue.clone()));
                }
                found.push(("wrong_type", details));
                return Ok(found);
            }
        }
        if seen.t == "list" {
            for item in seen.v.as_array().into_iter().flatten() {
                let text = Seen {
                    t: "text",
                    v: item,
                    serial: None,
                };
                for (code, details) in self.value(&text)? {
                    if !found.iter().any(|(c, _)| *c == code) {
                        found.push((code, details));
                    }
                }
            }
        } else {
            found.extend(self.value(&seen)?);
        }
        if let Some(seen_values) = &mut self.seen {
            let identity = Identity::of(seen.t, seen.v);
            let a = json.get("a").and_then(Value::as_str).unwrap_or_default();
            match seen_values.get(&identity) {
                Some(first) => found.push(("duplicate_value", vec![("first", Value::from(first.as_str()))])),
                None => {
                    seen_values.insert(identity, a.to_owned());
                }
            }
        }
        Ok(found)
    }

    /// The checks of one value of the column's type (an item of a list as text).
    fn value(&mut self, value: &Seen<'_>) -> Result<Found, Unsupported> {
        let mut found = Found::new();
        let spec = &self.spec;
        if spec.low.is_some() || spec.high.is_some() {
            if let Some(k) = key(value, value.t, self.date1904) {
                let below = spec
                    .low
                    .as_ref()
                    .is_some_and(|low| ordered(&k, low) == Some(Ordering::Less));
                let above = spec
                    .high
                    .as_ref()
                    .is_some_and(|high| ordered(&k, high) == Some(Ordering::Greater));
                if below || above {
                    let shown = spec
                        .shown
                        .iter()
                        .map(|(b, raw)| (*b, Value::from(raw.as_str())))
                        .collect();
                    found.push(("out_of_range", shown));
                }
            }
        }
        if let (Some((step, step_number)), Value::Number(n)) = (&spec.step, value.v) {
            let exact = match n.as_i64() {
                Some(whole) => Some(Ratio::whole(whole)),
                None => n.as_f64().and_then(Ratio::of_repr),
            };
            if let Some(exact) = exact {
                if !on_step(&exact, &spec.base.0, step) {
                    found.push((
                        "off_step",
                        vec![("step", number(*step_number)), ("base", number(spec.base.1))],
                    ));
                }
            }
        }
        let case = if spec.ignore_case { "ignore" } else { "exact" };
        let lists = [
            (Which::Enum, &self.enum_values, "not_in_enum", "enum_size"),
            (Which::List, &self.list, "not_in_list", "list_size"),
        ];
        for (which, allowed, code, size) in lists {
            let Some(allowed) = allowed else { continue };
            let sets = self
                .sets
                .entry((which, value.t.to_owned()))
                .or_insert_with(|| Sets::of(allowed, value.t, spec.ignore_case, self.date1904));
            if let Among::No(hint) = sets.among(value, spec.ignore_case, self.date1904) {
                let mut details: Details = vec![(size, Value::from(allowed.len())), ("case", Value::from(case))];
                if let Some(hint) = hint {
                    details.push(("hint", Value::from(hint)));
                }
                found.push((code, details));
            }
        }
        if let (Some(pattern), "text", Value::String(text)) = (&self.spec.pattern, value.t, value.v) {
            if !pattern.matches(text)? {
                found.push(("pattern_mismatch", Vec::new()));
            }
        }
        Ok(found)
    }
}
