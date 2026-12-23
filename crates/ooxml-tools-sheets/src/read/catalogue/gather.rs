//! Owns: what the catalogue is made from (xlsx-agent 0.1.43's `catalogue._gather`), gathered
//! once per call: the workbook's head (kind, date system, protection, flags,
//! `writable`), its sheets with the widths their columns are given ([`Widths`]: round 61), its
//! regions -- the tables first (Excel's, then the declared ones: round 61, never cut), then the
//! regions detected on each sheet and defined names over a range -- each with its columns profiled, its key
//! columns and its first rows, the blocks whose header is not detected, the names that are
//! not ranges, and the problems the workbook has (its tables' and names', then each sheet's
//! issues by code, the cells a declared table hides left out).
//!
//! Must not: cut anything (the catalogue's levels do).

use super::super::page::ReadValue;
use super::super::profile::profile;
use super::super::read_error;
use crate::call::BookCall;
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::{
    column_letters, format_sheet, is_address_name, parse_address, Address, SheetRef, TableAddress, TableBase,
};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::cells::{read_cells_hiding, ColumnWidth, Hiding, SheetFacts, TypedCell};
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::source::{
    read_region, Block, Region, RegionKind, SourceError, SourceErrorKind, TableCells, Uncalculated,
};
use ooxml_sheets::widths::{digit_known, digit_width, shown_width};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

/// The most sample rows per region.
pub(super) const SAMPLE_ROWS: usize = 2;
/// The most fields a key-value region shows (the rest counted).
pub(super) const FIELDS_SHOWN: usize = 25;
/// The most cells a catalogue calculates: a column with more left is described as saved, by its
/// `limit`. What asks for it is counted, not what is left to calculate, so that no answer
/// depends on what was read before.
const CALCULATED: usize = 200_000;
/// The sheet types that hold cells.
const CELL_SHEETS: [&str; 2] = ["worksheet", "macrosheet"];
/// The most runs of hidden rows, and of hidden columns, a sheet lists (more are counted).
const HIDDEN_LISTED: usize = 20;
/// The relationship types (their last segment) of the workbook part that are flagged.
const LINKS: [(&str, &str); 3] = [
    ("externalLink", "external_links"),
    ("vbaProject", "macros"),
    ("connections", "data_connections"),
];

/// One region, and what the catalogue says of it.
pub(super) struct Found {
    pub(super) region: Region,
    pub(super) keys: Vec<String>,
    /// Each column's whole profile ([`super::super::tally`]).
    pub(super) stats: Vec<Map<String, Value>>,
    /// Its first rows, each value as a read gives it (`None`: blank).
    pub(super) samples: Vec<Vec<Sampled>>,
    /// An Excel table's own AutoFilter: whether it has one, and whether it has criteria
    /// (round 63); `None` for any other region.
    pub(super) filter: Option<(bool, bool)>,
    /// Why formula cells of it are not calculated.
    pub(super) uncalculated: Uncalculated,
}

/// A sample's value: its type and value.
#[derive(Debug, Clone)]
pub(super) struct Sampled {
    pub(super) t: String,
    pub(super) v: Value,
}

/// What the catalogue is made from.
pub(super) struct Gathered {
    pub(super) head: Map<String, Value>,
    pub(super) sheets: Vec<Value>,
    /// Each of `sheets`' column widths, by index.
    pub(super) widths: Vec<Widths>,
    /// The regions, the tables first.
    pub(super) regions: Vec<Found>,
    /// How many of `regions`, from the first, are tables (Excel's or declared): never cut.
    pub(super) tables: usize,
    pub(super) unclear: Vec<Value>,
    pub(super) names: Vec<Value>,
    pub(super) problems: Vec<Value>,
}

/// What the catalogue of `call`'s workbook is made from.
///
/// # Errors
/// The workbook's parts unreadable, or a region that cannot be read.
pub(super) fn gather(call: &BookCall<'_>) -> Result<Gathered, ToolError> {
    let (book, regions) = (call.book, call.regions);
    let shown: Vec<&SheetEntry> = book
        .sheets()
        .iter()
        .filter(|s| !regions.sheet_withheld(&s.name))
        .collect();
    let mut problems = region_problems(call)?;
    let face = book
        .default_face()
        .map_err(|e| read_error(call, SourceError::from(e)))?;
    let digit = digit_known(call.office, &face).then(|| digit_width(call.office, &face));
    let mut sheets = Vec::with_capacity(shown.len());
    let mut widths = Vec::with_capacity(shown.len());
    for sheet in &shown {
        let (item, facts, found) = sheet_item(call, sheet)?;
        sheets.push(item);
        widths.push(facts.map_or_else(Widths::default, |f| Widths::of(&f.widths, digit)));
        problems.extend(found);
    }
    let mut found_regions: Vec<Region> = regions.tables().cloned().collect();
    found_regions.extend(regions.declared().iter().cloned());
    let tables = found_regions.len();
    let mut unclear = Vec::new();
    for sheet in shown.iter().filter(|s| holds_cells(s)) {
        match regions.blocks(book, &sheet.name, call.sources, call.settings) {
            Ok(blocks) => {
                for block in blocks {
                    match block {
                        Block::Region(region) => found_regions.push(Region::clone(&region)),
                        Block::Unclear { address, reason } => {
                            let mut item = Map::new();
                            item.insert("address".into(), Value::from(address));
                            item.insert("code".into(), Value::from("header_unclear"));
                            item.insert("reason".into(), Value::from(reason));
                            unclear.push(Value::Object(item));
                        }
                    }
                }
            }
            Err(SourceError {
                kind: SourceErrorKind::Region(code),
                ..
            }) => {
                let mut item = Map::new();
                item.insert("code".into(), Value::from(code));
                item.insert("address".into(), Value::from(written(sheet)));
                problems.push(Value::Object(item));
            }
            Err(error) => return Err(read_error(call, error)),
        }
    }
    let names = names(call, &mut found_regions)?;
    let mut calculated = CALCULATED;
    let found = found_regions
        .into_iter()
        .map(|region| found(call, region, &mut calculated))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Gathered {
        head: head(call),
        sheets,
        widths,
        regions: found,
        tables,
        unclear,
        names,
        problems,
    })
}

fn holds_cells(sheet: &SheetEntry) -> bool {
    sheet.part.is_some() && sheet.kind.as_deref().is_some_and(|k| CELL_SHEETS.contains(&k))
}

/// A sheet as an address writes it (its name, or `#id` without one).
fn written(sheet: &SheetEntry) -> String {
    let id = sheet.id.and_then(|i| u32::try_from(i).ok());
    let name = (!sheet.name.is_empty()).then_some(sheet.name.as_str());
    format_sheet(name, id).unwrap_or_else(|_| sheet.name.clone())
}

/// The workbook's head (0.1's `_head`).
fn head(call: &BookCall<'_>) -> Map<String, Value> {
    let book = call.book;
    let mut out = Map::new();
    out.insert("kind".into(), book.kind().map_or(Value::Null, Value::from));
    out.insert(
        "date_system".into(),
        Value::from(if book.date1904() { 1904 } else { 1900 }),
    );
    if book.protected() {
        out.insert("protected".into(), Value::Bool(true));
    }
    let mut flags = Map::new();
    let calculation = book.calculation().flags();
    for code in &calculation {
        flags.insert((*code).to_owned(), Value::Bool(true));
    }
    if let Ok(rels) = book.package().relationships(book.part()) {
        for rel in rels.iter() {
            let last = rel.rel_type.rsplit('/').next().unwrap_or_default();
            let Some((_, flag)) = LINKS.iter().find(|(kind, _)| *kind == last) else {
                continue;
            };
            if *flag == "external_links" {
                let count = flags.get(*flag).and_then(Value::as_u64).unwrap_or(0);
                flags.insert((*flag).to_owned(), Value::from(count + 1));
            } else {
                flags.insert((*flag).to_owned(), Value::Bool(true));
            }
        }
    }
    if !flags.is_empty() {
        out.insert("flags".into(), Value::Object(flags));
    }
    if let Some(properties) = super::properties::properties(book) {
        out.insert("properties".into(), properties);
    }
    if !call.policies.is_empty() {
        let shown: Vec<Value> = call.policies.iter().map(policy).collect();
        let writable = if shown.len() == 1 {
            shown.into_iter().next().unwrap_or(Value::Null)
        } else {
            Value::Array(shown)
        };
        out.insert("writable".into(), writable);
    }
    out
}

/// A write policy as `describe` shows it (0.1's `WritePolicy.as_dict`): its destinations as
/// given, and its formula rules when they refuse; `"nothing"` when it lets nothing be written.
fn policy(policy: &WritePolicy) -> Value {
    if policy.cells.is_empty() && policy.tables.is_empty() {
        return Value::from("nothing");
    }
    let mut out = Map::new();
    if !policy.cells.is_empty() {
        out.insert(
            "cells".into(),
            policy.cells.iter().map(|c| Value::from(c.as_str())).collect(),
        );
    }
    if !policy.tables.is_empty() {
        let tables = policy
            .tables
            .iter()
            .map(|entry| {
                let mut item = Map::new();
                item.insert("table".into(), Value::from(entry.table.as_str()));
                if let Some(columns) = &entry.columns {
                    item.insert(
                        "columns".into(),
                        columns.iter().map(|c| Value::from(c.as_str())).collect(),
                    );
                }
                if entry.new_rows {
                    item.insert("new_rows".into(), Value::Bool(true));
                }
                Value::Object(item)
            })
            .collect();
        out.insert("tables".into(), Value::Array(tables));
    }
    if !policy.formulas {
        out.insert("formulas".into(), Value::Bool(false));
    }
    if !policy.replace_formulas {
        out.insert("replace_formulas".into(), Value::Bool(false));
    }
    Value::Object(out)
}

/// The widths a sheet's columns are given, as `xlsx_format`'s `width` takes them: each run of
/// neighbouring columns of one width, `B:B` or `B:D`, in characters
/// ([`ooxml_sheets::widths::shown_width`]); as stored (`stored`) where the default font's
/// digits are not measured.
#[derive(Debug, Default)]
pub(super) struct Widths {
    pub(super) runs: Vec<(String, Value)>,
    pub(super) stored: bool,
}

impl Widths {
    /// `given`'s runs, in `digit` (the default font's widest digit; `None`: not measured).
    fn of(given: &[ColumnWidth], digit: Option<u32>) -> Widths {
        let mut sorted: Vec<&ColumnWidth> = given.iter().collect();
        sorted.sort_by_key(|w| w.first);
        let mut joined: Vec<(u32, u32, f64)> = Vec::new();
        for width in sorted {
            let stored = width.width.parse::<f64>().unwrap_or_default();
            let value = digit.map_or(stored, |d| shown_width(stored, d));
            match joined.last_mut() {
                Some(last) if last.1 + 1 == width.first && last.2.to_bits() == value.to_bits() => last.1 = width.last,
                Some(last) if last.1 >= width.first => {}
                _ => joined.push((width.first, width.last, value)),
            }
        }
        let runs = joined
            .into_iter()
            .filter_map(|(first, last, value)| {
                let (first, last) = (column_letters(first).ok()?, column_letters(last).ok()?);
                Some((format!("{first}:{last}"), number(value)))
            })
            .collect();
        Widths {
            runs,
            stored: digit.is_none(),
        }
    }
}

/// A width as a JSON number: whole widths without a fraction.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e9 {
        #[allow(clippy::cast_possible_truncation)] // whole, small
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// A sheet as the catalogue lists it (0.1's `_sheet`), what a pass over its cells found, and
/// the issues its cells have, by code (0.1's `_sheet_problems`).
fn sheet_item(call: &BookCall<'_>, sheet: &SheetEntry) -> Result<(Value, Option<SheetFacts>, Vec<Value>), ToolError> {
    let mut out = Map::new();
    out.insert("name".into(), Value::from(sheet.name.as_str()));
    out.insert("id".into(), sheet.id.map_or(Value::Null, Value::from));
    if sheet.state != "visible" {
        out.insert("state".into(), Value::from(sheet.state.as_str()));
    }
    let unreadable = |e: ooxml_sheets::SheetsError| read_error(call, SourceError::from(e));
    let (facts, problems, hiding) = if holds_cells(sheet) {
        let (facts, problems, hiding) = scan(call, sheet).map_err(unreadable)?;
        (Some(facts), problems, hiding)
    } else {
        (None, Vec::new(), Hiding::default())
    };
    let protected = match &facts {
        Some(facts) => facts.protected,
        None => sheet.part.is_some() && call.book.protected_without_cells(sheet).map_err(unreadable)?,
    };
    if protected {
        out.insert("protected".into(), Value::Bool(true));
        if let Some(facts) = &facts {
            protection(&mut out, facts);
        }
    }
    if sheet.kind.as_deref() != Some("worksheet") {
        out.insert("type".into(), sheet.kind.as_deref().map_or(Value::Null, Value::from));
    }
    if let Some(facts) = &facts {
        let used = facts
            .used
            .and_then(|a| a.reference().ok())
            .map_or(Value::Null, Value::from);
        out.insert("used".into(), used);
        if let Some(reference) = facts.auto_filter.and_then(|a| a.reference().ok()) {
            out.insert("autofilter".into(), Value::from(reference));
            if facts.filtering {
                out.insert("filtered".into(), Value::Bool(true));
            }
        }
    }
    hidden_lines(&mut out, &hiding);
    Ok((Value::Object(out), facts, problems))
}

/// A protected sheet's protection as `xlsx_manage_sheets protect` takes it back (round 63,
/// R3.4): `allow`, in its words, and `password` where there is one. Never the hash.
fn protection(out: &mut Map<String, Value>, facts: &SheetFacts) {
    let allow: Vec<Value> = facts
        .allowed
        .iter()
        .filter_map(|a| crate::edit::manage_sheets::allow_named(a.attribute()))
        .map(Value::from)
        .collect();
    out.insert("allow".into(), Value::Array(allow));
    if facts.password {
        out.insert("password".into(), Value::Bool(true));
    }
}

/// The sheet's hidden rows and columns, as whole-row and whole-column ranges (`3:3`, `B:D`),
/// at most [`HIDDEN_LISTED`] runs of each, the rest counted (round 61).
fn hidden_lines(out: &mut Map<String, Value>, hiding: &Hiding) {
    let letters = |n: u32| ooxml_sheets::column_letters(n).unwrap_or_default();
    let found = [
        ("hidden_rows", hiding.row_runs(), false),
        ("hidden_columns", hiding.column_runs(), true),
    ];
    for (key, runs, columns) in found {
        if runs.is_empty() {
            continue;
        }
        let listed: Vec<Value> = runs
            .iter()
            .take(HIDDEN_LISTED)
            .map(|(first, last)| {
                Value::from(if columns {
                    format!("{}:{}", letters(*first), letters(*last))
                } else {
                    format!("{first}:{last}")
                })
            })
            .collect();
        out.insert(key.into(), Value::Array(listed));
        if runs.len() > HIDDEN_LISTED {
            out.insert(format!("{key}_cut"), Value::from(runs.len() - HIDDEN_LISTED));
        }
    }
}

/// One pass over `sheet`'s cells: what it finds of the sheet, and each issue its cells have
/// with its first address and count, by code, the cells a declared table hides left out.
fn scan(
    call: &BookCall<'_>,
    sheet: &SheetEntry,
) -> Result<(SheetFacts, Vec<Value>, Hiding), ooxml_sheets::SheetsError> {
    let hidden = call.regions.withheld(&sheet.name);
    let mut counted: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let (facts, hiding) = read_cells_hiding(call.book, sheet, call.settings, &mut |cell: TypedCell| {
        if !hidden.iter().any(|a| inside(*a, cell.cell)) {
            for code in issues(&cell) {
                counted
                    .entry(code.to_owned())
                    .and_modify(|(n, _)| *n += 1)
                    .or_insert_with(|| (1, cell.address.clone()));
            }
        }
        true
    })?;
    let problems = counted
        .into_iter()
        .map(|(code, (count, address))| problem(&code, Some(&address), count))
        .collect();
    Ok((facts, problems, hiding))
}

fn inside(area: Area, cell: Cell) -> bool {
    (area.first.row..=area.last.row).contains(&cell.row)
        && (area.first.column..=area.last.column).contains(&cell.column)
}

/// The issues a cell counts toward: its value's, `at_limit`, `volatile`, `external_formula`.
fn issues(cell: &TypedCell) -> Vec<&'static str> {
    let mut out = Vec::new();
    if let Some(issue) = cell.issue {
        out.push(issue.as_str());
    }
    if cell.at_limit {
        out.push("at_limit");
    }
    if let Some(formula) = &cell.formula {
        if formula.volatile {
            out.push("volatile");
        }
        if formula.external {
            out.push("external_formula");
        }
    }
    out
}

/// A problem as the catalogue lists it (0.1's `_problem`).
pub(super) fn problem(code: &str, address: Option<&str>, count: usize) -> Value {
    let mut out = Map::new();
    out.insert("code".into(), Value::from(code));
    if let Some(address) = address {
        out.insert("address".into(), Value::from(address));
    }
    if count != 1 {
        out.insert("count".into(), Value::from(count));
    }
    Value::Object(out)
}

/// What is odd about the tables and names (0.1's `Regions.problems`): each table's flags (but
/// at cells a declared table hides), a table that cannot be read (`bad_table`), a name whose
/// scope names no sheet (`bad_scope`), two tables or names with one name (`duplicate_name`),
/// each once.
fn region_problems(call: &BookCall<'_>) -> Result<Vec<Value>, ToolError> {
    let (book, regions) = (call.book, call.regions);
    let unreadable = |e: ooxml_sheets::SheetsError| read_error(call, SourceError::from(e));
    let mut out: Vec<Value> = Vec::new();
    for table in book.tables().map_err(unreadable)?.iter() {
        if regions.sheet_withheld(&table.sheet) {
            continue;
        }
        for (code, address) in &table.flags {
            if !in_withheld(call, address) {
                out.push(problem(code, Some(address), 1));
            }
        }
        if table.area.is_some() && table.flags.iter().any(|(code, _)| code == "bad_ref") {
            let sheet = ooxml_sheets::address::quote_sheet(&table.sheet).unwrap_or_else(|_| table.sheet.clone());
            out.push(problem(
                "bad_table",
                (!table.sheet.is_empty()).then_some(sheet.as_str()),
                1,
            ));
        }
    }
    let names = regions.names(book).map_err(unreadable)?;
    for name in &names {
        if name.bad_scope.is_some() {
            out.push(problem("bad_scope", None, 1));
        }
    }
    let mut seen: HashSet<(Option<String>, String)> = HashSet::new();
    let mut named: Vec<(String, Option<String>)> = regions.excel_tables().map(|t| (t.name.clone(), None)).collect();
    named.extend(names.iter().map(|n| (n.name.clone(), n.scope.clone())));
    for (text, scope) in named {
        let key = (scope.as_deref().map(casefold), casefold(&text));
        if seen.contains(&key) && is_address_name(&text) {
            out.push(problem("duplicate_name", Some(&name_text(&text, scope.as_deref())), 1));
        }
        seen.insert(key);
    }
    let mut unique: Vec<Value> = Vec::with_capacity(out.len());
    for item in out {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    Ok(unique)
}

/// Whether `address` (a cell or range, as a problem gives it) holds a cell a declared table
/// hides.
fn in_withheld(call: &BookCall<'_>, address: &str) -> bool {
    if !address.contains('!') {
        return false;
    }
    let Ok(Address::Range(range)) = parse_address(address) else {
        return false;
    };
    let SheetRef::Name(sheet) = range.sheet() else {
        return false;
    };
    let area = range.area();
    call.regions.withheld(sheet).iter().any(|a| {
        a.first.row <= area.last.row
            && area.first.row <= a.last.row
            && a.first.column <= area.last.column
            && area.first.column <= a.last.column
    })
}

/// `t:Prices`, or `t:Stock!Prices` for a name local to a sheet.
pub(in crate::read) fn name_text(name: &str, scope: Option<&str>) -> String {
    let base = TableBase::Named {
        name: name.to_owned(),
        scope: scope.map(|s| SheetRef::Name(s.to_owned())),
    };
    TableAddress::new(base, ooxml_sheets::address::Selection::default())
        .map_or_else(|_| format!("t:{name}"), |a| a.to_string())
}

/// The defined names that are not listed as regions, each with why (0.1's names pass of
/// `_gather`); those over a range added to `regions`.
fn names(call: &BookCall<'_>, regions: &mut Vec<Region>) -> Result<Vec<Value>, ToolError> {
    let book = call.book;
    let unreadable = |e: ooxml_sheets::SheetsError| read_error(call, SourceError::from(e));
    let mut out = Vec::new();
    for name in call.regions.names(book).map_err(unreadable)? {
        if name.builtin {
            continue;
        }
        let address = (is_address_name(&name.name) && name.bad_scope.is_none())
            .then(|| name_text(&name.name, name.scope.as_deref()));
        let (Ok(_), Some(address)) = (&name.range, &address) else {
            let mut item = Map::new();
            item.insert("name".into(), Value::from(address.as_deref().unwrap_or(&name.name)));
            if let Err(reason) = &name.range {
                item.insert("not_a_range".into(), Value::from(reason.as_str()));
            }
            if name.hidden {
                item.insert("hidden".into(), Value::Bool(true));
            }
            out.push(Value::Object(item));
            continue;
        };
        let found = match parse_address(address) {
            Ok(Address::Table(table)) => call.regions.find(book, &table.whole(), call.sources, call.settings),
            _ => continue,
        };
        match found {
            Ok(region) => regions.push(region.into_owned()),
            Err(error) => {
                let code = match error.kind {
                    SourceErrorKind::Region("declared") => continue,
                    SourceErrorKind::Region(code) => code,
                    SourceErrorKind::Unreadable | SourceErrorKind::Stopped => return Err(read_error(call, error)),
                    _ => "unknown",
                };
                let mut item = Map::new();
                item.insert("name".into(), Value::from(address.as_str()));
                item.insert("not_a_range".into(), Value::from(code));
                out.push(Value::Object(item));
            }
        }
    }
    Ok(out)
}

/// `region` profiled, its key columns and its first rows (0.1's `_found`); at most `room` of
/// its cells calculated.
fn found(call: &BookCall<'_>, region: Region, room: &mut usize) -> Result<Found, ToolError> {
    let (stats, keys, samples, uncalculated) = {
        let mut cells = read_region(call.tables(), &region).map_err(|e| read_error(call, e))?;
        cells
            .serve_within(0..region.columns.len(), 1..=region.rows(), room)
            .map_err(|e| read_error(call, e))?;
        let stats = profile(call, &cells, &region.columns)?;
        let keys = match &region.key {
            Some(key) => vec![key.clone()],
            None if stats.iter().any(may_be_key) => cells.key_candidates().map_err(|e| read_error(call, e))?,
            None => Vec::new(),
        };
        let shown = if region.shape.as_str() == "key_value" {
            FIELDS_SHOWN
        } else {
            SAMPLE_ROWS
        };
        let samples = samples(call, &cells, shown);
        (stats, keys, samples, cells.take_uncalculated())
    };
    let filter = if region.kind == RegionKind::Table {
        let tables = call.book.tables().map_err(|e| read_error(call, SourceError::from(e)))?;
        tables
            .iter()
            .find(|t| t.name == region.name)
            .map(|t| (t.auto_filter.is_some(), t.filtering))
    } else {
        None
    };
    Ok(Found {
        region,
        keys,
        stats,
        samples,
        filter,
        uncalculated,
    })
}

/// Whether a column's profile leaves it able to be a key: every data cell a value, all
/// different (or too many to count), text or numbers (0.1's `_may_be_key`).
fn may_be_key(stats: &Map<String, Value>) -> bool {
    let number = |name: &str| stats.get(name).and_then(Value::as_u64);
    let rows = number("rows").unwrap_or(0);
    let types_ok = stats
        .get("types")
        .and_then(Value::as_object)
        .is_some_and(|t| t.keys().all(|k| k == "text" || k == "number"));
    rows > 0
        && number("filled") == Some(rows)
        && (stats.get("distinct") == Some(&Value::Null) || number("distinct") == Some(rows))
        && types_ok
}

/// The first `shown` data rows of a region, each value as a read of its cells gives it
/// (cleaned by a declared column's rules).
fn samples(call: &BookCall<'_>, cells: &TableCells<'_>, shown: usize) -> Vec<Vec<Sampled>> {
    let width = cells.region.columns.len();
    (1..=cells.region.rows().min(shown))
        .map(|position| {
            (0..width)
                .map(|offset| match cells.cell(position, offset) {
                    Some(cell) => {
                        let cleaned = cells.cleaned(position, offset);
                        let read =
                            ReadValue::of(&cell, (String::new(), cell.cell), false, cleaned, call.settings, None);
                        Sampled {
                            t: read.json.get("t").and_then(Value::as_str).unwrap_or("blank").to_owned(),
                            v: read.json.get("v").cloned().unwrap_or(Value::Null),
                        }
                    }
                    None => Sampled {
                        t: "blank".to_owned(),
                        v: Value::Null,
                    },
                })
                .collect()
        })
        .collect()
}
