//! Owns: `describe` of a workbook (xlsx-agent 0.1.43's `describe` handler and
//! `catalogue.catalogue`): what the workbook holds in one result within its token target
//! (`max_tokens`, [`DEFAULT_TOKENS`] by default, at most [`MAX_TOKENS`], as the siblings'
//! offline proxy counts them, [`estimate_tokens`]: round 61) -- the workbook's head, its
//! sheets with their columns' widths, every region with its columns' profiles summarised, key
//! columns and sample rows, the blocks whose header is not detected, the names that are not
//! ranges and the problems -- a workbook too big for it losing, level by level, its second
//! sample row, then columns past the first ones (`more_columns`: always their count and
//! names, every name, then the first [`FEW_ITEMS`]: round 61), then the problems,
//! blocks, names and widths past the first few, then every column, then the regions that are
//! not tables (the tables, listed first, are never cut: round 61); `cut` says what was left
//! out and `next` the tool or target that gives it.
//!
//! Must not: give a cell's content but as a read returns it (text cut at [`SAMPLE_TEXT`]
//! characters).

mod gather;
pub(crate) mod properties;

pub(super) use self::gather::name_text;
use self::gather::{gather, problem, Found, Gathered, Sampled, Widths, SAMPLE_ROWS};
use super::calculate::{self, Causes};
use super::size::size;
use crate::call::BookCall;
use ooxml_base::pyfmt::{general, round2};
use ooxml_base::Cancel;
use ooxml_sheets::clean::UNMATCHED;
use ooxml_tools::pyfmt::str_of;
use ooxml_tools::{Done, ToolError};
use ooxml_tools_shared::Describe;
use serde_json::{Map, Value};

/// The catalogue's token target ("about 3,000 tokens").
const DEFAULT_TOKENS: usize = 3000;
/// The largest token target a call may set (`max_tokens`'s maximum: 0.1's
/// `catalogue(max_tokens=60000)`).
const MAX_TOKENS: usize = 60_000;
/// Text in a sample, a value list or an allowed list is cut at this many characters.
const SAMPLE_TEXT: usize = 40;
/// The most allowed values a column's summary shows per validation list.
const ALLOWED_SHOWN: usize = 12;
/// The most key candidates shown per region (the rest counted).
const KEYS_SHOWN: usize = 3;
/// What is kept of the problems, unclear blocks and names when the target is tight.
const FEW_ITEMS: usize = 5;
/// The characters of a page a region's `not_calculated` takes a quarter of.
const UNCALCULATED: isize = 2_000;
/// What a cut catalogue says to ask for next, by what was cut: the tools that give it.
const NEXT: [(&str, &str); 2] = [
    ("columns", "xlsx_profile gives a region's every column"),
    ("sample_rows", "xlsx_read gives its rows"),
];
/// What a cut catalogue says beside [`NEXT`] while its target is below [`MAX_TOKENS`].
const LARGER: &str = "describe with a larger max_tokens (at most 60000) gives more";

/// `describe`'s handler for a workbook (see the module's notes).
///
/// # Errors
/// The workbook's parts unreadable, or a region that cannot be read.
pub(crate) fn describe(args: &Describe, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let found = gather(call)?;
    let max_tokens = args
        .max_tokens
        .and_then(|n| usize::try_from(n).ok())
        .map_or(DEFAULT_TOKENS, |n| n.min(MAX_TOKENS));
    let mut data = Map::new();
    data.insert("name".into(), Value::from(call.name));
    data.extend(catalogue(&found, max_tokens));
    let mut done = Done::new(format!("Described {}", call.name));
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

/// `data`'s tokens as the siblings' offline proxy counts them: its compact JSON's
/// characters / 3.5, times 1.48.
fn estimate_tokens(data: &Map<String, Value>) -> usize {
    let characters = size(&Value::Object(data.clone()));
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let tokens = (characters as f64 / 3.5 * 1.48).ceil() as usize;
    tokens
}

/// The catalogue within `max_tokens`: the first level that fits ([`Levels`]), else the
/// last.
fn catalogue(found: &Gathered, max_tokens: usize) -> Map<String, Value> {
    let mut data = Map::new();
    for level in Levels::new(found, max_tokens) {
        data = render(found, &level, max_tokens);
        if estimate_tokens(&data) <= max_tokens {
            return data;
        }
    }
    data
}

/// How much of what was gathered is shown.
#[derive(Debug, Clone, Copy)]
struct Level {
    /// Columns summarised per region (`None`: all).
    columns: Option<usize>,
    samples: usize,
    /// Every name of the columns not summarised (else the first [`FEW_ITEMS`]).
    column_names: bool,
    /// Problems, unclear blocks, names and each sheet's widths shown (`None`: all).
    items: Option<usize>,
    /// Regions shown (`None`: all; never fewer than the tables).
    regions: Option<usize>,
    /// The regions, from the first, that get `columns` summaries; the rest none.
    summarised: Option<usize>,
}

impl Default for Level {
    fn default() -> Level {
        Level {
            columns: None,
            samples: SAMPLE_ROWS,
            column_names: true,
            items: None,
            regions: None,
            summarised: None,
        }
    }
}

impl Level {
    /// How many columns of the region at `index`, `width` wide, are summarised.
    fn shown(&self, index: usize, width: usize) -> usize {
        let Some(columns) = self.columns else { return width };
        if self.summarised.is_some_and(|s| index >= s) {
            return 0;
        }
        columns.min(width)
    }

    fn bare(items: Option<usize>, regions: Option<usize>) -> Level {
        Level {
            columns: Some(0),
            samples: 0,
            column_names: false,
            items,
            regions,
            summarised: None,
        }
    }
}

/// The levels to try, from all of it to the least (0.1's `_levels`), each made only when
/// the one before did not fit: the first that fits is kept.
struct Levels<'g> {
    found: &'g Gathered,
    max_tokens: usize,
    step: usize,
    /// The halvings of the regions shown still to try.
    regions: usize,
}

/// The column searches, in order: sample rows, the other columns named, items kept.
const SEARCHES: [(usize, bool, Option<usize>); 4] = [
    (1, true, None),
    (0, true, None),
    (0, false, None),
    (0, false, Some(FEW_ITEMS)),
];

impl<'g> Levels<'g> {
    fn new(found: &'g Gathered, max_tokens: usize) -> Levels<'g> {
        Levels {
            found,
            max_tokens,
            step: 0,
            regions: found.regions.len(),
        }
    }

    fn fits(&self, level: &Level) -> bool {
        estimate_tokens(&render(self.found, level, self.max_tokens)) <= self.max_tokens
    }

    /// The largest `n` from `low` to `high` whose level fits (the estimate grows with `n`),
    /// found by halving.
    fn largest(&self, (mut low, mut high): (usize, usize), level: impl Fn(usize) -> Level) -> Option<Level> {
        let mut best = None;
        while low <= high {
            let middle = (low + high) / 2;
            let tried = level(middle);
            if self.fits(&tried) {
                best = Some(tried);
                low = middle + 1;
            } else {
                high = middle - 1;
            }
        }
        best
    }
}

impl Iterator for Levels<'_> {
    type Item = Level;

    fn next(&mut self) -> Option<Level> {
        loop {
            let step = self.step;
            self.step += 1;
            let widest = self
                .found
                .regions
                .iter()
                .map(|f| f.region.columns.len())
                .max()
                .unwrap_or(0);
            let found = match step {
                0 => Some(Level::default()),
                1 => Some(Level {
                    samples: 1,
                    ..Level::default()
                }),
                2..=5 => {
                    let (samples, column_names, items) = SEARCHES.get(step - 2).copied()?;
                    self.largest((1, widest), |n| Level {
                        columns: Some(n),
                        samples,
                        column_names,
                        items,
                        ..Level::default()
                    })
                }
                6 => self.largest((1, self.found.regions.len().saturating_sub(1)), |n| Level {
                    columns: Some(1),
                    samples: 0,
                    column_names: false,
                    items: Some(FEW_ITEMS),
                    regions: None,
                    summarised: Some(n),
                }),
                7 => Some(Level::bare(None, None)),
                8 => Some(Level::bare(Some(FEW_ITEMS), None)),
                9 if self.regions > self.found.tables.max(1) => {
                    // The regions past the tables halved; the tables are never cut.
                    let tables = self.found.tables;
                    self.regions = tables + (self.regions - tables) / 2;
                    self.step = 9;
                    Some(Level::bare(Some(FEW_ITEMS), Some(self.regions)))
                }
                9 => Some(Level::bare(Some(0), Some(self.found.tables))),
                _ => return None,
            };
            if found.is_some() {
                return found;
            }
        }
    }
}

/// What was gathered, shown at `level` (0.1's `_render`), `max_tokens` the call's target.
fn render(found: &Gathered, level: &Level, max_tokens: usize) -> Map<String, Value> {
    let mut out = found.head.clone();
    let mut widths_cut = 0;
    let sheets = found
        .sheets
        .iter()
        .zip(&found.widths)
        .map(|(sheet, widths)| {
            let shown = level.items.map_or(widths.runs.len(), |n| n.min(widths.runs.len()));
            widths_cut += widths.runs.len() - shown;
            with_widths(sheet, widths, shown)
        })
        .collect();
    out.insert("sheets".into(), Value::Array(sheets));
    let regions = match level.regions {
        Some(n) => found.regions.get(..n.max(found.tables)).unwrap_or(&found.regions[..]),
        None => &found.regions[..],
    };
    out.insert(
        "regions".into(),
        regions
            .iter()
            .enumerate()
            .map(|(k, f)| region(f, level, level.shown(k, f.stats.len())))
            .collect(),
    );
    let mut cut = Map::new();
    calculate::cut(&mut cut, not_said(&found.regions, level, regions.len()));
    for (name, items) in [
        ("unclear", &found.unclear),
        ("names", &found.names),
        ("problems", &found.problems),
    ] {
        if items.is_empty() {
            continue;
        }
        let shown = level.items.map_or(items.len(), |n| n.min(items.len()));
        out.insert(name.into(), Value::Array(items.iter().take(shown).cloned().collect()));
        if shown < items.len() {
            cut.insert(name.into(), Value::from(items.len() - shown));
        }
    }
    let columns: usize = regions
        .iter()
        .enumerate()
        .map(|(k, f)| f.stats.len() - level.shown(k, f.stats.len()))
        .sum();
    if columns > 0 {
        cut.insert("columns".into(), Value::from(columns));
    }
    if level.samples < SAMPLE_ROWS && regions.iter().any(|f| !f.samples.is_empty()) {
        cut.insert("sample_rows".into(), Value::Bool(true));
    }
    if regions.len() < found.regions.len() {
        cut.insert("regions".into(), Value::from(found.regions.len() - regions.len()));
    }
    if widths_cut > 0 {
        cut.insert("widths".into(), Value::from(widths_cut));
    }
    let mut hints: Vec<&str> = NEXT
        .iter()
        .filter(|(key, _)| cut.contains_key(*key))
        .map(|(_, hint)| *hint)
        .collect();
    if !cut.is_empty() && max_tokens < MAX_TOKENS {
        hints.push(LARGER);
    }
    if !hints.is_empty() {
        cut.insert("next".into(), Value::from(hints.join("; ")));
    }
    if !cut.is_empty() {
        out.insert("cut".into(), Value::Object(cut));
    }
    out
}

/// A sheet's item with the first `shown` of its column widths (`widths`, none: no field).
fn with_widths(sheet: &Value, widths: &Widths, shown: usize) -> Value {
    let (Value::Object(item), false) = (sheet, widths.runs.is_empty()) else {
        return sheet.clone();
    };
    let mut item = item.clone();
    let runs: Map<String, Value> = widths.runs.iter().take(shown).cloned().collect();
    item.insert("widths".into(), Value::Object(runs));
    if widths.stored {
        item.insert("widths_stored".into(), Value::Bool(true));
    }
    Value::Object(item)
}

/// An Excel table's own AutoFilter, as `out` (its item) says it (round 63): `autofilter:
/// false` where it has none, `filtered` while it has criteria.
fn table_filter(found: &Found, out: &mut Map<String, Value>) {
    match found.filter {
        Some((false, _)) => {
            out.insert("autofilter".into(), Value::Bool(false));
        }
        Some((true, true)) => {
            out.insert("filtered".into(), Value::Bool(true));
        }
        _ => {}
    }
}

/// Why formula cells of a region are not calculated, and how many it does not say it of.
fn uncalculated(found: &Found) -> (Option<Value>, usize) {
    Causes::of(&found.uncalculated, UNCALCULATED).given()
}

/// The cells not calculated of which nothing is said at `level`, `shown` of the regions given.
fn not_said(regions: &[Found], level: &Level, shown: usize) -> usize {
    let of = |(k, found): (usize, &Found)| match uncalculated(found) {
        (Some(_), more) if level.items.is_none() && k < shown => more,
        _ => found.uncalculated.cells(),
    };
    regions.iter().enumerate().map(of).sum()
}

/// A region as the catalogue shows it, `shown` of its columns summarised (0.1's `_region`).
fn region(found: &Found, level: &Level, shown: usize) -> Value {
    let region = &found.region;
    let mut out = Map::new();
    out.insert("address".into(), Value::from(region.whole_text()));
    out.insert("kind".into(), Value::from(region.kind.as_str()));
    out.insert("range".into(), Value::from(region.whereabouts()));
    out.insert("rows".into(), Value::from(region.rows()));
    if let Some(title) = &region.title {
        out.insert("title".into(), shown_value(&Value::from(title.as_str())));
    }
    if let Some(about) = &region.about {
        out.insert("about".into(), Value::from(about.as_str()));
    }
    if region.hidden {
        out.insert("hidden".into(), Value::Bool(true));
    }
    if region.shape.as_str() == "key_value" {
        return key_value(found, out, shown);
    }
    if region.header_rows != 1 {
        out.insert("header_rows".into(), Value::from(region.header_rows));
    }
    if region.totals_rows > 0 {
        out.insert("totals_rows".into(), Value::from(region.totals_rows));
    }
    table_filter(found, &mut out);
    if let Some((capacity, free)) = capacity(region) {
        out.insert("capacity".into(), Value::from(capacity));
        out.insert("free".into(), Value::from(free));
    }
    if let [key] = found.keys.as_slice() {
        out.insert("key".into(), Value::from(key.as_str()));
    } else if !found.keys.is_empty() {
        let first: Vec<Value> = found
            .keys
            .iter()
            .take(KEYS_SHOWN)
            .map(|k| Value::from(k.as_str()))
            .collect();
        out.insert("key_candidates".into(), Value::Array(first));
        if found.keys.len() > KEYS_SHOWN {
            out.insert("more_key_candidates".into(), Value::from(found.keys.len() - KEYS_SHOWN));
        }
    }
    let flags = region.problems();
    if !flags.is_empty() {
        out.insert(
            "flags".into(),
            flags.iter().map(|(code, at, n)| problem(code, Some(at), *n)).collect(),
        );
    }
    out.insert("columns".into(), found.stats.iter().take(shown).map(column).collect());
    let rest = found.stats.get(shown..).unwrap_or_default();
    if !rest.is_empty() {
        let named = if level.column_names { rest.len() } else { FEW_ITEMS };
        let names: Vec<Value> = rest
            .iter()
            .take(named)
            .map(|s| s.get("column").cloned().unwrap_or(Value::Null))
            .collect();
        let mut more = Map::new();
        more.insert("count".into(), Value::from(rest.len()));
        more.insert("names".into(), Value::Array(names));
        out.insert("more_columns".into(), Value::Object(more));
    }
    if let (Some(listed), None) = (uncalculated(found).0, level.items) {
        out.insert("not_calculated".into(), listed);
    }
    if !found.samples.is_empty() && level.samples > 0 && shown > 0 {
        let rows = found
            .samples
            .iter()
            .take(level.samples)
            .map(|row| row.iter().take(shown).map(sample).collect())
            .collect();
        out.insert("sample".into(), Value::Array(rows));
    }
    Value::Object(out)
}

/// A declared table's capacity and the rows still free below its data rows.
fn capacity(region: &ooxml_sheets::source::Region) -> Option<(u32, u32)> {
    let capacity = region.capacity?;
    let (first, last) = match &region.span {
        Some(span) => {
            let part = span.parts.first()?;
            (part.first, part.last)
        }
        None => {
            let first = region.area.first.row + region.header_rows;
            let last = region.data().map_or(first.saturating_sub(1), |d| d.last.row);
            (first, last)
        }
    };
    let end = (first + capacity).saturating_sub(1);
    Some((capacity, end.saturating_sub(last)))
}

/// A key-value region, compactly: its columns, and each field with its value (0.1's
/// `_key_value`).
fn key_value(found: &Found, mut out: Map<String, Value>, shown: usize) -> Value {
    let region = &found.region;
    out.insert("shape".into(), Value::from("key_value"));
    out.insert(
        "columns".into(),
        region.columns.iter().map(|c| Value::from(c.as_str())).collect(),
    );
    let flags = region.problems();
    if !flags.is_empty() {
        out.insert(
            "flags".into(),
            flags.iter().map(|(code, at, n)| problem(code, Some(at), *n)).collect(),
        );
    }
    if shown > 0 {
        let mut fields = Map::new();
        for row in &found.samples {
            let (Some(field), Some(value)) = (row.first(), row.get(1)) else {
                continue;
            };
            if field.t != "blank" {
                fields.insert(str_of(&shown_value(&field.v)), sample(value));
            }
        }
        out.insert("fields".into(), Value::Object(fields));
        if region.rows() > found.samples.len() {
            out.insert("more_fields".into(), Value::from(region.rows() - found.samples.len()));
        }
    }
    let notes: Map<String, Value> = region
        .columns
        .iter()
        .zip(&region.notes)
        .filter_map(|(name, note)| {
            note.as_ref()
                .filter(|n| !n.is_empty())
                .map(|n| (name.clone(), Value::from(n.as_str())))
        })
        .collect();
    if !notes.is_empty() {
        out.insert("about_columns".into(), Value::Object(notes));
    }
    Value::Object(out)
}

/// A column's profile, summarised (0.1's `_column`).
fn column(stats: &Map<String, Value>) -> Value {
    let get = |name: &str| stats.get(name).filter(|v| !v.is_null());
    let mut out = Map::new();
    out.insert("name".into(), stats.get("column").cloned().unwrap_or(Value::Null));
    if let Some(about) = get("description") {
        out.insert("about".into(), about.clone());
    }
    if let Some(from) = get("derived_from") {
        out.insert("derived_from".into(), from.clone());
    }
    let kind = stats.get("type").and_then(Value::as_str).unwrap_or("blank");
    out.insert("type".into(), Value::from(kind));
    let fill = stats.get("fill").and_then(Value::as_f64).unwrap_or(0.0);
    out.insert("fill".into(), Value::from(round2(fill)));
    if stats.get("measured").and_then(Value::as_u64).unwrap_or(0) > 0 {
        out.insert("min".into(), shown_value(stats.get("min").unwrap_or(&Value::Null)));
        out.insert("max".into(), shown_value(stats.get("max").unwrap_or(&Value::Null)));
        if let Some(mean) = get("mean") {
            out.insert("mean".into(), shown_value(mean));
        }
    }
    if let Some(Value::Array(values)) = stats.get("values") {
        let listed = values
            .iter()
            .map(|d| {
                Value::Array(vec![
                    shown_value(d.get("v").unwrap_or(&Value::Null)),
                    d.get("count").cloned().unwrap_or(Value::Null),
                ])
            })
            .collect();
        out.insert("values".into(), Value::Array(listed));
    } else if let Some(distinct) = get("distinct") {
        out.insert("distinct".into(), distinct.clone());
    } else {
        out.insert("distinct".into(), Value::from("many"));
    }
    if let Some(lengths) = stats.get("text_length") {
        out.insert(
            "text_length".into(),
            Value::Array(vec![
                lengths.get("median").cloned().unwrap_or(Value::Null),
                lengths.get("max").cloned().unwrap_or(Value::Null),
            ]),
        );
    }
    if stats.get("formulas").and_then(Value::as_u64).unwrap_or(0) > 0 {
        let share = stats.get("formula_share").and_then(Value::as_f64).unwrap_or(0.0);
        out.insert("formula_share".into(), Value::from(round2(share)));
    }
    if let Some(Value::Object(types)) = stats.get("types") {
        let others: Map<String, Value> = types
            .iter()
            .filter(|(t, _)| t.as_str() != kind)
            .map(|(t, c)| (t.clone(), c.get("count").cloned().unwrap_or(Value::Null)))
            .collect();
        if !others.is_empty() {
            out.insert("also".into(), Value::Object(others));
        }
    }
    if let Some(Value::Array(rules)) = stats.get("validation") {
        if !rules.is_empty() {
            out.insert("allowed".into(), rules.iter().map(allowed).collect());
        }
    }
    if let Some(flags) = column_flags(stats) {
        out.insert("flags".into(), flags);
    }
    Value::Object(out)
}

/// A column's flags by count, but `mixed_types` (`extract_unmatched` with its first
/// address too).
fn column_flags(stats: &Map<String, Value>) -> Option<Value> {
    let Some(Value::Object(flags)) = stats.get("flags") else {
        return None;
    };
    let mut shown = Map::new();
    for (code, counter) in flags.iter().filter(|(code, _)| code.as_str() != "mixed_types") {
        let count = counter.get("count").cloned().unwrap_or(Value::Null);
        if code == UNMATCHED {
            let mut item = Map::new();
            item.insert("count".into(), count);
            item.insert(
                "first".into(),
                counter
                    .get("first")
                    .and_then(|f| f.get(0))
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            shown.insert(code.clone(), Value::Object(item));
        } else {
            shown.insert(code.clone(), count);
        }
    }
    (!shown.is_empty()).then_some(Value::Object(shown))
}

/// A validation list, summarised (0.1's `_allowed`).
fn allowed(rule: &Value) -> Value {
    let mut out = Map::new();
    let Some(Value::Array(values)) = rule.get("values") else {
        out.insert("reason".into(), rule.get("reason").cloned().unwrap_or(Value::Null));
        return Value::Object(out);
    };
    out.insert(
        "values".into(),
        values.iter().take(ALLOWED_SHOWN).map(shown_value).collect(),
    );
    if values.len() > ALLOWED_SHOWN || rule.get("cut") == Some(&Value::Bool(true)) {
        out.insert("more".into(), Value::Bool(true));
    }
    if let Some(source) = rule.get("source").filter(|s| !s.is_null()) {
        out.insert("source".into(), source.clone());
    }
    Value::Object(out)
}

fn sample(value: &Sampled) -> Value {
    if value.t == "blank" {
        Value::Null
    } else {
        shown_value(&value.v)
    }
}

/// A value as the catalogue shows it: text cut at [`SAMPLE_TEXT`] characters; a float with
/// at most 15 significant digits (what a cell shows of a double).
fn shown_value(v: &Value) -> Value {
    match v {
        Value::String(text) if text.chars().count() > SAMPLE_TEXT => {
            let mut cut: String = text.chars().take(SAMPLE_TEXT).collect();
            cut.push('\u{2026}');
            Value::from(cut)
        }
        Value::Number(n) if n.is_f64() => {
            let f = n.as_f64().unwrap_or_default();
            if f.is_finite() {
                Value::from(general(f, 15).parse::<f64>().unwrap_or(f))
            } else {
                v.clone()
            }
        }
        _ => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_shown_as_0_1_shows_them() {
        assert_eq!(shown_value(&Value::from(0.1 + 0.2)), Value::from(0.3));
        assert_eq!(
            shown_value(&Value::from("x".repeat(41)))
                .as_str()
                .map(|s| s.chars().count()),
            Some(41)
        );
        assert_eq!(str_of(&Value::from(2.0)), "2.0");
        assert_eq!(str_of(&Value::from(true)), "True");
    }
}
