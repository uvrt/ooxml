//! Owns: a run of like slides compared shape by shape, measured and never judged
//! (pptx-agent 0.1.27's `compare.Comparison`): given the groups of corresponding shapes
//! ([`crate::matching::match_shapes`]) with each shape's measured values ([`Shape`]), per
//! property the value most of them have (the majority) or a reference slide's, and the
//! shapes that differ -- a *near-miss* within the tolerance (a colour within
//! [`NEAR_CHANNEL`] per channel), apart from the larger differences -- each with the
//! one-call fix where a tool writes the value ([`compare`], said by [`Comparison::to_json`]).
//!
//! - A group on fewer slides than all is reported: `missing_on` the slides without it when
//!   it is on more than half of them, `only` its shapes when on half or fewer (with a
//!   reference: `only` the groups the reference has no shape in).
//! - A name group whose names differ reports `name` first (no fix).
//! - Fixes: `ppt_set_shape` items for a box, fill or outline, `ppt_format_text` items for
//!   text (`size: 0` where the majority's size is the layout's and the shape's layout gives
//!   the same); every text-layout difference is fixed, not only a near-miss.
//! - A table is compared inside: its header row's height, fill and text size, its body rows'
//!   height (with their counts, `rows`, as context), column widths, cells' insets and
//!   borders; every one that differs is fixed (`ppt_edit_table` calls, or `ppt_format_text`
//!   items for the header's size and the insets) but widths across other column counts and
//!   borders.
//! - A shape with text against one without any is one line, `text` `filled` here and `empty`
//!   there, and so are texts of other paragraph levels: nothing is said of the properties of a
//!   text only one of them has.
//! - Differences that are equal on several shapes are one entry with one fix ([`alike`]).
//!
//! Must not: read a deck or measure a shape (the caller's: `ooxml-tools-slides`).

pub mod alike;

use crate::matching::By;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The default near-miss tolerance, points: boxes, text sizes and outline widths.
pub const WITHIN: f64 = 2.0;
/// Two colours are a near-miss when no channel differs by more than this (of 255).
pub const NEAR_CHANNEL: i64 = 8;
/// A group's key for the reference's shape (no slide id is below 256).
pub const REFERENCE: u32 = 0;

/// What is compared, in the order reported.
pub const PROPERTIES: [&str; 27] = [
    "x",
    "y",
    "w",
    "h",
    "size",
    "color",
    "font",
    "align",
    "line_spacing",
    "space_before",
    "space_after",
    "bullet",
    "anchor",
    "autofit",
    "direction",
    "fill",
    "line",
    "line_width",
    "shadow",
    "soft_edge",
    "header_h",
    "header_fill",
    "header_size",
    "row_h",
    "widths",
    "insets",
    "borders",
];
const NUMERIC: [&str; 12] = [
    "x",
    "y",
    "w",
    "h",
    "size",
    "line_width",
    "soft_edge",
    "header_h",
    "header_size",
    "row_h",
    "space_before",
    "space_after",
];
/// A text's layout per paragraph level: each level's first paragraph's value, `mixed` when
/// another of the level differs.
pub const PARAGRAPH: [&str; 5] = ["align", "line_spacing", "space_before", "space_after", "bullet"];
/// A text frame's layout, as it applies.
pub const FRAME: [&str; 3] = ["anchor", "autofit", "direction"];
/// Compared element by element, each within the tolerance.
const SERIES: [&str; 2] = ["widths", "insets"];
/// What only a text has; a table has [`SERIES`]' insets too.
const OF_TEXT: [&str; 3] = ["size", "color", "font"];
const COLOURS: [&str; 4] = ["color", "fill", "line", "header_fill"];

/// A measured value.
#[derive(Debug, Clone, PartialEq)]
pub enum Measure {
    /// A number: points, a multiple.
    Number(f64),
    /// A word, a colour (`#RRGGBB`), `mixed`.
    Text(String),
    /// Points, element by element (insets: left, top, right, bottom).
    Series(Vec<f64>),
}

impl Measure {
    /// As 0.1 writes it: a whole number as an integer.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Measure::Number(n) => number(*n),
            Measure::Text(t) => Value::from(t.as_str()),
            Measure::Series(s) => s.iter().map(|n| number(*n)).collect(),
        }
    }
}

/// A number as 0.1 writes one: whole as an integer.
#[must_use]
pub fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        #[allow(clippy::cast_possible_truncation, reason = "checked whole and small")]
        return Value::from(value as i64);
    }
    Value::from(value)
}

/// A shape's value of one property.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// The value.
    pub value: Measure,
    /// Where it comes from (`slide`, `layout`, `master`, `default`), where that matters.
    pub source: Option<&'static str>,
    /// What a fix writes to give a shape this value: a colour's text for a fill, outline or
    /// text colour; the `ppt_format_text` keys for a text's layout; `None` where no tool
    /// writes it.
    pub fix: Option<Value>,
    /// A table's body rows, the context of its row height (`row_h`).
    pub rows: Option<usize>,
}

impl Measured {
    /// `value` with nothing else.
    #[must_use]
    pub fn of(value: Measure) -> Measured {
        Measured {
            value,
            source: None,
            fix: None,
            rows: None,
        }
    }
}

/// A paragraph of a shape's text, as its fixes address it.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    /// `a:pPr@lvl`.
    pub level: i64,
    /// Whether it has text but white space.
    pub text: bool,
    /// The size its layout or master gives its level, points, unscaled.
    pub template_size: Option<f64>,
}

/// A shape as compared: its address, name, values and what its fixes need.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// `256.4`, as the tools take it.
    pub address: String,
    /// `cNvPr@name`.
    pub name: Option<String>,
    /// Its values by (index in [`PROPERTIES`], paragraph level: 0 but for a text's).
    pub values: BTreeMap<(usize, i64), Measured>,
    /// Its text's paragraphs.
    pub paragraphs: Vec<Paragraph>,
    /// The levels whose text the slide sizes other than its layout does.
    pub overrides: Vec<i64>,
    /// A table's rows, as its fixes address them.
    pub table: Option<TableRows>,
}

/// A table's rows as its fixes address them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRows {
    /// Its rows.
    pub rows: usize,
    /// Whether its first row is a header (the Header Row flag on, more than one row).
    pub header: bool,
}

impl TableRows {
    /// Its body rows' indexes.
    fn body(self) -> Vec<usize> {
        (usize::from(self.header)..self.rows).collect()
    }
}

impl Shape {
    fn named(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| !n.is_empty())
    }
}

/// Corresponding shapes on the slides: each by its slide's key ([`REFERENCE`] for the
/// reference's), in the order of the slides.
#[derive(Debug, Clone)]
pub struct Group<'a> {
    /// How they were matched.
    pub by: By,
    /// The shapes.
    pub shapes: Vec<(u32, &'a Shape)>,
}

/// The reference a run is compared with: its slide's id and what its addresses are written
/// after (`d2/` for another deck's).
#[derive(Debug, Clone, Copy)]
pub struct Reference<'a> {
    /// Its slide id.
    pub slide: u32,
    /// The prefix of its addresses.
    pub prefix: &'a str,
}

/// A run of slides compared: what differs, not yet said ([`Comparison::to_json`]).
#[derive(Debug, Clone)]
pub struct Comparison {
    slides: Vec<Value>,
    matched: usize,
    /// How many matched shapes differ or are missing somewhere.
    pub differing: usize,
    /// The differences told once ([`Comparison::grouped`]).
    alike: Vec<Value>,
    entries: Vec<Entry>,
    only: Vec<Value>,
    reference: Option<String>,
}

/// A matched shape's differences, or those several shapes share ([`alike`]).
#[derive(Debug, Clone)]
struct Entry {
    head: Map<String, Value>,
    /// Its names, where they differ.
    names: Vec<Value>,
    differ: Vec<Difference>,
    missing_on: Vec<Value>,
}

impl Entry {
    fn is_empty(&self) -> bool {
        self.names.is_empty() && self.differ.is_empty() && self.missing_on.is_empty()
    }

    fn to_json(&self) -> Value {
        let mut out = self.head.clone();
        let differ: Vec<Value> = self
            .names
            .iter()
            .cloned()
            .chain(self.differ.iter().map(Difference::to_json))
            .collect();
        if !differ.is_empty() {
            out.insert("differ".into(), Value::Array(differ));
        }
        if !self.missing_on.is_empty() {
            out.insert("missing_on".into(), Value::Array(self.missing_on.clone()));
        }
        Value::Object(out)
    }
}

/// The comparison of `slides` (their ids).
#[must_use]
pub fn compare(groups: &[Group<'_>], slides: &[u32], within: f64, reference: Option<Reference<'_>>) -> Comparison {
    let (entries, only) = match reference {
        Some(reference) => reference_entries(groups, slides, within, reference.prefix),
        None => majority_entries(groups, slides, within),
    };
    Comparison {
        slides: slides.iter().map(|id| Value::from(format!("s:{id}"))).collect(),
        matched: groups.len(),
        differing: entries.len(),
        alike: Vec::new(),
        entries,
        only,
        reference: reference.map(|r| format!("{}s:{}", r.prefix, r.slide)),
    }
}

impl Comparison {
    /// How many entries tell equal differences of several shapes.
    #[must_use]
    pub fn alike_count(&self) -> usize {
        self.alike.len()
    }

    /// As 0.1's `Comparison.to_json` gives it:
    /// `{"slides", "matched", "agree", "shapes", "only", "reference"?}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "slides": self.slides,
            "matched": self.matched,
            "agree": self.matched - self.differing - self.only.len(),
            "shapes": self.alike.iter().cloned().chain(self.entries.iter().map(Entry::to_json)).collect::<Vec<_>>(),
            "only": self.only,
        });
        if let (Some(reference), Value::Object(map)) = (&self.reference, &mut out) {
            map.insert("reference".into(), Value::from(reference.as_str()));
        }
        out
    }
}

fn head(shape: &Shape, by: By) -> Map<String, Value> {
    let mut head = Map::new();
    head.insert("shape".into(), Value::from(shape.address.as_str()));
    if let Some(name) = shape.named() {
        head.insert("name".into(), Value::from(name));
    }
    if by == By::Position {
        head.insert("by".into(), Value::from("position"));
    }
    head
}

fn addresses<'s>(shapes: impl Iterator<Item = &'s Shape>) -> Value {
    shapes.map(|s| Value::from(s.address.as_str())).collect()
}

fn missing(group: &Group<'_>, slides: &[u32]) -> Vec<Value> {
    slides
        .iter()
        .filter(|id| !group.shapes.iter().any(|(k, _)| k == *id))
        .map(|id| Value::from(format!("s:{id}")))
        .collect()
}

fn majority_entries(groups: &[Group<'_>], slides: &[u32], within: f64) -> (Vec<Entry>, Vec<Value>) {
    let total = slides.len();
    let (mut entries, mut only) = (Vec::new(), Vec::new());
    for group in groups {
        let Some((_, first)) = group.shapes.first() else {
            continue;
        };
        let mut entry = head(first, group.by);
        let count = group.shapes.len();
        if count * 2 <= total && count < total {
            entry.insert("shapes".into(), addresses(group.shapes.iter().map(|(_, s)| *s)));
            only.push(Value::Object(entry));
            continue;
        }
        let names = if group.by == By::Name {
            name_difference(group, None)
        } else {
            Vec::new()
        };
        entries.push(Entry {
            head: entry,
            names,
            differ: majority_differences(group, within),
            missing_on: missing(group, slides),
        });
    }
    entries.retain(|e| !e.is_empty());
    (entries, only)
}

fn reference_entries(groups: &[Group<'_>], slides: &[u32], within: f64, prefix: &str) -> (Vec<Entry>, Vec<Value>) {
    let (mut entries, mut only) = (Vec::new(), Vec::new());
    for group in groups {
        let expected = group.shapes.iter().find(|(k, _)| *k == REFERENCE).map(|(_, s)| *s);
        let compared: Vec<&Shape> = group
            .shapes
            .iter()
            .filter(|(k, _)| *k != REFERENCE)
            .map(|(_, s)| *s)
            .collect();
        let Some(expected) = expected else {
            if let Some(first) = compared.first() {
                let mut entry = head(first, group.by);
                entry.insert("shapes".into(), addresses(compared.iter().copied()));
                only.push(Value::Object(entry));
            }
            continue;
        };
        let reference_shape = format!("{prefix}{}", expected.address);
        let mut entry = Map::new();
        let shape = compared
            .first()
            .map_or_else(|| reference_shape.clone(), |s| s.address.clone());
        entry.insert("shape".into(), Value::from(shape));
        entry.insert("reference_shape".into(), Value::from(reference_shape));
        entry.extend(head(expected, group.by).into_iter().filter(|(k, _)| k != "shape"));
        let names = if group.by == By::Name && !compared.is_empty() {
            name_difference(group, Some(expected.name.as_deref()))
        } else {
            Vec::new()
        };
        entries.push(Entry {
            head: entry,
            names,
            differ: reference_differences(&compared, expected, within),
            missing_on: missing(group, slides),
        });
    }
    entries.retain(|e| !e.is_empty());
    (entries, only)
}

/// The properties any of `shapes` has, in the order reported.
fn keys<'s>(shapes: impl Iterator<Item = &'s Shape>) -> BTreeSet<(usize, i64)> {
    shapes.flat_map(|s| s.values.keys().copied()).collect()
}

/// The first of the values tied for the most.
fn dominant<T: PartialEq + Clone>(items: impl Iterator<Item = (T, usize)>) -> Option<(T, usize)> {
    let mut counts: Vec<(T, usize)> = Vec::new();
    for (item, weight) in items {
        match counts.iter_mut().find(|(t, _)| *t == item) {
            Some((_, w)) => *w += weight,
            None => counts.push((item, weight)),
        }
    }
    let best = counts.iter().map(|(_, w)| *w).max()?;
    counts.into_iter().find(|(_, w)| *w == best)
}

/// The values of one difference that are not the expected one: by (value, source), the
/// addresses and a table's body row counts (`row_h`'s, against a majority), in the order met.
type Buckets = Vec<((Option<Measure>, Option<&'static str>), Vec<String>, BTreeSet<usize>)>;

fn add(bucket: &mut Buckets, key: (Option<Measure>, Option<&'static str>), address: &str, rows: Option<usize>) {
    let at = match bucket.iter().position(|(k, ..)| *k == key) {
        Some(at) => at,
        None => {
            bucket.push((key, Vec::new(), BTreeSet::new()));
            bucket.len() - 1
        }
    };
    if let Some((_, shapes, counts)) = bucket.get_mut(at) {
        shapes.push(address.to_owned());
        counts.extend(rows);
    }
}

/// One property (at one paragraph level) of which shapes have another value than expected.
#[derive(Debug, Clone)]
struct Difference {
    property: &'static str,
    level: i64,
    /// The expected value, and where it comes from.
    value: Value,
    source: Option<&'static str>,
    /// Whether a reference states it, or a majority.
    reference: bool,
    /// How many have it.
    on: usize,
    /// A table's body rows, where the expected value is a row height.
    rows: Vec<usize>,
    near: Buckets,
    other: Buckets,
    /// The fix of each shape one is asked of, by its address; `None` where no tool writes it.
    fixes: Vec<(String, Option<Vec<Value>>)>,
}

impl Difference {
    /// Whether any of the values that differ comes from elsewhere than the expected one (of a
    /// reference: where that is known).
    fn sources_differ(&self) -> bool {
        let mut buckets = self.near.iter().chain(&self.other);
        (self.source.is_some() || !self.reference) && buckets.any(|((_, source), ..)| *source != self.source)
    }

    /// Its property, level and expected value.
    fn head(&self) -> Map<String, Value> {
        let mut entry = Map::new();
        entry.insert("property".into(), Value::from(self.property));
        if self.level != 0 {
            entry.insert("level".into(), Value::from(self.level));
        }
        entry.insert("value".into(), self.value.clone());
        entry
    }

    /// The values that differ, each with its shapes where `named`, into `entry`; `from` where
    /// the sources differ.
    fn values(&self, entry: &mut Map<String, Value>, named: bool) {
        let shown_from = self.sources_differ();
        if let Some(source) = self.source.filter(|_| shown_from) {
            entry.insert("from".into(), Value::from(source));
        }
        for (label, bucket) in [("near", &self.near), ("other", &self.other)] {
            if bucket.is_empty() {
                continue;
            }
            let items = bucket.iter().map(|((value, source), shapes, rows)| {
                let mut item = Map::new();
                item.insert("value".into(), value.as_ref().map_or(Value::Null, Measure::to_json));
                if let Some(source) = source.filter(|_| shown_from) {
                    item.insert("from".into(), Value::from(source));
                }
                if !rows.is_empty() {
                    item.insert("rows".into(), rows.iter().copied().collect());
                }
                if named {
                    item.insert(
                        "shapes".into(),
                        shapes.iter().map(|s| Value::from(s.as_str())).collect(),
                    );
                }
                Value::Object(item)
            });
            entry.insert(label.into(), items.collect());
        }
    }

    /// The items of its fix: none where one shape's no tool writes.
    fn fix(&self) -> Vec<Value> {
        let all: Option<Vec<&Vec<Value>>> = self.fixes.iter().map(|(_, items)| items.as_ref()).collect();
        all.unwrap_or_default().into_iter().flatten().cloned().collect()
    }

    fn to_json(&self) -> Value {
        let mut entry = self.head();
        if self.reference {
            entry.insert("reference".into(), self.value.clone());
        }
        entry.insert("on".into(), Value::from(self.on));
        if !self.rows.is_empty() {
            entry.insert("rows".into(), self.rows.iter().copied().collect());
        }
        self.values(&mut entry, true);
        let items = self.fix();
        if !items.is_empty() {
            let tool = fix_tool(self.property);
            entry.insert("fix".into(), json!({"tool": tool, fix_key(tool): items}));
        }
        Value::Object(entry)
    }
}

/// What a fix's items are listed under.
fn fix_key(tool: &str) -> &'static str {
    if tool == "ppt_edit_table" {
        "calls"
    } else {
        "items"
    }
}

fn majority_differences(group: &Group<'_>, within: f64) -> Vec<Difference> {
    let mut out = Vec::new();
    for (index, level) in keys(group.shapes.iter().map(|(_, s)| *s)) {
        let name = PROPERTIES.get(index).copied().unwrap_or_default();
        let holders: Vec<(&Shape, &Measured)> = group
            .shapes
            .iter()
            .filter_map(|(_, s)| s.values.get(&(index, level)).map(|v| (*s, v)))
            .collect();
        if holders.len() < 2 {
            continue;
        }
        let Some((top, on)) = dominant(holders.iter().map(|(_, v)| (&v.value, 1))) else {
            continue;
        };
        if holders.iter().all(|(_, v)| v.value == *top) {
            continue;
        }
        let at_top: Vec<&Measured> = holders.iter().map(|(_, v)| *v).filter(|v| v.value == *top).collect();
        let Some((source, _)) = dominant(at_top.iter().map(|v| (v.source, 1))) else {
            continue;
        };
        let Some(majority) = at_top.iter().find(|v| v.source == source).copied() else {
            continue;
        };
        let rows: BTreeSet<usize> = at_top
            .iter()
            .filter(|_| name == "row_h")
            .filter_map(|v| v.rows)
            .collect();
        let (mut near, mut other): (Buckets, Buckets) = (Vec::new(), Vec::new());
        let mut fixes = Vec::new();
        for (shape, value) in holders.iter().filter(|(_, v)| v.value != *top) {
            let is_near = near_miss(name, &value.value, top, within);
            let bucket = if is_near { &mut near } else { &mut other };
            let rows = value.rows.filter(|_| name == "row_h");
            add(bucket, (Some(value.value.clone()), value.source), &shape.address, rows);
            if is_near || (always_fixed(name) && same_length(name, &value.value, top)) {
                fixes.push((shape.address.clone(), fix_items(name, level, shape, value, majority)));
            }
        }
        out.push(Difference {
            property: name,
            level,
            value: top.to_json(),
            source,
            reference: false,
            on,
            rows: rows.into_iter().collect(),
            near,
            other,
            fixes,
        });
    }
    out
}

fn reference_differences(compared: &[&Shape], expected: &Shape, within: f64) -> Vec<Difference> {
    let mut out = text_differences(compared, expected);
    for (index, level) in keys(std::iter::once(expected).chain(compared.iter().copied())) {
        let name = PROPERTIES.get(index).copied().unwrap_or_default();
        let target = expected.values.get(&(index, level));
        let (mut near, mut other): (Buckets, Buckets) = (Vec::new(), Vec::new());
        let mut fixes = Vec::new();
        let mut on = 0;
        for shape in compared {
            if one_sided(name, level, shape, expected) {
                continue; // told once, as the text only one of them has
            }
            let value = shape.values.get(&(index, level));
            match (value, target) {
                (None, None) => continue,
                (Some(v), Some(t)) if v.value == t.value => {
                    on += 1;
                    continue;
                }
                _ => {}
            }
            let close = matches!((value, target), (Some(v), Some(t)) if near_miss(name, &v.value, &t.value, within));
            let bucket = if close { &mut near } else { &mut other };
            add(
                bucket,
                (value.map(|v| v.value.clone()), value.and_then(|v| v.source)),
                &shape.address,
                None,
            );
            let items = match (value, target) {
                (Some(v), Some(t)) if same_length(name, &v.value, &t.value) => fix_items(name, level, shape, v, t),
                _ => None,
            };
            fixes.push((shape.address.clone(), items));
        }
        if near.is_empty() && other.is_empty() {
            continue;
        }
        out.push(Difference {
            property: name,
            level,
            value: target.map_or(Value::Null, |t| t.value.to_json()),
            source: target.and_then(|t| t.source),
            reference: true,
            on,
            rows: target
                .filter(|_| name == "row_h")
                .and_then(|t| t.rows)
                .into_iter()
                .collect(),
            near,
            other,
            fixes,
        });
    }
    out
}

/// The paragraph levels at which `shape` has text (any but white space, as
/// `empty_placeholders` counts it).
fn text_levels(shape: &Shape) -> BTreeSet<i64> {
    let levels = shape
        .values
        .keys()
        .filter(|(index, _)| PROPERTIES.get(*index) == Some(&"size"));
    levels.map(|(_, level)| *level).collect()
}

/// Whether `name` at `level` is a property of text only one of the two has, told by
/// [`text_differences`].
fn one_sided(name: &str, level: i64, shape: &Shape, expected: &Shape) -> bool {
    let (here, there) = (text_levels(shape), text_levels(expected));
    let of_level = name == "size" || PARAGRAPH.contains(&name);
    let of_text = OF_TEXT.contains(&name)
        || PARAGRAPH.contains(&name)
        || FRAME.contains(&name)
        || (name == "insets" && shape.table.is_none() && expected.table.is_none());
    (of_text && here.is_empty() != there.is_empty()) || (of_level && here.contains(&level) != there.contains(&level))
}

/// The shapes with text where `expected` has none, or the other way round, and those whose text
/// has other paragraph levels: one line a shape.
fn text_differences(compared: &[&Shape], expected: &Shape) -> Vec<Difference> {
    let there = text_levels(expected);
    let filled = |levels: &BTreeSet<i64>| if levels.is_empty() { "empty" } else { "filled" };
    let named = |levels: &BTreeSet<i64>| {
        let all: Vec<String> = levels.iter().map(i64::to_string).collect();
        format!("level{} {}", if all.len() == 1 { "" } else { "s" }, all.join(", "))
    };
    let (mut one_side, mut levels): (Buckets, Buckets) = (Vec::new(), Vec::new());
    for shape in compared {
        let here = text_levels(shape);
        let text = |said: String| (Some(Measure::Text(said)), None);
        if here.is_empty() != there.is_empty() {
            add(&mut one_side, text(filled(&here).to_owned()), &shape.address, None);
        } else if here != there {
            add(&mut levels, text(named(&here)), &shape.address, None);
        }
    }
    let told = |bucket: &Buckets| bucket.iter().map(|(_, shapes, _)| shapes.len()).sum::<usize>();
    let on = compared.len() - told(&one_side) - told(&levels);
    [(filled(&there).to_owned(), one_side), (named(&there), levels)]
        .into_iter()
        .filter(|(_, other)| !other.is_empty())
        .map(|(value, other)| Difference {
            property: "text",
            level: 0,
            value: Value::from(value),
            source: None,
            reference: true,
            on,
            rows: Vec::new(),
            near: Vec::new(),
            other,
            fixes: Vec::new(),
        })
        .collect()
}

/// A name group's names when they differ (no fix: a name is no near-miss); `expected` the
/// reference's name, where given (a reference without a name compares by the majority, as
/// 0.1 does).
fn name_difference(group: &Group<'_>, expected: Option<Option<&str>>) -> Vec<Value> {
    let names: Vec<(Option<&str>, &str)> = group
        .shapes
        .iter()
        .filter(|(k, _)| *k != REFERENCE)
        .map(|(_, s)| (s.name.as_deref(), s.address.as_str()))
        .collect();
    let counts = |name: Option<&str>| names.iter().filter(|(n, _)| *n == name).count();
    let top = match expected.flatten() {
        Some(expected) => {
            if names.iter().all(|(n, _)| *n == Some(expected)) {
                return Vec::new();
            }
            Some(expected)
        }
        None => {
            if names.iter().all(|(n, _)| *n == names.first().and_then(|f| f.0)) {
                return Vec::new();
            }
            match dominant(names.iter().map(|(n, _)| (*n, 1))) {
                Some((top, _)) => top,
                None => return Vec::new(),
            }
        }
    };
    let mut other: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
    for (name, address) in names.iter().filter(|(n, _)| *n != top) {
        match other.iter_mut().find(|(n, _)| n == name) {
            Some((_, shapes)) => shapes.push(address),
            None => other.push((*name, vec![address])),
        }
    }
    let other: Vec<Value> = other
        .into_iter()
        .map(|(name, shapes)| json!({"value": name, "shapes": shapes}))
        .collect();
    vec![json!({"property": "name", "value": top, "on": counts(top), "other": other})]
}

/// Whether two values of `name` are a near-miss within `within` points.
fn near_miss(name: &str, a: &Measure, b: &Measure, within: f64) -> bool {
    let close = |p: f64, q: f64| (p - q).abs() <= within + 1e-9;
    match (a, b) {
        (Measure::Series(a), Measure::Series(b)) if SERIES.contains(&name) => {
            a.len() == b.len() && a.iter().zip(b).all(|(p, q)| close(*p, *q))
        }
        (Measure::Number(a), Measure::Number(b)) if NUMERIC.contains(&name) => close(*a, *b),
        (Measure::Text(a), Measure::Text(b)) if COLOURS.contains(&name) => match (channels(a), channels(b)) {
            (Some(a), Some(b)) => a.iter().zip(b).all(|(p, q)| (p - q).abs() <= NEAR_CHANNEL),
            _ => false,
        },
        _ => false,
    }
}

/// `#RRGGBB`'s channels.
fn channels(colour: &str) -> Option<[i64; 3]> {
    let hex = colour.strip_prefix('#').filter(|h| h.chars().count() == 6)?;
    let channel = |at: usize| hex.get(at..at + 2).and_then(|c| i64::from_str_radix(c, 16).ok());
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// A table's values, each fixed wherever it differs (the insets a text's too).
const TABLE_FIX: [&str; 6] = ["header_h", "row_h", "widths", "header_fill", "header_size", "insets"];

/// Whether a value of `name` is fixed wherever it differs (a table's, a text's layout), not
/// only as a near-miss.
fn always_fixed(name: &str) -> bool {
    TABLE_FIX.contains(&name) || PARAGRAPH.contains(&name) || FRAME.contains(&name)
}

/// Whether two series compare element by element (a number or a word always does).
fn same_length(name: &str, a: &Measure, b: &Measure) -> bool {
    match (a, b) {
        (Measure::Series(a), Measure::Series(b)) if SERIES.contains(&name) => a.len() == b.len(),
        _ => true,
    }
}

fn fix_tool(name: &str) -> &'static str {
    if matches!(name, "header_h" | "row_h" | "widths" | "header_fill") {
        "ppt_edit_table"
    } else if matches!(name, "size" | "color" | "insets" | "header_size")
        || PARAGRAPH.contains(&name)
        || FRAME.contains(&name)
    {
        "ppt_format_text"
    } else {
        "ppt_set_shape"
    }
}

/// The fix items giving `shape` (its value `value`) the expected `want`; `None` where no
/// tool writes it.
fn fix_items(name: &str, level: i64, shape: &Shape, value: &Measured, want: &Measured) -> Option<Vec<Value>> {
    let target = shape.address.as_str();
    let one = |key: &str, set: Value| {
        Some(vec![if fix_tool(name) == "ppt_set_shape" {
            json!({"targets": [target], key: set})
        } else {
            json!({"target": target, key: set})
        }])
    };
    let heights = |rows: Vec<usize>| {
        let size = want.fix.clone().unwrap_or_else(|| want.value.to_json());
        let sizes = vec![size; rows.len()];
        Some(vec![
            json!({"target": target, "action": "set_heights", "rows": rows, "sizes": sizes}),
        ])
    };
    match name {
        "header_h" => heights(vec![0]),
        "row_h" => heights(shape.table?.body()),
        "widths" => Some(vec![
            json!({"target": target, "action": "set_widths", "sizes": want.fix.clone()?}),
        ]),
        "header_fill" => Some(vec![
            json!({"target": target, "action": "format_cells", "rows": [0], "fill": want.fix.clone()?}),
        ]),
        "header_size" => Some(vec![
            json!({"target": format!("{target}/row0"), "size": want.value.to_json()}),
        ]),
        "insets" => {
            let Measure::Series(sides) = &want.value else {
                return None;
            };
            let names = ["left", "top", "right", "bottom"];
            let sides: Map<String, Value> = names
                .iter()
                .zip(sides)
                .map(|(n, v)| ((*n).into(), number(*v)))
                .collect();
            one("insets", Value::Object(sides))
        }
        "x" | "y" | "w" | "h" => one(name, want.value.to_json()),
        "fill" => one("fill", want.fix.clone()?),
        "line" => one("line", json!({"color": want.fix.clone()?})),
        "shadow" => one("shadow", want.fix.clone()?),
        "soft_edge" => one("soft_edge", want.value.to_json()),
        "line_width" => one("line", json!({"width": want.value.to_json()})),
        "color" => one("color", want.fix.clone().unwrap_or_else(|| want.value.to_json())),
        "size" => {
            let Measure::Number(size) = want.value else {
                return None;
            };
            let first = shape.paragraphs.iter().find(|p| p.level == level);
            let from_template = !matches!(want.source, None | Some("slide")) && value.source == Some("slide");
            if from_template
                && first.is_some_and(|p| p.template_size == Some(size))
                && shape.overrides.iter().all(|l| *l == level)
            {
                return one("size", Value::from(0));
            }
            Some(level_items(shape, level, &json!({"size": number(size)})))
        }
        _ if FRAME.contains(&name) => {
            let Some(Value::Object(keys)) = &want.fix else {
                return None;
            };
            let mut item = Map::new();
            item.insert("target".into(), Value::from(target));
            item.extend(keys.clone());
            Some(vec![Value::Object(item)])
        }
        _ if PARAGRAPH.contains(&name) => Some(level_items(shape, level, want.fix.as_ref()?)),
        _ => None,
    }
}

/// `ppt_format_text` items giving a level's paragraphs `keys`: the shape when all its
/// paragraphs are of the level, else each of the level's paragraphs with text.
fn level_items(shape: &Shape, level: i64, keys: &Value) -> Vec<Value> {
    let item = |target: String| {
        let mut item = Map::new();
        item.insert("target".into(), Value::from(target));
        if let Value::Object(keys) = keys {
            item.extend(keys.clone());
        }
        Value::Object(item)
    };
    if shape.paragraphs.iter().all(|p| p.level == level) {
        return vec![item(shape.address.clone())];
    }
    shape
        .paragraphs
        .iter()
        .enumerate()
        .filter(|(_, p)| p.level == level && p.text)
        .map(|(index, _)| item(format!("{}/p{index}", shape.address)))
        .collect()
}

#[cfg(test)]
mod tests;
