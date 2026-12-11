//! Owns: a declared table's columns and key against its sheets (0.1's `_region`,
//! `_own_columns` and `_check_keys`): each field found by its column or header; the columns'
//! names, ids, descriptions and rules; the columns hidden from the model; the fields derived
//! from another; the key column, every data row's key its own; the merged areas of one
//! column in its data rows, whose first cell's value its reading gives each of their rows
//! (`merged_cells_filled`, as a detected region's: round 61); and the [`Region`] made, read
//! through a [`Span`] when it lies on several sheets, hides a column, cleans one or derives
//! one.
//!
//! Must not: keep the table.

use super::build::{Below, KEY_VALUE_COLUMNS};
use super::cells::Reader;
use super::{refused, written, DeclareError};
use crate::config::{Clean, FieldSpec, TableSpec, TableType};
use crate::source::{key_text, Part, Region, RegionKind, Shape, Span};
use crate::{column_index, column_letters, Area, Cell, Workbook};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use std::collections::HashMap;

/// A header row's texts as column names: a blank name, or one two columns share (case
/// aside), becomes the column's letter (`Column F`), flagged (`blank_header`,
/// `duplicate_header`) at its cell.
pub(crate) fn header_names(
    texts: &[String],
    row: u32,
    left: u32,
    flags: &mut Vec<(String, String)>,
    sheet: &str,
) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for name in texts.iter().filter(|n| !n.is_empty()) {
        *seen.entry(casefold(name)).or_default() += 1;
    }
    let mut out = Vec::with_capacity(texts.len());
    for (offset, name) in texts.iter().enumerate() {
        let column = left + u32::try_from(offset).unwrap_or(0);
        let letters = column_letters(column).unwrap_or_default();
        let at = format!("{sheet}!{letters}{row}");
        if name.is_empty() {
            flags.push(("blank_header".into(), at));
        } else if seen.get(&casefold(name)).copied().unwrap_or(0) > 1 {
            flags.push(("duplicate_header".into(), at));
        } else {
            out.push(name.clone());
            continue;
        }
        out.push(format!("Column {letters}"));
    }
    out
}

/// A table's columns, `left` to `right` on its sheets, named `names` by its header.
pub(crate) struct Columns<'a> {
    pub(crate) spec: &'a TableSpec,
    pub(crate) left: u32,
    pub(crate) right: u32,
    pub(crate) names: Vec<String>,
}

/// One sheet column of the table, as its fields declare it.
#[derive(Debug, Clone, Default)]
struct Col {
    /// Its sheet column.
    column: u32,
    /// Its header's name.
    name: String,
    /// The id its field gives it.
    id: Option<String>,
    /// Its field's description.
    note: Option<String>,
    /// Hidden from the model.
    hidden: bool,
    /// Its field's rules.
    clean: Option<Clean>,
}

impl Col {
    /// What the table calls it: its id, else its header's name.
    fn called(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.name)
    }

    /// Whether `wanted` (folded) is its id or name, or its header's.
    fn is(&self, wanted: &str) -> bool {
        casefold(self.called()) == wanted || casefold(&self.name) == wanted
    }
}

/// One of the table's own columns: the sheet column it reads, and the field derived from
/// it that it is (`None`: the column itself).
type Own<'a> = (&'a Col, Option<&'a FieldSpec>);

impl Columns<'_> {
    /// The table, its columns and key checked, over `parts`.
    pub(crate) fn region(
        &self,
        parts: Vec<Part>,
        flags: Vec<(String, String)>,
        belows: &[Below],
        reader: &mut Reader<'_>,
        workbook: &Workbook,
    ) -> Result<Region, DeclareError> {
        let spec = self.spec;
        let cols = self.declared()?;
        if cols.iter().all(|c| c.hidden) {
            return Err(refused(
                "no_columns",
                &format!("{}.fields", spec.path),
                "every column is hidden",
                Vec::new(),
            ));
        }
        let own = self.own_columns(&cols)?;
        self.check_ids(&own)?;
        if spec.kind == TableType::KeyValue && cols.iter().take(2).any(|c| c.hidden) {
            return Err(refused(
                "hidden_key",
                &format!("{}.fields", spec.path),
                "a key-value table's field and value columns are never hidden",
                Vec::new(),
            ));
        }
        let key = self.key(&own, &cols)?;
        if let Some(col) = key.and_then(|k| cols.iter().find(|c| c.called() == k.called())) {
            if col.clean.is_some() {
                let field = self
                    .field_of(col)
                    .map_or_else(|| format!("{}.fields", spec.path), |f| f.path.clone());
                return Err(refused(
                    "clean_key",
                    &format!("{field}.clean"),
                    "the key column is not cleaned: an address by key names the key as its cell holds it, and two keys cleaned alike would name one row",
                    Vec::new(),
                ));
            }
        }
        let mut region = self.made(&own, key.map(|k| k.called().to_owned()), flags, belows);
        self.place(&mut region, parts, &own, &cols)?;
        if spec.kind == TableType::Rows {
            region.fills = merged_fills(&region, reader, workbook)?;
        }
        if region.key.is_some() {
            check_keys(&region, &spec.path, reader, workbook)?;
        }
        Ok(region)
    }

    /// Each sheet column as the fields not derived from another declare it.
    fn declared(&self) -> Result<Vec<Col>, DeclareError> {
        let spec = self.spec;
        let mut cols: Vec<Col> = (self.left..=self.right)
            .zip(&self.names)
            .map(|(column, name)| Col {
                column,
                name: name.clone(),
                ..Col::default()
            })
            .collect();
        if spec.kind == TableType::KeyValue && spec.header_row > 0 {
            for (col, fixed) in cols.iter_mut().zip(KEY_VALUE_COLUMNS) {
                col.id = Some(fixed.to_owned());
            }
        }
        let mut seen: HashMap<u32, &str> = HashMap::new();
        for field in spec.fields.iter().filter(|f| f.from_field.is_none()) {
            let column = self.column_of_field(field, &cols)?;
            if let Some(first) = seen.get(&column) {
                return Err(refused(
                    "duplicate_field",
                    &field.path,
                    format!(
                        "column {} is declared twice (first at {first})",
                        column_letters(column).unwrap_or_default()
                    ),
                    Vec::new(),
                ));
            }
            seen.insert(column, &field.path);
            if let Some(col) = cols.iter_mut().find(|c| c.column == column) {
                if field.id.is_some() {
                    col.id.clone_from(&field.id);
                }
                col.note.clone_from(&field.description);
                col.hidden = field.hidden;
                col.clean.clone_from(&field.clean);
            }
        }
        Ok(cols)
    }

    /// The region `own` makes, before it is placed on its sheets.
    fn made(&self, own: &[Own<'_>], key: Option<String>, mut flags: Vec<(String, String)>, belows: &[Below]) -> Region {
        let spec = self.spec;
        let sheet_columns: Vec<u32> = own.iter().map(|(c, _)| c.column).collect();
        // What the table says of its cells names no cell of a column hidden from the model:
        // a header flag there is dropped, and more below is flagged at its first visible cell.
        flags.retain(|(_, address)| column_of(address).is_none_or(|c| sheet_columns.contains(&c)));
        for below in belows {
            let first = below
                .iter()
                .filter(|(column, _)| sheet_columns.contains(column))
                .map(|(column, (row, address))| (*row, *column, address))
                .min();
            if let Some((_, _, address)) = first {
                flags.push(("rows_below".into(), address.clone()));
            }
        }
        let mut unique = Vec::new();
        for flag in flags {
            if !unique.contains(&flag) {
                unique.push(flag);
            }
        }
        let derived: Vec<Option<String>> = own.iter().map(|(c, f)| f.map(|_| c.called().to_owned())).collect();
        let id = |f: Option<&FieldSpec>| f.and_then(|f| f.id.clone());
        Region {
            kind: RegionKind::Declared,
            name: spec.name.clone(),
            scope: None,
            hidden: false,
            sheet: String::new(),
            sheet_id: None,
            area: Area {
                first: Cell { row: 1, column: 1 },
                last: Cell { row: 1, column: 1 },
            },
            header_rows: u32::from(spec.header_row > 0),
            totals_rows: 0,
            columns: own
                .iter()
                .map(|(c, f)| id(*f).unwrap_or_else(|| c.called().to_owned()))
                .collect(),
            key,
            flags: unique,
            headers: own
                .iter()
                .map(|(c, f)| id(*f).unwrap_or_else(|| c.name.clone()))
                .collect(),
            notes: own
                .iter()
                .map(|(c, f)| f.map_or_else(|| c.note.clone(), |f| f.description.clone()))
                .collect(),
            about: spec.description.clone(),
            shape: match spec.kind {
                TableType::Rows => Shape::Rows,
                TableType::KeyValue => Shape::KeyValue,
            },
            capacity: spec.capacity.and_then(|c| u32::try_from(c).ok()),
            derived: if derived.iter().any(Option::is_some) {
                derived
            } else {
                Vec::new()
            },
            span: None,
            title: None,
            fills: Vec::new(),
        }
    }

    /// `region` placed on its sheets: one rectangle of one sheet, or a [`Span`] when it lies
    /// on several, hides a column, cleans one or derives one.
    fn place(&self, region: &mut Region, parts: Vec<Part>, own: &[Own<'_>], cols: &[Col]) -> Result<(), DeclareError> {
        let path = &self.spec.path;
        let hidden: Vec<u32> = cols.iter().filter(|c| c.hidden).map(|c| c.column).collect();
        let every: Vec<Option<Clean>> = own
            .iter()
            .map(|(c, f)| f.map_or_else(|| c.clean.clone(), |f| f.clean.clone()))
            .collect();
        let rules = if every.iter().any(Option::is_some) {
            every
        } else {
            Vec::new()
        };
        match parts.as_slice() {
            [part] if hidden.is_empty() && rules.is_empty() && region.derived.is_empty() => {
                let top = part.top();
                if part.last < top {
                    return Err(refused(
                        "no_rows",
                        path,
                        format!(
                            "sheet {} has no data rows, and the table no header row",
                            written(&part.sheet)
                        ),
                        Vec::new(),
                    ));
                }
                region.sheet.clone_from(&part.sheet);
                region.sheet_id = part.sheet_id;
                region.area = Area {
                    first: Cell {
                        row: top,
                        column: self.left,
                    },
                    last: Cell {
                        row: part.last.max(top),
                        column: self.right,
                    },
                };
            }
            _ => {
                if region.header_rows == 0 && parts.iter().all(|p| p.rows() == 0) {
                    return Err(refused(
                        "no_rows",
                        path,
                        "the sheets have no data rows, and the table no header row",
                        Vec::new(),
                    ));
                }
                let span = Span {
                    name: format!("t:{}", self.spec.name),
                    parts,
                    columns: own.iter().map(|(c, _)| c.column).collect(),
                    header_rows: region.header_rows,
                    left: self.left,
                    right: self.right,
                    hidden,
                    clean: rules,
                };
                region.sheet.clone_from(&span.name);
                region.area = span.area();
                region.span = Some(span);
            }
        }
        Ok(())
    }

    /// The sheet column a field names, by its column or its header.
    fn column_of_field(&self, field: &FieldSpec, cols: &[Col]) -> Result<u32, DeclareError> {
        if let Some(column) = field.column {
            if (self.left..=self.right).contains(&column) {
                return Ok(column);
            }
            return Err(refused(
                "unknown_column",
                &format!("{}.column", field.path),
                format!(
                    "column {} is outside the table's, {}:{}",
                    column_letters(column).unwrap_or_default(),
                    column_letters(self.left).unwrap_or_default(),
                    column_letters(self.right).unwrap_or_default()
                ),
                Vec::new(),
            ));
        }
        let header = field.header.as_deref().unwrap_or_default();
        let folded = casefold(header);
        if let Some(found) = cols.iter().find(|c| casefold(&c.name) == folded) {
            return Ok(found.column);
        }
        let shown: Vec<&str> = cols
            .iter()
            .filter(|c| !self.field_of(c).is_some_and(|f| f.hidden))
            .map(|c| c.name.as_str())
            .collect();
        Err(refused(
            "unknown_column",
            &format!("{}.header", field.path),
            format!("no column has the header {}", repr_str(header)),
            crate::address::nearest(header, &shown),
        ))
    }

    /// The field that declares `col`, by column or header.
    fn field_of(&self, col: &Col) -> Option<&FieldSpec> {
        let name = casefold(&col.name);
        self.spec.fields.iter().find(|field| {
            field.column == Some(col.column) || field.header.as_deref().is_some_and(|h| casefold(h) == name)
        })
    }

    /// The table's own columns, in order: each visible column, each followed by the fields
    /// derived from it in the declaration's order. A field derived from another reads a
    /// visible column that is no derived field itself, named by its id or header.
    fn own_columns<'c>(&'c self, cols: &'c [Col]) -> Result<Vec<Own<'c>>, DeclareError> {
        let derived: Vec<&FieldSpec> = self.spec.fields.iter().filter(|f| f.from_field.is_some()).collect();
        let ids: Vec<String> = derived.iter().filter_map(|f| f.id.as_deref()).map(casefold).collect();
        let mut after: HashMap<u32, Vec<&FieldSpec>> = HashMap::new();
        for field in derived {
            let source = field.from_field.as_deref().unwrap_or_default();
            let wanted = casefold(source);
            let at = format!("{}.from_field", field.path);
            let Some(found) = cols.iter().find(|c| c.is(&wanted)) else {
                if ids.contains(&wanted) {
                    return Err(refused(
                        "bad_source",
                        &at,
                        format!(
                            "{} is itself a field derived from another: name the column that one reads (a field derives from a column of the table's own)",
                            repr_str(source)
                        ),
                        Vec::new(),
                    ));
                }
                let shown: Vec<&str> = cols.iter().filter(|c| !c.hidden).map(Col::called).collect();
                return Err(refused(
                    "unknown_column",
                    &at,
                    format!("no column {} in the table", repr_str(source)),
                    crate::address::nearest(source, &shown),
                ));
            };
            if found.hidden {
                return Err(refused(
                    "bad_source",
                    &at,
                    format!(
                        "column {} is hidden from the model, and a field derived from it would show its cells: show the column, or derive from another",
                        repr_str(source)
                    ),
                    Vec::new(),
                ));
            }
            after.entry(found.column).or_default().push(field);
        }
        let mut out: Vec<Own<'c>> = Vec::new();
        for col in cols.iter().filter(|c| !c.hidden) {
            out.push((col, None));
            out.extend(after.get(&col.column).into_iter().flatten().map(|f| (col, Some(*f))));
        }
        Ok(out)
    }

    /// Each own column's id, or name and header name, names one column only.
    fn check_ids(&self, own: &[Own<'_>]) -> Result<(), DeclareError> {
        let mut taken: HashMap<String, usize> = HashMap::new();
        for (place, (col, derived)) in own.iter().enumerate() {
            let called: Vec<&str> = match derived.and_then(|f| f.id.as_deref()) {
                Some(id) => vec![id],
                None => vec![col.called(), &col.name],
            };
            let mut folded: Vec<String> = Vec::new();
            for name in &called {
                let key = casefold(name);
                if !folded.contains(&key) {
                    folded.push(key);
                }
            }
            for name in folded {
                if let Some(other) = taken.get(&name).copied().filter(|o| *o != place) {
                    let culprit = derived.or_else(|| own.get(other).and_then(|o| o.1));
                    let which = match culprit {
                        Some(field) => field.path.clone(),
                        None => self
                            .field_of(col)
                            .map_or_else(|| format!("{}.fields", self.spec.path), |f| f.path.clone()),
                    };
                    return Err(refused(
                        "id_taken",
                        &format!("{which}.id"),
                        format!(
                            "{} is another column's name or header: a column is found by either, so each names one column",
                            repr_str(called.first().copied().unwrap_or_default())
                        ),
                        Vec::new(),
                    ));
                }
                taken.insert(name, place);
            }
        }
        Ok(())
    }

    /// The key column: the one declared, else a key-value table's field column.
    fn key<'c>(&self, own: &[Own<'_>], cols: &'c [Col]) -> Result<Option<&'c Col>, DeclareError> {
        let spec = self.spec;
        let Some(key) = spec.key.as_deref() else {
            return Ok(cols.first().filter(|_| spec.kind == TableType::KeyValue));
        };
        let wanted = casefold(key);
        let at = format!("{}.key", spec.path);
        if own
            .iter()
            .any(|(_, f)| f.and_then(|f| f.id.as_deref()).is_some_and(|id| casefold(id) == wanted))
        {
            return Err(refused(
                "derived_key",
                &at,
                format!(
                    "{} is a field derived from another: an address by key names the key as its cell holds it; name the column it reads",
                    repr_str(key)
                ),
                Vec::new(),
            ));
        }
        match cols.iter().find(|c| c.is(&wanted)) {
            Some(found) if !found.hidden => Ok(Some(found)),
            Some(_) => Err(refused(
                "hidden_key",
                &at,
                "the key column is hidden from the model; keys are in addresses",
                Vec::new(),
            )),
            None => {
                let shown: Vec<&str> = cols.iter().filter(|c| !c.hidden).map(Col::called).collect();
                Err(refused(
                    "unknown_column",
                    &at,
                    format!("no column {}", repr_str(key)),
                    crate::address::nearest(key, &shown),
                ))
            }
        }
    }
}

/// The sheet column of a cell's address (`'Area 1'!E3`), `None` for another form.
fn column_of(address: &str) -> Option<u32> {
    let cell = address.rsplit_once('!').map_or(address, |(_, c)| c);
    let letters = cell
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches('$');
    if letters.is_empty() || !letters.chars().all(char::is_alphabetic) {
        return None;
    }
    column_index(letters).ok()
}

/// The merged areas of one column that start in `region`'s data rows and run down, each cut
/// at its last data row, in the region's own cells (a [`Span`]'s rows and columns: one area
/// for each of its columns that reads the merged column; none for a hidden one): what its
/// reading fills, as a detected region's.
fn merged_fills(region: &Region, reader: &mut Reader<'_>, workbook: &Workbook) -> Result<Vec<Area>, DeclareError> {
    let downward = |merges: &[Area], (top, bottom): (u32, u32), (left, right): (u32, u32)| -> Vec<Area> {
        merges
            .iter()
            .filter(|m| {
                m.first.column == m.last.column
                    && (left..=right).contains(&m.first.column)
                    && (top..bottom).contains(&m.first.row)
                    && m.first.row < m.last.row
            })
            .map(|m| Area {
                first: m.first,
                last: Cell {
                    row: m.last.row.min(bottom),
                    column: m.last.column,
                },
            })
            .collect()
    };
    let mut fills = Vec::new();
    match &region.span {
        None => {
            let Some(data) = region.data() else { return Ok(fills) };
            if let Some(entry) = workbook.sheets().iter().find(|s| s.name == region.sheet) {
                let merges = &reader.sheet(entry)?.merges;
                let rows = (data.first.row, data.last.row);
                fills = downward(merges, rows, (data.first.column, data.last.column));
            }
        }
        Some(span) => {
            let mut offset = span.header_rows;
            for part in &span.parts {
                let entry = workbook.sheets().iter().find(|s| s.name == part.sheet);
                if let (Some(entry), true) = (entry, part.rows() > 0) {
                    let merges = &reader.sheet(entry)?.merges;
                    for merge in downward(merges, (part.first, part.last), (span.left, span.right)) {
                        let own_row = |row: u32| offset + row - part.first + 1;
                        let reading = span
                            .columns
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| **c == merge.first.column);
                        for (index, _) in reading {
                            let column = u32::try_from(index + 1).unwrap_or(u32::MAX);
                            fills.push(Area {
                                first: Cell {
                                    row: own_row(merge.first.row),
                                    column,
                                },
                                last: Cell {
                                    row: own_row(merge.last.row),
                                    column,
                                },
                            });
                        }
                    }
                }
                offset += part.rows();
            }
        }
    }
    Ok(fills)
}

/// Every data row has a key no other row has: refused otherwise, naming the cells.
fn check_keys(region: &Region, path: &str, reader: &mut Reader<'_>, workbook: &Workbook) -> Result<(), DeclareError> {
    let Some(key) = region.key.as_deref() else {
        return Ok(());
    };
    let offset = region
        .column_index(key)
        .map_err(|e| DeclareError::Unreadable(e.message))?;
    let own_column = region.area.first.column + u32::try_from(offset).unwrap_or(0);
    let top = region.area.first.row + region.header_rows;
    let rows = u32::try_from(region.rows()).unwrap_or(0);
    let places = key_places(region, offset, own_column, top, rows);
    let keys = read_keys(&places, reader, workbook)?;
    let cell = |position: usize| -> String {
        let row = top + u32::try_from(position - 1).unwrap_or(0);
        region.located(Area {
            first: Cell {
                row,
                column: own_column,
            },
            last: Cell {
                row,
                column: own_column,
            },
        })
    };
    let missing: Vec<usize> = keys
        .iter()
        .enumerate()
        .filter(|(_, k)| k.is_none())
        .map(|(i, _)| i + 1)
        .collect();
    if let Some(first) = missing.first() {
        return Err(refused(
            "no_key",
            &format!("{path}.key"),
            format!(
                "{} rows have no key in column {} (blank, or not text or a whole number), the first at {}",
                missing.len(),
                repr_str(key),
                cell(*first)
            ),
            missing.iter().take(50).map(|p| cell(*p)).collect(),
        ));
    }
    let duplicates = duplicates(&keys);
    if let Some(rows) = duplicates.first() {
        let (one, two) = (rows.first().copied().unwrap_or(1), rows.get(1).copied().unwrap_or(1));
        let count = duplicates.len();
        let (which, are) = if count == 1 {
            ("a key".to_owned(), "is")
        } else {
            (format!("{count} keys"), "are")
        };
        return Err(refused(
            "duplicate_key",
            &format!("{path}.key"),
            format!(
                "{which} of column {} {are} on more than one row: {} and {} hold the same",
                repr_str(key),
                cell(one),
                cell(two)
            ),
            rows.iter().take(50).map(|p| cell(*p)).collect(),
        ));
    }
    Ok(())
}

/// Each data row's cell of the key column, in row order: its sheet, row and column. A span's
/// rows run across its parts, each part on its own sheet.
fn key_places(region: &Region, offset: usize, own_column: u32, top: u32, rows: u32) -> Vec<(String, u32, u32)> {
    let mut places: Vec<(String, u32, u32)> = Vec::new();
    match &region.span {
        None => places.extend((0..rows).map(|n| (region.sheet.clone(), top + n, own_column))),
        Some(span) => {
            let column = span.columns.get(offset).copied().unwrap_or(own_column);
            for run in span.runs(top, top + rows.saturating_sub(1)) {
                let Some(part) = span.parts.get(run.part) else { continue };
                let sheet = &part.sheet;
                places.extend((run.top..=run.bottom).map(|r| (sheet.clone(), r, column)));
            }
        }
    }
    places
}

/// The key each place holds, `None` where the cell is no key (blank, or not text or a whole
/// number) or its sheet is gone.
fn read_keys(
    places: &[(String, u32, u32)],
    reader: &mut Reader<'_>,
    workbook: &Workbook,
) -> Result<Vec<Option<String>>, DeclareError> {
    let mut keys: Vec<Option<String>> = Vec::with_capacity(places.len());
    for (sheet, row, column) in places {
        let entry = workbook.sheets().iter().find(|s| s.name == *sheet);
        let key = match entry {
            Some(entry) => key_text(reader.sheet(entry)?.cell(*row, *column)),
            None => None,
        };
        keys.push(key);
    }
    Ok(keys)
}

/// The keys two rows or more share, each with its rows by position, in the order 0.1 met
/// them: a key's second row first.
fn duplicates(keys: &[Option<String>]) -> Vec<Vec<usize>> {
    let mut first: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<(&str, Vec<usize>)> = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let Some(key) = key.as_deref() else { continue };
        let position = index + 1;
        match first.get(key) {
            None => {
                first.insert(key, position);
            }
            Some(at) => match out.iter_mut().find(|(k, _)| *k == key) {
                Some((_, rows)) => rows.push(position),
                None => out.push((key, vec![*at, position])),
            },
        }
    }
    out.into_iter().map(|(_, rows)| rows).collect()
}
