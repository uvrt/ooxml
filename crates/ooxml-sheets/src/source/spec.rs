//! Owns: a region declared over a range for one use, never kept ([`Regions::region_of_spec`]):
//! xlsx-agent 0.1.43's `Regions.declare(..., keep=False)`, the region spec a schema gives
//! (`xlsx_validate_data`'s `range`, `name`, `header_rows`, `headers`). Its header names are
//! the header row's texts (a blank or repeated one named by its column's letter, flagged),
//! the names given, or, with no header row, the columns' letters.
//!
//! Must not: keep the region in the version's regions, or name a cell's content in a refusal.

use super::detect::{header_text, lettered, Detecting};
use super::regions::{meet, named};
use super::{Region, RegionKind, Regions, SourceCache, SourceError};
use crate::address::{is_address_name, is_name, RangeAddress};
use crate::book::SheetEntry;
use crate::cells::ReadSettings;
use crate::declare::header_names;
use crate::{Area, Workbook};
use ooxml_base::pystr::casefold;
use std::collections::HashSet;

/// A region declared for one use: its name, its range, how many header rows it has and the
/// names of its columns, when given.
#[derive(Debug, Clone, Copy)]
pub struct RegionSpec<'a> {
    /// What it is called (`t:<name>`).
    pub name: &'a str,
    /// The cells it covers, header rows included.
    pub range: &'a RangeAddress,
    /// How many of its rows are header rows.
    pub header_rows: u32,
    /// One name per column; required with two or more header rows.
    pub headers: Option<&'a [String]>,
}

impl Regions {
    /// The region `spec` declares on `workbook` (this version's regions; its cells read with
    /// `settings`, what a pass found of a sheet kept in `cache`), made and not kept.
    ///
    /// # Errors
    /// 0.1's `RegionError`s, by code: a name that is not one (`bad_name`) or that a table or
    /// workbook-wide defined name has (`name_taken`), a range that holds no cells
    /// (`no_header`) or a column a declared table hides (`declared`), header rows past the
    /// range or header names that do not name each column once (`bad_headers`), two or more
    /// header rows without names (`headers_required`); no sheet so named, or one that holds
    /// no cells; the workbook's parts unreadable.
    pub fn region_of_spec(
        &self,
        workbook: &Workbook,
        cache: &SourceCache,
        settings: &ReadSettings,
        spec: RegionSpec<'_>,
    ) -> Result<Region, SourceError> {
        if !is_name(spec.name) {
            return Err(SourceError::region(
                "bad_name",
                "a region's name is a name as ECMA-376 defines one: a letter, _ or \\ first, then letters, digits, _ and .; not TRUE, FALSE or a cell reference; at most 255 characters".to_owned(),
                vec!["Returns".to_owned(), "Stock_2026".to_owned()],
            ));
        }
        self.name_free(workbook, spec.name)?;
        let written = spec.range.to_string();
        let sheet = self.cell_sheet(workbook, spec.range.sheet())?;
        let used = cache.facts(workbook, sheet, settings)?.used;
        let Some(area) = spec.range.clipped(used) else {
            return Err(SourceError::region(
                "no_header",
                format!("{written} holds no cells"),
                Vec::new(),
            ));
        };
        if self.withheld(&sheet.name).into_iter().any(|hidden| meet(area, hidden)) {
            return Err(SourceError::region(
                "declared",
                format!("{written} holds cells of a column hidden from the model by a declared table"),
                Vec::new(),
            ));
        }
        let height = area.last.row - area.first.row + 1;
        if spec.header_rows > height {
            return Err(bad_headers(format!(
                "header_rows is {} for a region {height} rows high",
                spec.header_rows
            )));
        }
        let mut flags = Vec::new();
        let columns = self.columns_of((workbook, cache, settings), sheet, area, spec, &mut flags)?;
        let mut region = Region::new(
            RegionKind::Declared,
            spec.name.to_owned(),
            (sheet.name.clone(), sheet.id),
            area,
            columns,
        );
        region.header_rows = spec.header_rows;
        region.flags = flags;
        Ok(region)
    }

    /// The names of the columns of a region over `area` of `sheet`: the names `spec` gives,
    /// its header row's texts, or its columns' letters.
    fn columns_of(
        &self,
        (workbook, cache, settings): (&Workbook, &SourceCache, &ReadSettings),
        sheet: &SheetEntry,
        area: Area,
        spec: RegionSpec<'_>,
        flags: &mut Vec<(String, String)>,
    ) -> Result<Vec<String>, SourceError> {
        let width = area.last.column - area.first.column + 1;
        Ok(match spec.headers {
        Some(headers) => {
            if headers.len() != usize::try_from(width).unwrap_or(0) || headers.iter().any(String::is_empty) {
                return Err(bad_headers(format!(
                    "headers names each of the region's {width} columns with a non-empty string"
                )));
            }
            let folded: HashSet<String> = headers.iter().map(|h| casefold(h)).collect();
            if folded.len() != headers.len() {
                return Err(bad_headers("headers are unique, case aside".to_owned()));
            }
            headers.to_vec()
        }
        None if spec.header_rows > 1 => {
            return Err(SourceError::region(
                "headers_required",
                format!(
                    "a region with {} header rows is declared with its header names (headers=[...]): a multi-row header is never read as names",
                    spec.header_rows
                ),
                Vec::new(),
            ))
        }
        None if spec.header_rows == 1 => {
            let detecting = Detecting {
                workbook,
                regions: self,
                cache,
                settings,
            };
            let cells = detecting.cells(sheet)?;
            let row = area.first.row;
            let texts: Vec<String> = (area.first.column..=area.last.column)
                .map(|column| header_text(&cells, row, column))
                .collect();
            header_names(&texts, row, area.first.column, flags, &sheet.written())
        }
        None => (area.first.column..=area.last.column).map(lettered).collect(),
    })
    }

    /// `name` is no Excel table's and no workbook-wide defined name's (`name_taken`).
    fn name_free(&self, workbook: &Workbook, name: &str) -> Result<(), SourceError> {
        let folded = casefold(name);
        let mut taken: Vec<String> = self
            .excel_tables()
            .filter(|t| casefold(&t.name) == folded)
            .map(|t| named(&t.name, None))
            .collect();
        taken.extend(
            self.names(workbook)?
                .iter()
                .filter(|n| n.scope.is_none() && is_address_name(&n.name) && casefold(&n.name) == folded)
                .map(|n| named(&n.name, None)),
        );
        match taken.first() {
            Some(first) => Err(SourceError::region(
                "name_taken",
                format!("{first} is already a table or defined name; a region takes a name of its own"),
                Vec::new(),
            )),
            None => Ok(()),
        }
    }
}

fn bad_headers(message: String) -> SourceError {
    SourceError::region("bad_headers", message, Vec::new())
}
