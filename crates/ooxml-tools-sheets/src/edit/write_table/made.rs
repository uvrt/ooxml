//! Owns: the table `xlsx_write_table` makes over its block (`table`, `name`) as xlsx-agent
//! 0.1.43's `edit/tables.py` `write_table(as_table=...)` makes one: its name (given, or `Table`
//! and the lowest number free) and its style (given, or the workbook's default) checked, and
//! the block refused where Excel makes no table -- a protected sheet (measured by 0.1, Excel for
//! Mac 16.106, 2026-11-09: none made over unlocked cells either) or the sheet's own AutoFilter
//! -- every problem listed with the block's; then the table part made over the block written
//! (ooxml-sheets' [`with_table`]).
//!
//! Must not: name a value in a refusal.

use super::{sheets_error, Problem};
use crate::edit::Head;
use ooxml_base::pyfmt::repr_str;
use ooxml_opc::Package;
use ooxml_sheets::address::{format_range, Span};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::write::{
    default_name, name_problem, sheet_filter, suggest_name, taken_names, with_table, NewTable, TableStyles,
};
use ooxml_sheets::Area;
use ooxml_tools::ToolError;

/// A table asked for: its name and style as the call gave them.
pub(super) struct Asked {
    pub(super) name: Option<String>,
    pub(super) style: Option<String>,
}

/// A table to make, its name and style checked.
pub(super) struct Checked {
    pub(super) name: String,
    pub(super) style: String,
}

impl Asked {
    /// The table's name and style, and what refuses it over `area` of `sheet` (`label` its
    /// address's sheet), in 0.1's order: the name, the style, the sheet's protection, the
    /// sheet's AutoFilter.
    pub(super) fn check(
        &self,
        head: &Head<'_>,
        (sheet, label): (&SheetEntry, &str),
        area: Area,
        problems: &mut Vec<Problem>,
    ) -> Result<Checked, ToolError> {
        let at = format_range(label, Some(area), Span::Cells);
        let taken = taken_names(head.book).map_err(sheets_error)?;
        let name = self.name.clone().unwrap_or_else(|| default_name(&taken));
        if let Some(problem) = name_problem(&name, &taken) {
            let instead = repr_str(&suggest_name(&name, &taken));
            problems.push((
                "bad_table_name",
                at.clone(),
                Some(format!("{problem}; {instead} would do")),
            ));
        }
        let styles = TableStyles::of(head.book).map_err(sheets_error)?;
        let style = styles.style(self.style.as_deref()).unwrap_or_else(|problem| {
            problems.push(("bad_table_style", at.clone(), Some(problem)));
            String::new()
        });
        let facts = head
            .sources
            .facts(head.book, sheet, head.settings)
            .map_err(|e| ToolError::internal(e.message, "tools-sheets:write_table"))?;
        if facts.protected {
            // decision protected-way-out-2026-12-06: 0.1 named wb.unprotect_sheet, which no tool gives
            problems.push((
                "protected",
                at.clone(),
                Some(
                    "a table is not made on a protected sheet: write the block without table, or the workbook's \
                     owner unprotects the sheet first (no tool here removes a sheet's protection)"
                        .into(),
                ),
            ));
        }
        let part = sheet.part.as_deref().unwrap_or_default();
        let filter = sheet_filter(head.package, part).map_err(sheets_error)?;
        if filter.is_some_and(|f| super::meets(f, area)) {
            problems.push((
                "table_overlap",
                at,
                Some("the sheet's AutoFilter covers it: a table brings its own".into()),
            ));
        }
        Ok(Checked { name, style })
    }
}

impl Checked {
    /// `package` with the table made over `area` of `sheet`, its columns `headers`.
    pub(super) fn made(
        &self,
        package: &Package,
        sheet: &SheetEntry,
        area: Area,
        headers: &[String],
    ) -> Result<Package, ToolError> {
        let part = sheet.part.as_deref().unwrap_or_default();
        let table = NewTable {
            name: &self.name,
            area,
            columns: headers,
            style: &self.style,
        };
        Ok(with_table(package, part, &table).map_err(sheets_error)?.0)
    }
}
