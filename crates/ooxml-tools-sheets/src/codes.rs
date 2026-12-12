//! Owns: the workbook tools' refusal codes (round 63, R3.10): every `details.code` a tool's
//! error carries, the error code it comes under (`refused`, `invalid_arguments`,
//! `not_found`, `ambiguous`, `limit`) and what it means -- one stable, documented list per
//! tool ([`TOOLS`]), codes several tools share listed once in a group ([`GROUPS`]); a tool's
//! own line shadows a group's. The edit refusals' messages are these meanings ([`meaning`],
//! [`any_meaning`]). Each tool's handler is checked
//! against its list in a debug build ([`check`], from `register`): a code given without a
//! line here fails the test that meets it. [`markdown`] is the list as xlsx-agent's
//! SUPPORTED.md gives it (a golden test keeps the two the same).
//!
//! Must not: list a code no tool gives, or change a code once listed (applications branch
//! on them).

use ooxml_tools::ToolError;
use serde_json::Value;
use std::fmt::Write as _;

/// One `details.code`: the error codes it comes under, and what it means.
#[derive(Debug, Clone, Copy)]
pub struct Code {
    /// The code.
    pub code: &'static str,
    /// The error codes it comes under, the usual first.
    pub under: &'static [&'static str],
    /// What it means.
    pub means: &'static str,
}

/// Codes several tools give, listed once.
#[derive(Debug)]
pub struct Group {
    /// Its name, as a tool names it.
    pub name: &'static str,
    /// Which refusals they are.
    pub about: &'static str,
    /// Its codes.
    pub codes: &'static [Code],
}

/// One tool's list: the groups it gives, and its own codes.
#[derive(Debug)]
pub struct ToolCodes {
    /// The tool.
    pub tool: &'static str,
    /// The groups whose codes it gives.
    pub groups: &'static [&'static str],
    /// Its own codes.
    pub codes: &'static [Code],
}

const R: &[&str] = &["refused"];
const I: &[&str] = &["invalid_arguments"];
const N: &[&str] = &["not_found"];
const A: &[&str] = &["ambiguous"];
const L: &[&str] = &["limit"];

const fn c(code: &'static str, under: &'static [&'static str], means: &'static str) -> Code {
    Code { code, under, means }
}

/// The codes several tools share.
pub const GROUPS: &[Group] = &[
    Group {
        name: "target",
        about: "a target (a range, a table, a name, a region) the workbook does not give as asked",
        codes: &[
            c(
                "ambiguous_name",
                A,
                "a name that several tables, regions or sheet-scoped names hold",
            ),
            c("duplicate_key", A, "two rows share the key asked for"),
            c("scoped_name", N, "a name that exists only on another sheet's scope"),
            c("position_out_of_range", N, "a row position past the table's last row"),
            c("no_header", N, "nothing at the header cell a region is detected at"),
            c(
                "not_rows",
                I,
                "an address that names no rows (a whole column, a single value)",
            ),
            c("no_key_set", I, "a row by key where the table has no key column set"),
            c("bad_name", I, "not a name as ECMA-376 defines one"),
            c("headers_required", I, "a region that needs its headers given"),
            c("bad_headers", I, "headers that do not fit the region's columns"),
            c("no_key_column", R, "the table has no one key column: give key"),
            c("not_a_range", R, "a defined name that is not a range of cells"),
            c(
                "declared",
                R,
                "cells that lie in a declared table: address them through it",
            ),
            c("name_taken", R, "a name that is already a table or defined name"),
            c("header_unclear", R, "a block whose header row is not clear"),
            c("too_many_cells", L, "more cells than one read takes"),
            c(
                "stale_saved_values",
                R,
                "saved values Excel would not keep: open and save the workbook in Excel",
            ),
        ],
    },
    Group {
        name: "write",
        about: "a write the sheet, the workbook or the host's policy does not take",
        codes: &[
            c("not_a_worksheet", R, "the sheet holds no cells to write"),
            c(
                "protected",
                R,
                "the sheet is protected: its locked cells, and what its protection does not allow, are not changed",
            ),
            c(
                "not_writable",
                R,
                "the host's write policy does not let this cell be written",
            ),
            c(
                "formulas_not_allowed",
                R,
                "the host's write policy writes no formula here",
            ),
            c(
                "bad_policy",
                R,
                "the host's write policy names what the workbook does not have",
            ),
            c(
                "strict",
                R,
                "a strict (purl.oclc.org) workbook is not edited until Excel's behaviour on one is measured",
            ),
            c("withheld", R, "cells a declared table hides from the model"),
        ],
    },
    Group {
        name: "values",
        about: "a value a cell is not written with",
        codes: &[
            c("bad_address", R, "not a cell address with its sheet, as Stock!D10"),
            c("duplicate_cell", R, "a cell is named twice in one call"),
            c("bad_value", R, "not a value a cell is written with"),
            c("bad_number", R, "not a number a cell holds exactly"),
            c(
                "text_too_long",
                R,
                "text longer than a cell holds (32,767 characters); it is never cut",
            ),
            c("bad_formula", R, "not a formula that can be written"),
            c("bad_date", R, "not a date that can be written"),
            c("date_time", R, "a duration or a time zone, which a cell does not hold"),
            c(
                "date_format",
                R,
                "the cell's number format does not show the date or time",
            ),
            c(
                "merged_cell",
                R,
                "the cell is inside a merged area and not its first cell",
            ),
            c(
                "table_header",
                R,
                "the cell is a table's header, whose text is its column's name",
            ),
        ],
    },
];

/// Each workbook tool's codes, in the order the tools are offered.
pub const TOOLS: &[ToolCodes] = &[
    ToolCodes {
        tool: "describe",
        groups: &[],
        codes: &[],
    },
    ToolCodes {
        tool: "find_text",
        groups: &[],
        codes: &[],
    },
    ToolCodes {
        tool: "save_document",
        groups: &[],
        codes: &[
            c(
                "vba_project",
                R,
                "the workbook holds a VBA project, which the kind asked for cannot carry: save it as .xlsm or .xltm",
            ),
            c("readback", R, "the file saved did not read back as written"),
        ],
    },
    ToolCodes {
        tool: "xlsx_read",
        groups: &["target"],
        codes: &[],
    },
    ToolCodes {
        tool: "xlsx_profile",
        groups: &["target"],
        codes: &[],
    },
    ToolCodes {
        tool: "xlsx_query",
        groups: &["target"],
        codes: &[
            c(
                "bad_filter",
                I,
                "a filter that cannot be read: its column, test or value",
            ),
            c(
                "wrong_type",
                R,
                "a test the column's type does not take, or a value of another type",
            ),
        ],
    },
    ToolCodes {
        tool: "xlsx_derive",
        groups: &["target"],
        codes: &[
            c(
                "bad_source",
                I,
                "a source that is not a table, region or dataset to derive from",
            ),
            c(
                "bad_filter",
                I,
                "a filter that cannot be read: its column, test or value",
            ),
            c("wrong_type", R, "a test or measure the column's type does not take"),
            c("bad_group", I, "a group by a column the source does not have"),
            c(
                "bad_measure",
                I,
                "a measure that cannot be read: its function or column",
            ),
            c("bad_join", I, "a join that cannot be made: its table or columns"),
            c("bad_bins", I, "bins that cannot be made: their column or edges"),
            c("bad_fill", I, "a fill that cannot be made"),
            c("bad_pivot", I, "a pivot that cannot be made: its columns or values"),
            c("bad_round", I, "a rounding that cannot be applied"),
            c("bad_sort", I, "a sort by what the result does not have"),
            c("bad_split", I, "a split that cannot be made"),
            c("duplicate_name", I, "two output columns of one name"),
            c("too_many_cells", L, "more cells than one derive gives"),
            c("too_many_columns", L, "more columns than one derive gives"),
            c("too_many_groups", L, "more groups than one derive gives"),
            c("too_many_rows", L, "more rows than one derive gives"),
            c("too_many_sources", L, "more sources than one derive reads"),
            c("too_many_values", L, "more distinct values than one derive gives"),
        ],
    },
    ToolCodes {
        tool: "xlsx_compare",
        groups: &["target"],
        codes: &[],
    },
    ToolCodes {
        tool: "xlsx_validate_data",
        groups: &["target"],
        codes: &[c("bad_schema", I, "a schema that cannot be read: its path says where")],
    },
    ToolCodes {
        tool: "xlsx_set_cells",
        groups: &["write", "values", "target"],
        codes: &[
            c(
                "formula_cell",
                R,
                "the cell holds a formula: pass replace_formulas to write over it",
            ),
            c(
                "array_formula",
                R,
                "the cell is part of an array formula or a data table, written as a whole in Excel",
            ),
            c(
                "shared_formula",
                R,
                "the cell holds a shared formula whose references cannot be moved safely to the group's other cells",
            ),
            c("not_expected", R, "the cell does not hold what the call expected"),
            c("revision", R, "the workbook is not at the version the call expected"),
            c(
                "threaded_comment",
                R,
                "the cell holds a threaded comment, which a note is not written over",
            ),
            c("not_measured", R, "what the workbook holds there is not read here"),
            c(
                "capacity_row",
                R,
                "the cell is in a table's free capacity, where a row is started by key",
            ),
            c(
                "positional",
                R,
                "a table's row is written by its key, never by its place",
            ),
            c("missing_key", R, "no row has that key"),
            c("no_capacity", R, "the table has no capacity for new rows"),
            c("capacity_full", R, "the table's capacity for new rows is used up"),
            c(
                "formula_key",
                R,
                "the table's key column holds formulas: keys are values the application supplies",
            ),
            c("not_capacity", R, "the row allocated is outside the table's capacity"),
            c(
                "data_row",
                R,
                "the row allocated is already one of the table's data rows",
            ),
            c("not_free", R, "the row allocated is not empty"),
            c("allocated_twice", R, "a row or a key is allocated twice"),
            c("existing_key", R, "a row already has the key allocated a new row"),
            c(
                "capacity_gap",
                R,
                "the rows allocated leave a blank row below the table's data rows",
            ),
            c(
                "derived_column",
                R,
                "the column is read from another column's cells by the table's own rules: write that column",
            ),
            c(
                "no_key_column",
                R,
                "the table has no key column declared to write by key",
            ),
            c("duplicate_key", R, "two rows share that key"),
        ],
    },
    ToolCodes {
        tool: "xlsx_write_table",
        groups: &["write", "values", "target"],
        codes: &[
            c(
                "not_empty",
                R,
                "the cell holds a value or a formula, which a block is not written over unless asked",
            ),
            c(
                "table_overlap",
                R,
                "a table or an AutoFilter is there, which a block is never written over",
            ),
            c("bad_table_name", R, "not a name Excel gives a table"),
            c("bad_table_style", R, "not a table style the workbook has"),
            c(
                "totals_referenced",
                R,
                "something refers to the table's totals row by address, and the row would move down from under it",
            ),
        ],
    },
    ToolCodes {
        tool: "xlsx_manage_sheets",
        groups: &["write"],
        codes: &[
            c("already_protected", R, "the sheet is protected already"),
            c(
                "password_needed",
                R,
                "the sheet's protection has a password: give it as password, or unprotect with force",
            ),
            c(
                "wrong_password",
                R,
                "the password does not open the sheet's protection: give its password, or force",
            ),
            c(
                "unchecked_password",
                R,
                "the sheet's password is hashed in a way not checked here: unprotect it with force",
            ),
            c("no_sheet", R, "the workbook has no such sheet"),
            c("bad_sheet_name", R, "not a name Excel gives a sheet"),
            c(
                "sheet_exists",
                R,
                "another sheet has that name, as Excel compares names",
            ),
            c("bad_index", R, "not a place among the sheets"),
            c("bad_state", R, "not a sheet's state"),
            c("structure_locked", R, "the workbook's structure is protected"),
            c("referred", R, "something refers to what the change would remove"),
            c("last_sheet", R, "the workbook's last sheet"),
            c("last_visible", R, "the workbook's last visible sheet"),
            c("not_measured", R, "what the workbook holds there is not read here"),
        ],
    },
    ToolCodes {
        tool: "xlsx_rows_columns",
        groups: &["write"],
        codes: &[
            c("not_measured", R, "what the workbook holds there is not read here"),
            c(
                "move_into_itself",
                R,
                "rows or columns moved to a place inside themselves",
            ),
            c("array_split", R, "the change would split an array formula's block"),
            c("merge_split", R, "the change would split a merged area"),
            c("table_split", R, "the change would split a table"),
            c(
                "table_header_row",
                R,
                "a table's header row deleted alone, which Excel does not do",
            ),
            c(
                "off_grid",
                R,
                "the change would push cells past the sheet's last row or column",
            ),
            c(
                "not_rewritten",
                R,
                "a reference the change would move is not rewritten here",
            ),
        ],
    },
    ToolCodes {
        tool: "xlsx_format",
        groups: &["write"],
        codes: &[
            c("bad_format", R, "not a formatting option or value that can be written"),
            c(
                "bad_target",
                R,
                "not cells, columns, rows or a sheet that can be formatted",
            ),
            c("no_cell_style", R, "the workbook has no cell style of that name"),
            c("too_many_cells", R, "more cells than one formatting call takes"),
            c(
                "unmeasured_font",
                R,
                "a cell's font has no measured widths to fit a column to",
            ),
            c("filter_range", R, "not a header row an AutoFilter can be set on"),
            c("filter_table", R, "the range meets a table, whose filter is its own"),
            c("filter_column", R, "the AutoFilter has no such column"),
            c("bad_filter", R, "not criteria an AutoFilter takes"),
            c(
                "filter_unmeasured",
                R,
                "a filtered column holds cells whose shown text is not measured",
            ),
            c(
                "filter_formulas",
                R,
                "a filtered column holds formulas whose saved values may be stale",
            ),
            c(
                "array_formula",
                R,
                "the cell is part of an array formula or a data table, written as a whole in Excel",
            ),
            c(
                "merged_cell",
                R,
                "the cell is inside a merged area and not its first cell",
            ),
            c(
                "shared_formula",
                R,
                "the cell holds a shared formula whose references cannot be moved safely to the group's other cells",
            ),
            c(
                "table_overlap",
                R,
                "a table or an AutoFilter is there, which a block is never written over",
            ),
            c("not_measured", R, "what the workbook holds there is not read here"),
        ],
    },
    ToolCodes {
        tool: "set_properties",
        groups: &["write"],
        codes: &[
            c(
                "no_pivot",
                &["refused", "not_found"],
                "the workbook has no such PivotTable",
            ),
            c("pivot_part", R, "a PivotTable cache is not written as Excel writes one"),
        ],
    },
    ToolCodes {
        tool: "xlsx_trace",
        groups: &["target"],
        codes: &[],
    },
    ToolCodes {
        tool: "xlsx_record_values",
        groups: &["write", "target"],
        codes: &[
            c("bad_table", I, "not a table whose values are recorded"),
            c("bad_column", I, "a column the table does not have"),
            c("bad_item", I, "a value that cannot be recorded"),
            c("unknown_key", N, "no row has that key"),
            c("key_twice", I, "a key given twice"),
            c("key_shared", R, "a key several rows share"),
            c(
                "not_number",
                I,
                "a value that is not a number where a number is recorded",
            ),
            c("empty_value", I, "a value with nothing in it"),
            c("already_recorded", R, "the value is recorded already"),
            c("empty_source", R, "the source has no values to record"),
            c(
                "add_mismatch",
                R,
                "add given where the cell does not hold a number to add to",
            ),
            c("add_stale", R, "add given on a value saved stale"),
        ],
    },
];

/// The tool's codes (its own, then its groups'), or `None` for a tool not listed.
fn codes_of(tool: &str) -> Option<impl Iterator<Item = &'static Code>> {
    let listed = TOOLS.iter().find(|t| t.tool == tool)?;
    let groups = listed
        .groups
        .iter()
        .filter_map(|name| GROUPS.iter().find(|g| g.name == *name))
        .flat_map(|g| g.codes.iter());
    Some(listed.codes.iter().chain(groups))
}

/// What `code` means as `tool` gives it: its own line first (a tool's own line shadows a
/// group's), then its groups'.
#[must_use]
pub fn meaning(tool: &str, code: &str) -> Option<&'static str> {
    codes_of(tool)?.find(|c| c.code == code).map(|c| c.means)
}

/// What `code` means as the first tool listing it gives it, else its group: an edit
/// refusal's message where the tool is not at hand.
#[must_use]
pub fn any_meaning(code: &str) -> Option<&'static str> {
    TOOLS
        .iter()
        .flat_map(|t| t.codes.iter())
        .chain(GROUPS.iter().flat_map(|g| g.codes.iter()))
        .find(|c| c.code == code)
        .map(|c| c.means)
}

/// In a debug build, `error` (`tool`'s) checked against the tool's list: a `details.code`
/// the list lacks, or under an error code it does not name, is a defect (a panic, which the
/// host answers `internal`).
pub(crate) fn check(tool: &str, error: &ToolError) {
    if !cfg!(debug_assertions) {
        return;
    }
    let Some(code) = error.details().get("code").and_then(Value::as_str) else {
        return;
    };
    let under = error.code().as_str();
    let listed = codes_of(tool).is_some_and(|mut codes| codes.any(|c| c.code == code && c.under.contains(&under)));
    assert!(
        listed,
        "{tool} refused with details.code {code:?} under {under:?}, which crates/ooxml-tools-sheets/src/codes.rs does not list for it"
    );
}

/// The lists as xlsx-agent's SUPPORTED.md gives them: each group, then each tool's own
/// codes and the groups it gives.
#[must_use]
pub fn markdown() -> String {
    let mut out = String::new();
    let row = |out: &mut String, code: &Code| {
        let _ = writeln!(out, "| `{}` | {} | {} |", code.code, code.under.join(", "), code.means);
    };
    for group in GROUPS {
        let _ = writeln!(out, "### Group `{}`: {}\n", group.name, group.about);
        out.push_str("| `details.code` | under | means |\n|---|---|---|\n");
        for code in group.codes {
            row(&mut out, code);
        }
        out.push('\n');
    }
    for tool in TOOLS {
        let _ = write!(out, "### `{}`\n\n", tool.tool);
        if !tool.groups.is_empty() {
            let names: Vec<String> = tool.groups.iter().map(|g| format!("`{g}`")).collect();
            let _ = writeln!(out, "Groups: {}.\n", names.join(", "));
        }
        if tool.codes.is_empty() {
            if tool.groups.is_empty() {
                out.push_str("No `details.code` of its own.\n\n");
            }
            continue;
        }
        out.push_str("| `details.code` | under | means |\n|---|---|---|\n");
        for code in tool.codes {
            row(&mut out, code);
        }
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::{markdown, GROUPS, TOOLS};
    use std::collections::HashSet;

    /// Where SUPPORTED.md's list starts and ends.
    const BEGIN: &str =
        "<!-- refusal codes: generated by crates/ooxml-tools-sheets/src/codes.rs; UPDATE_GOLDEN=1 rewrites -->\n";
    const END: &str = "<!-- end of refusal codes -->";

    #[test]
    fn every_registered_tool_has_a_list_and_no_code_is_listed_twice() {
        let mut names = Vec::new();
        crate::register(&mut Names(&mut names));
        let listed: Vec<&str> = TOOLS.iter().map(|t| t.tool).collect();
        assert_eq!(names, listed, "codes.rs lists the tools in register.rs's order");
        let mut shared = HashSet::new();
        for group in GROUPS {
            for code in group.codes {
                assert!(shared.insert(code.code), "{} in two groups", code.code);
            }
        }
        for tool in TOOLS {
            let mut own = HashSet::new();
            for code in tool.codes {
                assert!(own.insert(code.code), "{} twice for {}", code.code, tool.tool);
            }
            for group in tool.groups {
                assert!(GROUPS.iter().any(|g| g.name == *group), "no group {group}");
            }
        }
    }

    #[test]
    fn supported_md_gives_the_list() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../python/xlsx-agent/src/xlsx_agent/tools/SUPPORTED.md"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let (Some(begin), Some(end)) = (text.find(BEGIN), text.find(END)) else {
            panic!("SUPPORTED.md has no generated refusal codes block");
        };
        let now = &text[begin + BEGIN.len()..end];
        let wanted = format!("\n{}\n", markdown());
        if now != wanted {
            if std::env::var_os("UPDATE_GOLDEN").is_some() {
                let updated = format!("{}{wanted}{}", &text[..begin + BEGIN.len()], &text[end..]);
                std::fs::write(path, updated).unwrap();
            } else {
                panic!("SUPPORTED.md's refusal codes differ from codes.rs: run with UPDATE_GOLDEN=1");
            }
        }
    }

    /// The names of the tools registered, in order.
    struct Names<'a>(&'a mut Vec<String>);

    impl ooxml_tools::Registrar<crate::Sheets> for Names<'_> {
        fn read<T: ooxml_tools::ToolArgs + Send + Sync + 'static>(&mut self, _: ooxml_tools::ReadFn<crate::Sheets, T>) {
            self.0.push(T::spec().name);
        }
        fn edit<T: ooxml_tools::ToolArgs + Send + Sync + 'static>(&mut self, _: ooxml_tools::EditFn<crate::Sheets, T>) {
            self.0.push(T::spec().name);
        }
        fn tracking<T: ooxml_tools::ToolArgs + Send + Sync + 'static>(
            &mut self,
            _: ooxml_tools::TrackingFn<crate::Sheets, T>,
        ) {
            self.0.push(T::spec().name);
        }
        fn reading_edit<T: ooxml_tools::ToolArgs + ooxml_tools::ReadsWhen + Send + Sync + 'static>(
            &mut self,
            _: ooxml_tools::ReadFn<crate::Sheets, T>,
            _: ooxml_tools::EditFn<crate::Sheets, T>,
        ) {
            self.0.push(T::spec().name);
        }
    }
}
