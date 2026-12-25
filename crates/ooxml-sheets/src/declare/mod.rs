//! Owns: the application's declared tables applied to a workbook as it opens
//! ([`declare_tables`]), as xlsx-agent 0.1.43's `declare_tables` applies them: every
//! declaration checked against the workbook first, then all kept, into the version's
//! [`Regions`]. Sheets by name or glob; a table over several sheets read as one; its header
//! row given, or found by its text; its data rows' end; its key column, every row's key its
//! own; column ids, descriptions and fields derived from another; columns hidden from the
//! model; key-value tables; tables with a capacity; whole sheets withheld from the model.
//! Each refusal is 0.1's ([`ConfigError`]: its code, path, words and options), naming sheets,
//! cells, paths and what the declaration gave, never a cell's content.
//!
//! The tables are declared once, as the workbook opens: no table is kept before them, so
//! 0.1's check that a table kept already reads no sheet now withheld (`on_hidden_sheet`) has
//! nothing to check, and a hidden column is read while its table is declared.
//!
//! Must not: change the workbook, or keep a cell it read.

mod build;
mod cells;
mod columns;
mod keys;
pub(crate) use columns::header_names;
pub use keys::UncheckedKeys;

use crate::book::SheetEntry;
use crate::calculated::Versions;
use crate::cells::ReadSettings;
use crate::config::{ConfigError, HiddenSheets, TableSpec};
use crate::source::{covered, meet, named, Region, Regions, SourceCache, TableReading};
use crate::{column_letters, Area, Cell, SheetsError, Workbook};
use build::Built;
use cells::{globbed, Reader};
use ooxml_base::pystr::casefold;
use ooxml_base::Cancel;
use std::collections::{BTreeSet, HashMap};

/// Why tables could not be declared on a workbook.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum DeclareError {
    /// A declaration does not fit the workbook.
    #[error(transparent)]
    Refused(#[from] ConfigError),
    /// The workbook's parts could not be read.
    #[error("{0}")]
    Unreadable(String),
    /// It was cancelled.
    #[error("the workbook's opening was cancelled")]
    Cancelled,
}

/// The tables declared on a workbook.
#[derive(Debug, Clone)]
pub struct DeclaredTables {
    /// The workbook's regions, the tables among them.
    pub regions: Regions,
    /// The tables with keys that could not be checked, each once.
    pub unchecked: Vec<UncheckedKeys>,
}

impl From<SheetsError> for DeclareError {
    fn from(error: SheetsError) -> Self {
        DeclareError::Unreadable(error.to_string())
    }
}

/// A declaration refused.
pub(crate) fn refused(code: &str, path: &str, message: impl AsRef<str>, valid_options: Vec<String>) -> DeclareError {
    let message = message.as_ref();
    DeclareError::Refused(ConfigError {
        code: code.to_owned(),
        path: path.to_owned(),
        message: if path.is_empty() {
            format!("declaration: {message}")
        } else {
            format!("declaration {path}: {message}")
        },
        valid_options,
    })
}

/// The regions of `workbook` with `tables` declared on it and the sheets `hidden` names
/// withheld from the model, its cells read with `settings`: every declaration checked
/// against the workbook before any is kept. An optional table whose sheets are not there
/// is left out. Key cells that ask for it are calculated last, once every hidden cell is
/// known, what that keeps going to `cache` (this version's) within `versions`; `cancel` ends
/// it. `settings` gives no moment, so that a key resting on the clock is not judged by one.
///
/// # Errors
/// [`DeclareError::Refused`] with 0.1's code, path, words and options for the first
/// declaration that does not fit; [`DeclareError::Unreadable`] for a part that cannot be
/// read; [`DeclareError::Cancelled`].
pub fn declare_tables(
    workbook: &Workbook,
    tables: &[TableSpec],
    hidden: &[HiddenSheets],
    (settings, cache): (&ReadSettings, &SourceCache),
    versions: &Versions,
    cancel: &dyn Cancel,
) -> Result<DeclaredTables, DeclareError> {
    let tables = tables
        .iter()
        .map(|spec| redacted_spec(workbook, spec))
        .collect::<Result<Vec<_>, _>>()?;
    let tables = tables.as_slice();
    let mut withheld: BTreeSet<String> = BTreeSet::new();
    for spec in hidden {
        withheld.extend(withheld_names(workbook, spec)?);
    }
    let regions = Regions::of(workbook)?.declaring(Vec::new(), withheld.clone());
    let mut reader = Reader::new(workbook, settings);
    let mut built: Vec<Option<Region>> = Vec::new();
    // the tables whose keys are calculated: each one's place among the declared, and what declares it
    let mut waiting: Vec<(usize, &TableSpec)> = Vec::new();
    for spec in tables {
        let after = below(&built);
        let made = Built {
            workbook,
            regions: &regions,
            spec,
            after: &after,
        }
        .build(&mut reader)?;
        if let Some(region) = &made {
            if keys::check(region, spec, (&mut reader, workbook), None)?.is_none() {
                waiting.push((built.iter().flatten().count(), spec));
            }
        }
        built.push(made);
    }
    let built = bounded(built);
    check_withheld(tables, &built)?;
    let regions = regions.declaring(built.into_iter().flatten().collect(), withheld);
    let waiting: Vec<(&Region, &TableSpec)> = waiting
        .into_iter()
        .filter_map(|(place, spec)| Some((regions.declared().get(place)?, spec)))
        .collect();
    let mut columns = Vec::new();
    for (region, _) in &waiting {
        columns.extend(keys::columns_of(region)?);
    }
    reader.keep_only(&columns);
    let mut unchecked = Vec::new();
    for (region, spec) in waiting {
        let on = TableReading::new((workbook, &regions), (settings, cache), versions, cancel);
        unchecked.extend(keys::check(region, spec, (&mut reader, workbook), Some(on.serving()))?);
    }
    unchecked.retain(|keys: &UncheckedKeys| keys.count() > 0);
    Ok(DeclaredTables { regions, unchecked })
}

/// `spec` with the texts it finds the workbook's by -- headers, the key, a header's `match`,
/// the field a derived field reads -- redacted as the workbook's are, so that it still finds
/// them (0.1's `_redacted_spec`).
///
/// # Errors
/// `redacted_term`, by its path only, for a table name, column id or description of the
/// declaration's own that holds a redacted term: the model would read it.
fn redacted_spec(workbook: &Workbook, spec: &TableSpec) -> Result<TableSpec, DeclareError> {
    let Some(redaction) = workbook.redaction() else {
        return Ok(spec.clone());
    };
    let own = |text: Option<&str>, path: String| match text {
        Some(text) if redaction.holds(text) => Err(refused(
            "redacted_term",
            &path,
            "holds a term the workbook's redaction replaces, and the model would read it: write it without the term",
            Vec::new(),
        )),
        _ => Ok(()),
    };
    let shown = |text: &str| redaction.text(text).into_owned();
    own(Some(&spec.name), format!("{}.name", spec.path))?;
    own(spec.description.as_deref(), format!("{}.description", spec.path))?;
    let mut out = spec.clone();
    for field in &mut out.fields {
        own(field.id.as_deref(), format!("{}.id", field.path))?;
        own(field.description.as_deref(), format!("{}.description", field.path))?;
        field.from_field = field.from_field.as_deref().map(shown);
        field.header = field.header.as_deref().map(shown);
    }
    out.key = out.key.as_deref().map(shown);
    out.header_match = out.header_match.iter().map(|t| shown(t)).collect();
    Ok(out)
}

/// The sheets `spec` withholds from the model, by name folded. A sheet's name is never in
/// a message: one that is no sheet is refused by its path only.
fn withheld_names(workbook: &Workbook, spec: &HiddenSheets) -> Result<BTreeSet<String>, DeclareError> {
    let every = workbook.sheets();
    let shown: Vec<String> = every.iter().map(|s| s.name.clone()).collect();
    let mut out = BTreeSet::new();
    for (n, wanted) in spec.sheets.iter().enumerate() {
        let at = if spec.sheets.len() == 1 {
            format!("{}.sheets", spec.path)
        } else {
            format!("{}.sheets[{n}]", spec.path)
        };
        if is_glob(wanted) {
            let pattern = casefold(wanted);
            // A sheet's name shown or stored (a redaction may change the one shown).
            let found: Vec<String> = every
                .iter()
                .filter(|s| !s.name.is_empty() && sheet_globbed(s, &pattern))
                .flat_map(|s| [casefold(&s.name), casefold(s.stored_name())])
                .collect();
            if found.is_empty() && !spec.optional {
                return Err(refused(
                    "no_sheets",
                    &at,
                    "the glob matches no sheet",
                    shown.iter().take(50).cloned().collect(),
                ));
            }
            out.extend(found);
            continue;
        }
        let folded = casefold(wanted);
        match every
            .iter()
            .find(|s| casefold(&s.name) == folded || casefold(s.stored_name()) == folded)
        {
            Some(sheet) => {
                out.insert(casefold(&sheet.name));
                out.insert(casefold(sheet.stored_name()));
            }
            None if spec.optional => {}
            None => {
                let names: Vec<&str> = shown.iter().map(String::as_str).collect();
                return Err(refused(
                    "unknown_sheet",
                    &at,
                    "no sheet has that name",
                    crate::address::nearest(wanted, &names),
                ));
            }
        }
    }
    Ok(out)
}

/// Whether a declaration's sheet is a glob.
pub(crate) fn is_glob(text: &str) -> bool {
    text.contains(['*', '?', '['])
}

/// The last row of the tables declared so far, by sheet (folded): a header found by its
/// text is looked for below them.
fn below(built: &[Option<Region>]) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    for region in built.iter().flatten() {
        let parts: Vec<(&str, u32)> = match &region.span {
            Some(span) => span
                .parts
                .iter()
                .map(|p| (p.sheet.as_str(), p.last.max(p.header.unwrap_or(0))))
                .collect(),
            None => vec![(region.sheet.as_str(), region.area.last.row)],
        };
        for (sheet, last) in parts {
            let entry = out.entry(casefold(sheet)).or_default();
            *entry = (*entry).max(last);
        }
    }
    out
}

/// `built` with each part's hidden columns ending just above the header (the first row,
/// without one) of the next table declared on the same sheet below it; with no such table,
/// at the sheet's last row.
fn bounded(built: Vec<Option<Region>>) -> Vec<Option<Region>> {
    let mut tops: HashMap<String, Vec<u32>> = HashMap::new();
    for region in built.iter().flatten() {
        match &region.span {
            Some(span) => {
                for part in &span.parts {
                    tops.entry(casefold(&part.sheet)).or_default().push(part.top());
                }
            }
            None => tops
                .entry(casefold(&region.sheet))
                .or_default()
                .push(region.area.first.row),
        }
    }
    built
        .into_iter()
        .map(|region| {
            let mut region = region?;
            if let Some(span) = region.span.as_mut().filter(|s| !s.hidden.is_empty()) {
                for part in &mut span.parts {
                    let next = tops
                        .get(&casefold(&part.sheet))
                        .into_iter()
                        .flatten()
                        .filter(|top| **top > part.last && **top > part.header.unwrap_or(0))
                        .min();
                    if let Some(next) = next {
                        part.end = Some(next - 1);
                    }
                }
            }
            Some(region)
        })
        .collect()
}

/// No table shows a cell another hides from the model: refused (`hidden_elsewhere`), naming
/// the column, its sheet and the table that hides it, so the declaration hides it too.
fn check_withheld(specs: &[TableSpec], built: &[Option<Region>]) -> Result<(), DeclareError> {
    let hiding: Vec<(String, &str, Area)> = built
        .iter()
        .flatten()
        .filter_map(|r| r.span.as_ref().map(|s| (named(&r.name, None), s)))
        .flat_map(|(text, span)| span.withheld().into_iter().map(move |(s, a)| (text.clone(), s, a)))
        .collect();
    for (spec, region) in specs.iter().zip(built) {
        let Some(region) = region else { continue };
        let text = named(&region.name, None);
        for (sheet, area) in shown(region) {
            for (other, hidden_sheet, hidden) in &hiding {
                if *other != text && casefold(hidden_sheet) == casefold(sheet) && meet(area, *hidden) {
                    let column = column_letters(hidden.first.column).unwrap_or_default();
                    return Err(refused(
                        "hidden_elsewhere",
                        &format!("{}.fields", spec.path),
                        format!(
                            "column {column} of sheet {} is hidden from the model by {other}; hide it here too",
                            written(sheet)
                        ),
                        vec![column],
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The cells a declared table shows, sheet by sheet, a rectangle per column.
fn shown(region: &Region) -> Vec<(&str, Area)> {
    let Some(span) = &region.span else {
        return covered(region);
    };
    let mut out = Vec::new();
    for (sheet, area) in span.areas() {
        for column in &span.columns {
            out.push((
                sheet,
                Area {
                    first: Cell {
                        row: area.first.row,
                        column: *column,
                    },
                    last: Cell {
                        row: area.last.row,
                        column: *column,
                    },
                },
            ));
        }
    }
    out
}

/// A sheet as an address writes it.
pub(crate) fn written(sheet: &str) -> String {
    crate::address::quote_sheet(sheet).unwrap_or_else(|_| sheet.to_owned())
}

/// The sheets the workbook shows: none withheld from the model.
/// Whether a declaration's glob (folded) matches `sheet`'s name, shown or stored.
pub(crate) fn sheet_globbed(sheet: &SheetEntry, pattern: &str) -> bool {
    globbed(&casefold(&sheet.name), pattern) || globbed(&casefold(sheet.stored_name()), pattern)
}

pub(crate) fn shown_sheets<'a>(workbook: &'a Workbook, regions: &Regions) -> Vec<&'a SheetEntry> {
    workbook
        .sheets()
        .iter()
        .filter(|s| !regions.sheet_withheld(&s.name))
        .collect()
}
