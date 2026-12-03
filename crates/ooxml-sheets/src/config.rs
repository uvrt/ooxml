//! The application's configuration of a workbook as typed values, checked for their form by
//! ooxml-tools-sheets' `config` (xlsx-agent 0.1.43's `parse_declarations`) and applied to a
//! workbook here ([`crate::declare`]): a declared table ([`TableSpec`], its fields
//! [`FieldSpec`] and their [`Clean`] rules), sheets withheld from the model
//! ([`HiddenSheets`]), where the workbook may be written ([`WritePolicy`], applied by
//! [`crate::policy`]), and why a configuration is refused ([`ConfigError`]), on its form or
//! against a workbook.
//!
//! Must not: read a configuration's JSON (its form is the tools' to check).

/// Python's `str.isspace` for one character.
#[must_use]
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `str.split()`: the words between runs of white space.
#[must_use]
pub fn words(text: &str) -> Vec<&str> {
    text.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// A configuration refused: `code` says why (`bad_declaration`, `bad_rows`, `bad_policy`...),
/// `path` where (`tables[0].fields[2].header`, `cells[2]`), `message` the whole refusal as
/// 0.1 words it (`declaration tables[0].sheets: ...`), `valid_options` what would do instead.
/// It names paths and what the configuration gave, never a cell's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// Why.
    pub code: String,
    /// Where, in the configuration.
    pub path: String,
    /// The refusal, whole.
    pub message: String,
    /// What would do instead.
    pub valid_options: Vec<String>,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

/// Which cells a field's rules read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanOn {
    /// Text cells (the default).
    Text,
    /// Number cells too, as the text Excel shows them.
    Shown,
}

/// A field's `clean`, checked for its form.
#[derive(Debug, Clone, PartialEq)]
pub struct Clean {
    /// The pattern of what is stripped, as given.
    pub strip: Option<String>,
    /// The pattern of what is kept (its one group), as given.
    pub extract: Option<String>,
    /// The labels a value follows, each once, in order.
    pub after: Vec<String>,
    /// The separator a list is split by.
    pub split: Option<String>,
    /// White space runs collapsed.
    pub collapse_space: bool,
    /// Which cells the rules read.
    pub on: CleanOn,
}

/// What a declared table is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableType {
    /// Rows under a header.
    Rows,
    /// A field column and a value column.
    KeyValue,
}

/// One table's declaration, checked for its form (not yet against a workbook).
#[derive(Debug, Clone, PartialEq)]
pub struct TableSpec {
    /// Where, in the declarations (`tables[0]`).
    pub path: String,
    /// Its name.
    pub name: String,
    /// The sheets it is on: names or globs.
    pub sheets: Vec<String>,
    /// What it is.
    pub kind: TableType,
    /// Its header row (0: none).
    pub header_row: i64,
    /// Its first data row, where given.
    pub first_row: Option<i64>,
    /// Its last data row, where given.
    pub last_row: Option<i64>,
    /// Its first and last columns, from 1, where given.
    pub columns: Option<(u32, u32)>,
    /// Its key column's header or id.
    pub key: Option<String>,
    /// What `describe` says of it.
    pub description: Option<String>,
    /// Its fields.
    pub fields: Vec<FieldSpec>,
    /// Skipped where its sheets are not there.
    pub optional: bool,
    /// The texts its header row is found by (empty: the header is on `header_row`).
    pub header_match: Vec<String>,
    /// The rows the header is looked for in, where given.
    pub header_within: Option<(i64, i64)>,
    /// The most data rows it holds, where given.
    pub capacity: Option<i64>,
}

/// One field of a table, checked for its form.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpec {
    /// Where, in the declarations.
    pub path: String,
    /// Its column's header.
    pub header: Option<String>,
    /// Its column, from 1.
    pub column: Option<u32>,
    /// Its id.
    pub id: Option<String>,
    /// What `describe` says of it.
    pub description: Option<String>,
    /// Withheld from the model.
    pub hidden: bool,
    /// The rules its text is cleaned by.
    pub clean: Option<Clean>,
    /// The field it is derived from (its id or header).
    pub from_field: Option<String>,
}

/// Sheets withheld from the model, checked for their form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenSheets {
    /// Where, in the declarations.
    pub path: String,
    /// The sheets: names or globs.
    pub sheets: Vec<String>,
    /// Skipped where they are not there.
    pub optional: bool,
}

/// Where a workbook may be written (xlsx-agent 0.1.43's `WritePolicy`): cells and ranges with
/// their sheet (canonical), tables' data cells, and whether formulas may be written, and
/// written over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritePolicy {
    /// Cell and range addresses, canonical.
    pub cells: Vec<String>,
    /// Tables.
    pub tables: Vec<TableEntry>,
    /// A formula may be written.
    pub formulas: bool,
    /// A cell holding a formula may be written over.
    pub replace_formulas: bool,
}

/// A table a policy lets be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEntry {
    /// The table, as `t:<name>`.
    pub table: String,
    /// Its columns (`None`: every visible one).
    pub columns: Option<Vec<String>>,
    /// A new row by key may go into its capacity.
    pub new_rows: bool,
}
