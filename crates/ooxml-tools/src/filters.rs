//! Owns: what every tool with filters says of a filter that finds nothing, in one form: a
//! text written with quotes round it that only its text without them finds, read so
//! ([`unquoted`], `unquoted` in the reply), and a filter that finds no rows, named by its
//! place, column and operator with some values its column has (`where_unmatched`).
//!
//! The warnings name places, columns and operators; the values are in the reply's data
//! alone (no cell text in diagnostics).
//!
//! Must not: read a cell or decide what a filter finds (each tool's engine does).

use serde_json::{json, Map, Value};

/// The quotes a text is written in by mistake: one outer pair is taken off.
const PAIRS: [(char, char); 4] = [
    ('"', '"'),
    ('\'', '\''),
    ('\u{201c}', '\u{201d}'),
    ('\u{2018}', '\u{2019}'),
];

/// The most values given of a column, and the most characters of each.
const VALUES: usize = 5;
const CHARS: usize = 40;

/// The most filters whose column's values are given (the warnings name every one).
const FILTERS: usize = 5;

/// `text` without the one pair of quotes round it; `None` where it has none, or nothing
/// but white space inside.
#[must_use]
pub fn unquoted(text: &str) -> Option<&str> {
    let mut chars = text.trim().chars();
    let pair = (chars.next()?, chars.next_back()?);
    let inner = chars.as_str();
    (PAIRS.contains(&pair) && !inner.trim().is_empty()).then_some(inner)
}

/// Some values a column has.
#[derive(Debug, Clone, PartialEq)]
pub enum Has {
    /// Different texts, the first met.
    Texts(Sample),
    /// The least and the greatest value.
    Range(Value, Value),
}

impl Has {
    /// What a warning calls them: some are never called the column's values.
    fn what(&self) -> &'static str {
        match self {
            Has::Texts(sample) if sample.some => "some values",
            Has::Texts(_) => "the values",
            Has::Range(..) => "the least and greatest value",
        }
    }
}

/// The first different texts met, each cut short, and whether there may be more.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sample {
    texts: Vec<String>,
    /// Not every value of the column is among them, or whole.
    pub some: bool,
}

impl Sample {
    /// Whether no text more would change it.
    #[must_use]
    pub fn full(&self) -> bool {
        self.some && self.texts.len() >= VALUES
    }

    /// Takes `text` in, where there is room and it is new. Cheap once full.
    pub fn add(&mut self, text: &str) {
        if self.full() {
            return;
        }
        let cut = text.char_indices().nth(CHARS).map(|(at, _)| at);
        let shown = cut.and_then(|at| text.get(..at)).unwrap_or(text);
        self.some |= cut.is_some();
        let known = |t: &String| t.strip_suffix('\u{2026}').filter(|_| cut.is_some()).unwrap_or(t) == shown;
        if self.texts.iter().any(known) {
            return;
        }
        if self.texts.len() >= VALUES {
            self.some = true;
            return;
        }
        self.texts.push(if cut.is_some() {
            format!("{shown}\u{2026}")
        } else {
            shown.to_owned()
        });
    }
}

/// A filter that finds no rows of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Unmatched {
    /// Where the call gives it, as a JSON pointer (`/where/0`).
    pub at: String,
    /// Its column.
    pub column: String,
    /// Its operator.
    pub op: String,
    /// Its column's type.
    pub kind: String,
    /// Some values of the column; `None` where it holds none.
    pub has: Option<Has>,
}

/// What a call's filters are said to have done.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filters {
    /// The values read without their quotes: each one's place in the call (a JSON pointer:
    /// `/where/0/value`), its column (none where every column is searched) and the text.
    pub unquoted: Vec<(String, Option<String>, String)>,
    /// The filters that find no rows alone, where the call finds none.
    pub unmatched: Vec<Unmatched>,
    /// Why no row is found though each filter finds some alone.
    pub together: Option<&'static str>,
}

/// [`Filters::together`] of a table's filters.
pub const NONE_MEETS_ALL: &str = "each filter finds rows alone, but no row meets them all";

/// A JSON pointer as a message names the place: `where[0].value`.
fn named(pointer: &str) -> String {
    let mut out = String::new();
    for step in pointer.split('/').filter(|s| !s.is_empty()) {
        if step.bytes().all(|b| b.is_ascii_digit()) {
            out.push_str(&format!("[{step}]"));
        } else {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(step);
        }
    }
    out
}

impl Filters {
    /// `arguments` with each value as it was read: the call a record keeps, which gives the
    /// same rows again whatever its table holds by then.
    pub fn apply(&self, arguments: &mut Map<String, Value>) {
        let mut whole = Value::Object(std::mem::take(arguments));
        for (at, _, text) in &self.unquoted {
            if let Some(value) = whole.pointer_mut(at) {
                *value = Value::from(text.as_str());
            }
        }
        if let Value::Object(map) = whole {
            *arguments = map;
        }
    }

    /// Says it: the values in `data` (`unquoted`, `where_unmatched`), the places in
    /// `warnings`.
    pub fn report(&self, data: &mut Map<String, Value>, warnings: &mut Vec<String>) {
        for (at, column, _) in &self.unquoted {
            let holds = column
                .as_ref()
                .map_or_else(|| "no value holds".to_owned(), |c| format!("no value of {c} holds"));
            warnings.push(format!(
                "{} read without its quotes: {holds} them (see unquoted)",
                named(at)
            ));
        }
        if !self.unquoted.is_empty() {
            let read = |(at, _, v): &(String, Option<String>, String)| json!({"at": named(at), "v": v});
            data.insert("unquoted".into(), self.unquoted.iter().map(read).collect());
        }
        for (i, u) in self.unmatched.iter().enumerate() {
            let has = match &u.has {
                None => format!("{} holds no values", u.column),
                Some(has) if i < FILTERS => format!("where_unmatched gives {} of {}", has.what(), u.column),
                Some(_) => "check its value".to_owned(),
            };
            warnings.push(format!("{} ({} {}) finds no rows: {has}", named(&u.at), u.column, u.op));
        }
        if !self.unmatched.is_empty() {
            let listed = self.unmatched.iter().take(FILTERS).map(Unmatched::json).collect();
            data.insert("where_unmatched".into(), listed);
        }
        warnings.extend(self.together.map(str::to_owned));
    }
}

impl Unmatched {
    fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("at".into(), Value::from(named(&self.at)));
        out.insert("column".into(), Value::from(self.column.as_str()));
        out.insert("t".into(), Value::from(self.kind.as_str()));
        match &self.has {
            Some(Has::Texts(sample)) => {
                out.insert("has".into(), Value::from(sample.texts.clone()));
                if sample.some {
                    out.insert("some".into(), Value::Bool(true));
                }
            }
            Some(Has::Range(least, greatest)) => {
                out.insert("least".into(), least.clone());
                out.insert("greatest".into(), greatest.clone());
            }
            None => {}
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_outer_pair_of_quotes_is_taken_off() {
        for (text, inner) in [
            ("\"Access\"", Some("Access")),
            ("'Access'", Some("Access")),
            ("\u{201c}Access\u{201d}", Some("Access")),
            ("\u{2018}Access\u{2019}", Some("Access")),
            (" \"\"Access\"\" ", Some("\"Access\"")),
            ("Access", None),
            ("\"Access", None),
            ("\"Access'", None),
            ("\"", None),
            ("\"\"", None),
            ("\" \"", None),
        ] {
            assert_eq!(unquoted(text), inner, "{text}");
        }
    }

    #[test]
    fn a_sample_is_few_short_different_texts() {
        let mut sample = Sample::default();
        for text in ["a", "b", "a"] {
            sample.add(text);
        }
        assert!(!sample.some);
        let long = "x".repeat(60);
        for text in [&long, &long, "c", "d", "e"] {
            sample.add(text);
        }
        assert!(sample.some);
        assert_eq!(sample.texts.len(), VALUES);
        assert_eq!(sample.texts[2].chars().count(), CHARS + 1);
    }

    #[test]
    fn the_values_are_in_the_data_and_never_in_a_warning() {
        let mut sample = Sample::default();
        sample.add("Backup");
        let filters = Filters {
            unquoted: vec![("/where/0/values/1".into(), Some("part".into()), "Access".into())],
            unmatched: vec![Unmatched {
                at: "/where/1".into(),
                column: "part".into(),
                op: "eq".into(),
                kind: "text".into(),
                has: Some(Has::Texts(sample)),
            }],
            together: None,
        };
        let (mut data, mut warnings) = (Map::new(), Vec::new());
        filters.report(&mut data, &mut warnings);
        assert_eq!(
            warnings,
            [
                "where[0].values[1] read without its quotes: no value of part holds them (see unquoted)",
                "where[1] (part eq) finds no rows: where_unmatched gives the values of part",
            ]
        );
        assert_eq!(
            Value::Object(data),
            json!({"unquoted": [{"at": "where[0].values[1]", "v": "Access"}],
                   "where_unmatched": [{"at": "where[1]", "column": "part", "t": "text", "has": ["Backup"]}]})
        );
        let Value::Object(mut arguments) = json!({"where": [{"values": ["x", "\"Access\""]}]}) else {
            return;
        };
        filters.apply(&mut arguments);
        assert_eq!(
            Value::Object(arguments),
            json!({"where": [{"values": ["x", "Access"]}]})
        );
    }
}
