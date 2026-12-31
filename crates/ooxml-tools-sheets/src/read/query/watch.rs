//! Owns: what a pass over rows keeps to say of filters that find nothing: which values
//! written in quotes the column holds only without them ([`Quoted`], [`settle`]), and per
//! filter whether a row passed it alone, with some values of its column until one does
//! ([`Watch`], [`unmatched`]).
//!
//! Must not: word a warning (`ooxml_tools::filters` does) or read a cell.

use super::filter::{key, ordered, Key, Test};
use super::{Seen, MOMENTS, TYPES};
use ooxml_tools::filters::{Has, Sample, Unmatched, NONE_MEETS_ALL};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};

/// A value written in quotes: its test (by place among the tests; none for a pivot's
/// value), its place in the call, and the tests of it as written and without its quotes.
#[derive(Debug)]
pub(in crate::read) struct Quoted {
    test: Option<usize>,
    at: String,
    pub(in crate::read) text: String,
    pub(in crate::read) inner: String,
    written: Test,
    bare: Test,
    /// Whether a value of the column meets each.
    found: (bool, bool),
}

impl Quoted {
    /// The quoted values of `tests`, the call's `where` in order.
    pub(in crate::read) fn of(tests: &[Test]) -> Vec<Quoted> {
        let each = tests.iter().enumerate();
        each.flat_map(|(i, test)| {
            let quoted = test.quoted().into_iter();
            quoted.map(move |(place, text, inner)| {
                Quoted::new((Some(i), format!("/where/{i}/{place}")), test, text, inner)
            })
        })
        .collect()
    }

    /// The value `text` (`inner` without its quotes) of the call's place `at`, as `test` (at
    /// `place` among the filters' tests, if one of them) compares one.
    pub(in crate::read) fn new(
        (place, at): (Option<usize>, String),
        test: &Test,
        text: String,
        inner: String,
    ) -> Quoted {
        Quoted {
            test: place,
            at,
            written: test.of_one(&text),
            bare: test.of_one(&inner),
            text,
            inner,
            found: (false, false),
        }
    }

    /// The place of the column it is compared with.
    pub(in crate::read) fn offset(&self) -> usize {
        self.written.offset
    }

    /// Reads each of `quoted` (settled) without its quotes in its test: the values read so.
    pub(in crate::read) fn read(quoted: Vec<Quoted>, tests: &mut [Test]) -> Vec<(String, Option<String>, String)> {
        let mut out = Vec::with_capacity(quoted.len());
        for q in quoted {
            if let Some(test) = q.test.and_then(|i| tests.get_mut(i)) {
                test.read_as(&q.text, &q.inner);
            }
            out.push((q.at, Some(q.written.column), q.inner));
        }
        out
    }
}

/// Keeps of `quoted` the values to read without their quotes: those of a text column none of
/// whose values meets them as written, and one does without. One pass over their columns;
/// none without a quoted value.
///
/// # Errors
/// As `value`'s.
pub(in crate::read) fn settle(
    quoted: &mut Vec<Quoted>,
    count: usize,
    date1904: bool,
    value: impl Fn(usize, usize) -> Result<Map<String, Value>, ToolError>,
) -> Result<(), ToolError> {
    let mut offsets: Vec<usize> = quoted.iter().map(Quoted::offset).collect();
    offsets.sort_unstable();
    offsets.dedup();
    for offset in offsets {
        let mut types = [0_usize; TYPES.len()];
        for position in 1..=count {
            let mut open = quoted
                .iter_mut()
                .filter(|q| q.offset() == offset && !q.found.0)
                .peekable();
            if open.peek().is_none() {
                break;
            }
            let json = value(position, offset)?;
            let seen = Seen::of(&json);
            if let Some(n) = TYPES.iter().position(|t| *t == seen.t).and_then(|at| types.get_mut(at)) {
                *n += 1;
            }
            for q in open {
                q.found.0 = q.written.passes(&seen, date1904);
                q.found.1 = q.found.1 || q.bare.passes(&seen, date1904);
            }
        }
        let most = TYPES.iter().zip(types).filter(|(t, _)| **t != "blank");
        // (a tie goes to the type listed first, as a column's type does)
        let most = most.rev().max_by_key(|(_, n)| *n).map_or("blank", |(t, _)| *t);
        let text = matches!(most, "text" | "list");
        quoted.retain(|q| q.offset() != offset || text && q.found == (false, true));
    }
    Ok(())
}

/// What a pass keeps of one filter: per type met (its column's is known at the end),
/// whether a value of the type passed, and some of its values until one does.
#[derive(Debug, Default)]
pub(in crate::read) struct Watch {
    types: Vec<Met>,
}

#[derive(Debug)]
struct Met {
    t: &'static str,
    passed: bool,
    texts: Sample,
    range: Option<[(Key, Value); 2]>,
}

impl Watch {
    /// One for each of `tests`.
    pub(in crate::read) fn each(tests: &[Test]) -> Vec<Watch> {
        tests.iter().map(|_| Watch::default()).collect()
    }

    /// Takes a row's values (`seen`, by test) in, each tested: whether the row passes all of
    /// `tests`.
    pub(super) fn row<'v>(
        watches: &mut [Watch],
        tests: &[Test],
        seen: impl Fn(&Test) -> Option<Seen<'v>>,
        date1904: bool,
    ) -> bool {
        let mut passes = true;
        for (test, watch) in tests.iter().zip(watches) {
            let value = seen(test);
            let passed = value.as_ref().is_some_and(|v| test.passes(v, date1904));
            if let Some(value) = &value {
                watch.see(value, passed, date1904);
            }
            passes &= passed;
        }
        passes
    }

    /// Takes one row's value in, `passed` or not.
    pub(in crate::read) fn see(&mut self, value: &Seen<'_>, passed: bool, date1904: bool) {
        let at = self.types.iter().position(|m| m.t == value.t).unwrap_or_else(|| {
            let t = TYPES.iter().copied().find(|t| *t == value.t).unwrap_or("blank");
            self.types.push(Met {
                t,
                passed: false,
                texts: Sample::default(),
                range: None,
            });
            self.types.len() - 1
        });
        let Some(met) = self.types.get_mut(at) else { return };
        met.passed |= passed;
        if met.passed {
            return;
        }
        match met.t {
            "blank" => {}
            t if matches!(t, "number" | "percent") || MOMENTS.contains(&t) => {
                if let Some(k) = key(value, t, date1904) {
                    met.reach(k, value.v);
                }
            }
            _ => match value.v {
                Value::String(s) => met.texts.add(s),
                Value::Array(items) => items.iter().filter_map(Value::as_str).for_each(|s| met.texts.add(s)),
                other => met.texts.add(&other.to_string()),
            },
        }
    }
}

impl Met {
    /// The range of its values with `k` (shown `v`) in it.
    fn reach(&mut self, k: Key, v: &Value) {
        let Some([least, greatest]) = &mut self.range else {
            self.range = Some([(k.clone(), v.clone()), (k, v.clone())]);
            return;
        };
        if ordered(&k, &least.0).is_some_and(|o| o.is_lt()) {
            *least = (k, v.clone());
        } else if ordered(&k, &greatest.0).is_some_and(|o| o.is_gt()) {
            *greatest = (k, v.clone());
        }
    }
}

/// For a pass that matched no row: the filters no row passed alone (each test of the call's
/// `where` in order, with its column's type and its watch), or, where each finds rows, that
/// none meets them all.
pub(in crate::read) fn unmatched<'t>(
    tests: impl Iterator<Item = ((&'t Test, &'static str), &'t Watch)>,
) -> (Vec<Unmatched>, Option<&'static str>) {
    let (mut out, mut count) = (Vec::new(), 0);
    for (i, ((test, t), watch)) in tests.enumerate() {
        count += 1;
        let passed = |m: &Met| m.passed && (!test.compares || m.t == t);
        if watch.types.is_empty() || watch.types.iter().any(passed) {
            continue;
        }
        let met = watch.types.iter().find(|m| m.t == t && t != "blank");
        let has = met.map(|m| match &m.range {
            Some([least, greatest]) => Has::Range(least.1.clone(), greatest.1.clone()),
            None => Has::Texts(m.texts.clone()),
        });
        out.push(Unmatched {
            at: format!("/where/{i}"),
            column: test.column.clone(),
            op: test.op.to_owned(),
            kind: t.to_owned(),
            has,
        });
    }
    let together = (out.is_empty() && count > 1).then_some(NONE_MEETS_ALL);
    (out, together)
}
