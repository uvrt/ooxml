//! Owns: reading an address in any form ([`parse_address`]), and turning any spelling it
//! accepts into the canonical form ([`canonical_address`]), as xlsx-agent 0.1's `_Parser`
//! does: one hand-written pass, no backtracking (an address may be long, as a key can be any
//! cell's text, and is untrusted).
//!
//! What it accepts beyond the canonical form, and normalises: `$` in a cell reference,
//! lowercase columns, a range given corner to corner the other way round, a one-cell range;
//! quotes around a sheet name that needs none, and an unquoted name the formatter would
//! quote but that is unambiguous here; white space around the whole address.
//!
//! A refusal ([`InvalidAddress`]) says what is wrong and at which character (1-based),
//! never the address's text: a key is cell content. It offers what would work instead: a
//! corrected address when there is one, else an example of each form the place takes
//! ([`FORMS`]).
//!
//! Must not: write an address (that is `format`'s), or look into a workbook.

use super::format::{quote_sheet, ANY, DATASET_PREFIX, TABLE_PREFIX};
use super::forms::{
    Address, Column, DatasetAddress, RangeAddress, RefAddress, Row, Selection, SheetRef, Span, TableAddress, TableBase,
    DATASET_ID_RULE, WHOLE_GRID,
};
use super::grid::{Area, Cell, MAX_COLUMN, MAX_ROW};
use super::names::{
    cells, column_number, columns, is_dataset_id, is_ref_name, not_in_name, number, rows, NOT_IN_BARE_SHEET,
    NOT_IN_NAME, REF_PATTERN,
};
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_space;
use std::collections::HashMap;
use thiserror::Error;

/// One example of every form, by kind: what a refusal offers when the address is none of
/// them.
pub const FORMS: [(&str, &str); 18] = [
    ("cell", "Stock!F2"),
    ("range", "Stock!A1:H40"),
    ("columns", "Stock!A:C"),
    ("rows", "Stock!2:5"),
    ("sheet", "Stock!"),
    ("quoted sheet", "'Q3 sales'!B2:B9"),
    ("sheet by id", "#3!F2"),
    ("table", "t:Products"),
    ("sheet-scoped name", "t:Stock!Prices"),
    ("detected region", "t:Stock!A1"),
    ("column", "t:Products[Price]"),
    ("value by key", "t:Products/SKU-0042/Price"),
    ("row by position", "t:Products/#5"),
    ("row range", "t:Products/#9:#16"),
    ("every row", "t:Products/*/Price"),
    ("key set", "t:Products/{SKU-0042,SKU-0043}/Price"),
    ("dataset", "d:by_category"),
    ("ref", "$step1"),
];

const RANGE_FORMS: [&str; 7] = [
    "cell",
    "range",
    "columns",
    "rows",
    "sheet",
    "quoted sheet",
    "sheet by id",
];
const TABLE_FORMS: [&str; 9] = [
    "table",
    "sheet-scoped name",
    "detected region",
    "column",
    "value by key",
    "row by position",
    "row range",
    "every row",
    "key set",
];
const DATASET_FORMS: [&str; 6] = [
    "d:by_category",
    "d:by_category[average]",
    "d:by_category/Hardware/average",
    "d:by_category/#2",
    "d:by_category/#2:#5",
    "d:by_category/*/average",
];

/// The `sheetId` an address may name: an `xsd:unsignedInt`.
pub const MAX_SHEET_ID: u32 = u32::MAX;

/// The example of the form `kind`.
fn form(kind: &str) -> String {
    FORMS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("", |(_, example)| example)
        .to_owned()
}

fn forms(kinds: &[&str]) -> Vec<String> {
    kinds.iter().map(|kind| form(kind)).collect()
}

/// An address refused: none of the forms, or a form with something wrong in it.
///
/// `message` never holds the address's text; `text` is the address as given, `position`
/// the character it is wrong at (1-based, `None` when the address as a whole is wrong), and
/// `valid_options` what would work instead.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct InvalidAddress {
    /// What is wrong, and where.
    pub message: String,
    /// The address as given.
    pub text: String,
    /// The character it is wrong at, from 1.
    pub position: Option<usize>,
    /// A corrected address, else an example of each form the place takes.
    pub valid_options: Vec<String>,
}

type Parsed<T> = Result<T, InvalidAddress>;

/// Read an address in any of the forms.
///
/// # Errors
/// [`InvalidAddress`] with the reason, and what would work, when it is none of them.
pub fn parse_address(text: &str) -> Parsed<Address> {
    Parser::new(text).address()
}

/// Any spelling of an address that parsing accepts, in the canonical form: `stock!$b$4` is
/// `stock!B4`, `'Stock'!B4:A1` is `Stock!A1:B4`, `r1x!a1` is `'r1x'!A1`. `sheets`, the
/// workbook's sheet names, spells a sheet named in the address as the workbook does,
/// matched case aside (Python's `casefold`) as the workbook matches them, the first of
/// several that fold alike; a name not among them is kept as given.
///
/// # Errors
/// [`InvalidAddress`] for text that is not an address.
pub fn canonical_address(text: &str, sheets: Option<&[&str]>) -> Parsed<String> {
    let address = parse_address(text)?;
    let Some(sheets) = sheets else {
        return Ok(address.to_string());
    };
    let mut spelled: HashMap<String, &str> = HashMap::new();
    for name in sheets {
        spelled.entry(casefold(name)).or_insert(name);
    }
    let respell = |sheet: &SheetRef| match sheet {
        SheetRef::Name(name) => SheetRef::Name(
            spelled
                .get(&casefold(name))
                .map_or_else(|| name.clone(), |s| (*s).to_owned()),
        ),
        SheetRef::Id(_) => sheet.clone(),
    };
    let address = match address {
        Address::Range(range) => Address::Range(range.on(respell(&range.sheet))),
        Address::Table(mut table) => {
            match &mut table.base {
                TableBase::Region(region) => *region = region.on(respell(&region.sheet)),
                TableBase::Named { scope: Some(scope), .. } => *scope = respell(scope),
                TableBase::Named { scope: None, .. } => {}
            }
            Address::Table(table)
        }
        other => other,
    };
    Ok(address.to_string())
}

impl RangeAddress {
    /// `text` as a cell, range or whole sheet.
    ///
    /// # Errors
    /// [`InvalidAddress`] for any other form.
    pub fn parse(text: &str) -> Parsed<RangeAddress> {
        match parse_address(text)? {
            Address::Range(range) => Ok(range),
            other => Err(expected(text, &other, &RANGE_FORMS)),
        }
    }
}

impl TableAddress {
    /// `text` as a `t:` address.
    ///
    /// # Errors
    /// [`InvalidAddress`] for any other form.
    pub fn parse(text: &str) -> Parsed<TableAddress> {
        match parse_address(text)? {
            Address::Table(table) => Ok(table),
            other => Err(expected(text, &other, &TABLE_FORMS)),
        }
    }
}

impl DatasetAddress {
    /// `text` as a `d:` address.
    ///
    /// # Errors
    /// [`InvalidAddress`] for any other form.
    pub fn parse(text: &str) -> Parsed<DatasetAddress> {
        match parse_address(text)? {
            Address::Dataset(dataset) => Ok(dataset),
            other => Err(expected(text, &other, &["dataset"])),
        }
    }
}

impl RefAddress {
    /// `text` as a ref.
    ///
    /// # Errors
    /// [`InvalidAddress`] for any other form.
    pub fn parse(text: &str) -> Parsed<RefAddress> {
        match parse_address(text)? {
            Address::Ref(reference) => Ok(reference),
            other => Err(expected(text, &other, &["ref"])),
        }
    }
}

/// `found` where the first of `kinds` was expected.
fn expected(text: &str, found: &Address, kinds: &[&str]) -> InvalidAddress {
    InvalidAddress {
        message: format!(
            "a {} address where {} was expected",
            found.kind(),
            kinds.first().unwrap_or(&"")
        ),
        text: text.to_owned(),
        position: None,
        valid_options: forms(kinds),
    }
}

/// The scan: the address as given, its body (white space around it stripped) as
/// characters, so that every index is a character's, as Python's are.
struct Parser<'t> {
    text: &'t str,
    body: Vec<char>,
    /// Where the body starts in the text, in characters.
    offset: usize,
    /// What a refusal offers when it has no correction: the forms of the place it is in.
    forms: Vec<String>,
}

/// A selection's parts as the scan finds them.
type Found = (Option<Row>, Option<Column>);

impl<'t> Parser<'t> {
    fn new(text: &'t str) -> Parser<'t> {
        let start = text.trim_start_matches(py_space);
        Parser {
            text,
            body: start.trim_end_matches(py_space).chars().collect(),
            offset: text.chars().count() - start.chars().count(),
            forms: FORMS.iter().map(|(_, example)| (*example).to_owned()).collect(),
        }
    }

    fn fail<T>(&self, message: &str, at: Option<usize>, options: Option<Vec<String>>) -> Parsed<T> {
        let position = at.map(|at| self.offset + at + 1);
        let message = match position {
            Some(position) => format!("{message} (at character {position})"),
            None => message.to_owned(),
        };
        Err(InvalidAddress {
            message,
            text: self.text.to_owned(),
            position,
            valid_options: options.unwrap_or_else(|| self.forms.clone()),
        })
    }

    fn fail_at<T>(&self, message: &str, at: usize) -> Parsed<T> {
        self.fail(message, Some(at), None)
    }

    fn len(&self) -> usize {
        self.body.len()
    }

    fn at(&self, index: usize) -> Option<char> {
        self.body.get(index).copied()
    }

    fn starts_with(&self, index: usize, prefix: &str) -> bool {
        (index..).zip(prefix.chars()).all(|(at, c)| self.at(at) == Some(c))
    }

    fn slice(&self, start: usize, end: usize) -> String {
        self.body
            .get(start..end.max(start))
            .unwrap_or_default()
            .iter()
            .collect()
    }

    fn find(&self, c: char, from: usize) -> Option<usize> {
        (from..self.len()).find(|&i| self.at(i) == Some(c))
    }

    // -- dispatch ---------------------------------------------------------------------

    fn address(&mut self) -> Parsed<Address> {
        if self.body.is_empty() {
            return self.fail("an address is empty", None, None);
        }
        if self.starts_with(0, "$") {
            return self.reference().map(Address::Ref);
        }
        if self.starts_with(0, TABLE_PREFIX) {
            return self.table().map(Address::Table);
        }
        if self.starts_with(0, DATASET_PREFIX) {
            return self.dataset().map(Address::Dataset);
        }
        self.sheet_range(0).map(Address::Range)
    }

    // -- sheets and ranges --------------------------------------------------------------

    /// A quoted run from the `'` at `at`: its text (`''` read as `'`) and the index after
    /// its closing quote; `None` without one.
    fn quoted_run(&self, at: usize) -> Option<(String, usize)> {
        let mut out = String::new();
        let mut i = at + 1;
        loop {
            let j = self.find('\'', i)?;
            out.push_str(&self.slice(i, j));
            if self.starts_with(j, "''") {
                out.push('\'');
                i = j + 2;
                continue;
            }
            return Some((out, j + 1));
        }
    }

    /// The sheet starting at `at`, and the index of the `!` after it.
    fn sheet(&self, at: usize) -> Parsed<(SheetRef, usize)> {
        if self.starts_with(at, "'") {
            let Some((name, i)) = self.quoted_run(at) else {
                return self.fail_at("a quoted sheet name has no closing quote", at);
            };
            if i == at + 2 {
                return self.fail_at("a sheet name is never empty", at);
            }
            if !self.starts_with(i, "!") {
                return self.fail_at("a quoted sheet name is followed by ! and a cell or range", i);
            }
            return Ok((SheetRef::Name(name), i));
        }
        let Some(bang) = self.find('!', at) else {
            return self.fail_no_sheet(at);
        };
        let token = self.slice(at, bang);
        if token.is_empty() {
            return self.fail_at("! follows a sheet name", at);
        }
        if let Some(digits) = token.strip_prefix('#') {
            if digits.is_empty()
                || !digits.bytes().all(|b| b.is_ascii_digit())
                || (digits.len() > 1 && digits.starts_with('0'))
            {
                return self.fail_at("a sheet id is # and a whole number, as in #3!F2", at);
            }
            let id = number(digits);
            return match u32::try_from(id) {
                Ok(id) => Ok((SheetRef::Id(id), bang)),
                Err(_) => self.fail_at(&format!("a sheet id is at most {MAX_SHEET_ID}"), at),
            };
        }
        for (k, c) in token.chars().enumerate() {
            if py_space(c) || NOT_IN_BARE_SHEET.contains(&c) || u32::from(c) < 32 {
                // The corrected address, for a plain range only: after a region's cell may
                // come a key, which is cell content.
                let options = (at == 0).then(|| {
                    vec![format!(
                        "{}{}",
                        quote_sheet(&token).unwrap_or_default(),
                        self.slice(bang, self.len())
                    )]
                });
                return self.fail(
                    "a sheet name with spaces or punctuation is quoted: 'Q3 sales'!B2, 'Bob''s'!A1",
                    Some(at + k),
                    options,
                );
            }
        }
        Ok((SheetRef::Name(token), bang))
    }

    fn fail_no_sheet<T>(&self, at: usize) -> Parsed<T> {
        let rest = self.slice(at, self.len());
        if at > 0 {
            return self.fail_at(
                "a detected region names its sheet and its header's first cell: t:Stock!A1 or t:#3!A1",
                at,
            );
        }
        if cells(&rest).is_some() || columns(&rest).is_some() || rows(&rest).is_some() {
            return self.fail(
                "a cell or range names its sheet: Stock!A1, 'Q3 sales'!A1 or #3!A1",
                None,
                Some(forms(&["cell", "quoted sheet", "sheet by id"])),
            );
        }
        if !rest.is_empty() && !rest.chars().any(|c| NOT_IN_NAME.contains(&c) || py_space(c)) && !rest.starts_with('#')
        {
            return self.fail(
                "not an address; a table is written t:Name, a dataset d:name",
                None,
                Some(vec![format!("{TABLE_PREFIX}{rest}"), format!("{DATASET_PREFIX}{rest}")]),
            );
        }
        if is_positions(&rest) {
            return self.fail(
                "a row by position names its table or dataset: t:Name/#4, t:Name/#1:#8, d:name/#4",
                None,
                Some(vec![
                    form("row by position"),
                    form("row range"),
                    format!("{DATASET_PREFIX}by_category/#2"),
                ]),
            );
        }
        self.fail_at(
            "not an address: a cell or range is Sheet!A1, a table t:Name, a dataset d:name, a ref $name",
            at,
        )
    }

    /// The cell, range, columns or rows in `body[at..end]`.
    fn place(&self, at: usize, end: usize) -> Parsed<(Area, Span)> {
        let spec = self.slice(at, end);
        if spec.is_empty() {
            return self.fail_at("a sheet is followed by a cell or range, as in Stock!A1", at);
        }
        if let Some(((letters, digits), last)) = cells(&spec) {
            let first = self.cell(letters, digits, at)?;
            let last = match last {
                Some((letters, digits)) => self.cell(letters, digits, at)?,
                None => first,
            };
            return Ok((Area::spanning(first, last), Span::Cells));
        }
        if let Some((a, b)) = columns(&spec) {
            let (a, b) = (self.column(a, at)?, self.column(b, at)?);
            let area = Area {
                first: Cell {
                    row: 1,
                    column: a.min(b),
                },
                last: Cell {
                    row: MAX_ROW,
                    column: a.max(b),
                },
            };
            return Ok((area, Span::Columns));
        }
        if let Some((a, b)) = rows(&spec) {
            let (a, b) = (self.row(a, at)?, self.row(b, at)?);
            let area = Area {
                first: Cell {
                    row: a.min(b),
                    column: 1,
                },
                last: Cell {
                    row: a.max(b),
                    column: MAX_COLUMN,
                },
            };
            return Ok((area, Span::Rows));
        }
        self.fail_at("not a cell or range: A1, A1:H40, A:C or 2:5", at)
    }

    fn column(&self, letters: &str, at: usize) -> Parsed<u32> {
        let index = column_number(letters);
        if index > MAX_COLUMN {
            return self.fail_at(
                &format!("column {} is past the last column, XFD", letters.to_ascii_uppercase()),
                at,
            );
        }
        Ok(index)
    }

    fn row(&self, digits: &str, at: usize) -> Parsed<u32> {
        let row = number(digits);
        match u32::try_from(row) {
            Ok(row) if (1..=MAX_ROW).contains(&row) => Ok(row),
            _ => self.fail_at(&format!("row {row} is outside the sheet's rows, 1 to {MAX_ROW}"), at),
        }
    }

    fn cell(&self, letters: &str, digits: &str, at: usize) -> Parsed<Cell> {
        let row = self.row(digits, at)?;
        Ok(Cell {
            row,
            column: self.column(letters, at)?,
        })
    }

    fn sheet_range(&mut self, at: usize) -> Parsed<RangeAddress> {
        self.forms = forms(&RANGE_FORMS);
        let (sheet, bang) = self.sheet(at)?;
        if bang + 1 == self.len() {
            return Ok(RangeAddress {
                sheet,
                area: WHOLE_GRID,
                span: Span::Sheet,
            });
        }
        let (area, span) = self.place(bang + 1, self.len())?;
        Ok(RangeAddress { sheet, area, span })
    }

    // -- tables and datasets --------------------------------------------------------------

    /// Where a name (or a region's cell) from `at` ends: at its `[` or `/`, or the end.
    fn name_end(&self, at: usize) -> usize {
        (at..self.len())
            .find(|&i| matches!(self.at(i), Some('[' | '/')))
            .unwrap_or(self.len())
    }

    fn table(&mut self) -> Parsed<TableAddress> {
        self.forms = forms(&TABLE_FORMS);
        let start = TABLE_PREFIX.len();
        let end = self.name_end(start);
        if self.starts_with(start, "'")
            || self.starts_with(start, "#")
            || self.find('!', start).is_some_and(|i| i < end)
        {
            let (sheet, bang) = self.sheet(start)?;
            let end = self.name_end(bang + 1);
            let token = self.slice(bang + 1, end);
            if !token.is_empty() && !token.contains([':', '$']) && cells(&token).is_none() {
                let name = self.name(bang + 1, end, "a sheet-scoped name", "t:Stock!Prices")?;
                let selection = self.selection(end)?;
                let base = TableBase::Named {
                    name,
                    scope: Some(sheet),
                };
                return Ok(TableAddress { base, selection });
            }
            if end == bang + 1 {
                return self.fail_at(
                    "a detected region is named by one cell, its header's first: t:Stock!A1; a whole sheet has no t: form",
                    end,
                );
            }
            let (area, span) = self.place(bang + 1, end)?;
            if span != Span::Cells || area.first != area.last {
                let options = (span == Span::Cells).then(|| {
                    let corner = RangeAddress {
                        sheet: sheet.clone(),
                        area: Area {
                            first: area.first,
                            last: area.first,
                        },
                        span: Span::Cells,
                    };
                    vec![format!("{TABLE_PREFIX}{corner}")]
                });
                return self.fail(
                    "a detected region is named by one cell, its header's first: t:Stock!A1",
                    Some(bang + 1),
                    options,
                );
            }
            let region = RangeAddress { sheet, area, span };
            let selection = self.selection(end)?;
            return Ok(TableAddress {
                base: TableBase::Region(region),
                selection,
            });
        }
        let name = self.name(start, end, "a table name", "t:Products")?;
        let selection = self.selection(end)?;
        Ok(TableAddress {
            base: TableBase::Named { name, scope: None },
            selection,
        })
    }

    fn dataset(&mut self) -> Parsed<DatasetAddress> {
        self.forms = DATASET_FORMS.iter().map(|f| (*f).to_owned()).collect();
        let start = DATASET_PREFIX.len();
        let end = self.name_end(start);
        let id = self.name(start, end, "a dataset id", "d:by_category")?;
        if !is_dataset_id(&id) {
            return self.fail_at(DATASET_ID_RULE, start);
        }
        let selection = self.selection(end)?;
        Ok(DatasetAddress { id, selection })
    }

    fn name(&self, start: usize, end: usize, what: &str, example: &str) -> Parsed<String> {
        let name = self.slice(start, end);
        if name.is_empty() {
            return self.fail_at(&format!("{what} follows the prefix, as in {example}"), start);
        }
        if name.starts_with('#') {
            return self.fail_at(&format!("{what} does not start with #"), start);
        }
        if let Some(k) = name.chars().position(not_in_name) {
            return self.fail_at(&format!("{what} has no spaces and none of [ ] / ! '"), start + k);
        }
        Ok(name)
    }

    /// `[column]`, `/row` or `/row/column` from `at` to the end.
    fn selection(&self, at: usize) -> Parsed<Selection> {
        let (row, column) = self.selected(at)?;
        Ok(Selection { row, column })
    }

    fn selected(&self, at: usize) -> Parsed<Found> {
        if at == self.len() {
            return Ok((None, None));
        }
        if self.at(at) == Some('[') {
            let (column, end) = self.bracketed(at)?;
            if end != self.len() {
                return self.fail_at(
                    "a column in [ ] ends the address; a value is written t:Products/key/Column",
                    end,
                );
            }
            return Ok((None, Some(Column::Name(column))));
        }
        if self.at(at) != Some('/') {
            return self.fail_at("a name is followed by [column] or /row", at);
        }
        let (row, end) = if self.starts_with(at + 1, "{") {
            let (mut keys, end) = self.key_set(at + 1)?;
            if keys.len() == 1 {
                (Row::Key(keys.remove(0)), end)
            } else {
                (Row::Keys(keys), end)
            }
        } else {
            let (row, end, quoted) = self.segment(at + 1)?;
            if !quoted && row == ANY {
                (Row::Every, end)
            } else if !quoted && row.starts_with('#') {
                (self.position(&row, at + 1)?, end)
            } else {
                (Row::Key(row), end)
            }
        };
        if end == self.len() {
            return Ok((Some(row), None));
        }
        let (column, after, quoted) = self.segment(end + 1)?;
        if after != self.len() {
            return self.fail_at("an address has at most a row and a column after the name", after);
        }
        let column = if !quoted && column == ANY {
            Column::Every
        } else {
            Column::Name(column)
        };
        Ok((Some(row), Some(column)))
    }

    /// A row by position, `#5`, or a row range, `#9:#16` or `#9:` (`#9:16` too).
    fn position(&self, row: &str, at: usize) -> Parsed<Row> {
        let Some((first, last, ranged)) = row_numbers(row) else {
            return self.fail_at(
                "a row position is # and a whole number from 1, as in /#5, and a row range two of them, /#9:#16 (or /#9: to the last); a key that starts with # is quoted",
                at,
            );
        };
        if first.max(last.unwrap_or(0)) > u64::from(MAX_ROW) {
            return self.fail_at(&format!("a row position is at most {MAX_ROW}"), at);
        }
        let (first, last) = (narrow(first), last.map(narrow));
        Ok(match (ranged, last) {
            (false, _) => Row::Position(first),
            (true, Some(last)) if last == first => Row::Position(first),
            (true, None) => Row::Range { first, last: None },
            (true, Some(last)) => Row::Range {
                first: first.min(last),
                last: Some(first.max(last)),
            },
        })
    }

    /// A key set from the `{` at `at`: keys, bare or quoted, between commas; the keys (each
    /// once, in order) and the index after the `}`.
    fn key_set(&self, at: usize) -> Parsed<(Vec<String>, usize)> {
        let mut keys: Vec<String> = Vec::new();
        let mut i = at + 1;
        loop {
            let (value, j) = if self.starts_with(i, "'") {
                let Some((value, j)) = self.quoted_run(i) else {
                    return self.fail_at("a quoted key has no closing quote", i);
                };
                if j == i + 2 {
                    return self.fail_at("a key is never empty", i);
                }
                (value, j)
            } else {
                let mut j = i;
                while let Some(c) = self.at(j).filter(|c| !matches!(c, ',' | '}')) {
                    if matches!(c, '{' | '/' | '\'') {
                        return self.fail_at("in a key set, a key holding / ' { , or } is quoted", j);
                    }
                    j += 1;
                }
                let value = self.slice(i, j);
                if value.is_empty() {
                    return self.fail_at("a key set lists keys between { and }, as {A1,B2}", i);
                }
                if value != value.trim_matches(py_space) {
                    return self.fail_at("a key with space at either end is quoted", i);
                }
                if value == ANY {
                    return self.fail_at(
                        "* is every row, not a key: write t:Products/*/Price, or quote a key that is *",
                        i,
                    );
                }
                if value.starts_with('#') {
                    return self.fail_at(
                        "a key set lists keys, not positions; a key that starts with # is quoted",
                        i,
                    );
                }
                (value, j)
            };
            if !keys.contains(&value) {
                keys.push(value);
            }
            match self.at(j) {
                None => return self.fail_at("a key set has no closing }", at),
                Some(',') => {
                    i = j + 1;
                }
                Some('}') => {
                    let end = j + 1;
                    if end != self.len() && self.at(end) != Some('/') {
                        return self.fail_at("a key set is followed by / and a column, or the end", end);
                    }
                    return Ok((keys, end));
                }
                Some(_) => return self.fail_at("in a key set, a key is followed by , or }", j),
            }
        }
    }

    /// A key or column after a `/`: bare up to the next `/`, or quoted (`'A/7'`, `''` for a
    /// quote); its text, the index after it, and whether it was quoted.
    fn segment(&self, at: usize) -> Parsed<(String, usize, bool)> {
        if self.starts_with(at, "'") {
            let Some((value, i)) = self.quoted_run(at) else {
                return self.fail_at("a quoted key or column has no closing quote", at);
            };
            if i == at + 2 {
                return self.fail_at("a key or column is never empty", at);
            }
            if i != self.len() && self.at(i) != Some('/') {
                return self.fail_at("a quoted key or column is followed by / or the end", i);
            }
            return Ok((value, i, true));
        }
        let end = self.find('/', at).unwrap_or(self.len());
        let value = self.slice(at, end);
        if value.is_empty() {
            return self.fail_at("a key or column is never empty", at);
        }
        if let Some(quote) = value.chars().position(|c| c == '\'') {
            return self.fail_at("a key or column holding ' is quoted, with '' for the quote", at + quote);
        }
        if value != value.trim_matches(py_space) {
            return self.fail_at("a key or column with space at either end is quoted", at);
        }
        Ok((value, end, false))
    }

    /// A column in `[ ]`, Excel's escapes inside (`'` before `[ ] # '`).
    fn bracketed(&self, at: usize) -> Parsed<(String, usize)> {
        let mut out = String::new();
        let mut i = at + 1;
        while let Some(c) = self.at(i) {
            match c {
                ']' => {
                    if out.is_empty() {
                        return self.fail_at("a column in [ ] is never empty", at);
                    }
                    return Ok((out, i + 1));
                }
                '\'' => match self.at(i + 1) {
                    Some(next @ ('[' | ']' | '#' | '\'')) => {
                        out.push(next);
                        i += 2;
                        continue;
                    }
                    _ => return self.fail_at("in [ ], ' escapes one of [ ] # '", i),
                },
                '[' => return self.fail_at("in [ ], a [ is written '[", i),
                c => out.push(c),
            }
            i += 1;
        }
        self.fail_at("a column in [ ] has no closing ]", at)
    }

    // -- refs ---------------------------------------------------------------------------

    fn reference(&self) -> Parsed<RefAddress> {
        let after = self.slice(1, self.len());
        let (name, rest, slash) = match after.split_once('/') {
            Some((name, rest)) => (name, rest, true),
            None => (after.as_str(), "", false),
        };
        if !is_ref_name(name) {
            return self.fail(
                &format!("a ref is $ and a name matching {REF_PATTERN}"),
                Some(0),
                Some(vec![form("ref")]),
            );
        }
        if slash && rest.is_empty() {
            return self.fail_at("a / after a ref is followed by more of the address", self.len() - 1);
        }
        Ok(RefAddress {
            name: name.to_owned(),
            rest: rest.to_owned(),
        })
    }
}

/// A row number already checked to be on the sheet's rows.
fn narrow(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(MAX_ROW)
}

/// `[1-9][0-9]{0,6}` at the start of `text`: its value and what follows.
fn position_at(text: &str) -> Option<(u64, &str)> {
    let count = text.bytes().take(8).take_while(u8::is_ascii_digit).count();
    if !(1..=7).contains(&count) || text.starts_with('0') {
        return None;
    }
    let (digits, rest) = text.split_at(count);
    Some((number(digits), rest))
}

/// A row by position (`#5`: its number, no last, not ranged) or a row range (`#9:#16`,
/// `#9:16`, `#9:`: first, last, ranged), the whole of `row`.
fn row_numbers(row: &str) -> Option<(u64, Option<u64>, bool)> {
    let (first, rest) = position_at(row.strip_prefix('#')?)?;
    if rest.is_empty() {
        return Some((first, None, false));
    }
    let rest = rest.strip_prefix(':')?;
    if rest.is_empty() {
        return Some((first, None, true));
    }
    let (last, tail) = position_at(rest.strip_prefix('#').unwrap_or(rest))?;
    tail.is_empty().then_some((first, Some(last), true))
}

/// A row by position or a row range, written without its table: `#4`, `#1:#8` (0.1's
/// `_POSITIONS`, one to seven digits each, zeros allowed).
fn is_positions(text: &str) -> bool {
    let part = |text: &str| {
        text.strip_prefix('#')
            .is_some_and(|digits| (1..=7).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
    };
    match text.split_once(':') {
        Some((first, last)) => part(first) && part(last),
        None => part(text),
    }
}
