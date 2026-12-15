//! Owns: the structure check, xlsx-agent 0.1.43's `edit/structure.py`: what Excel would
//! repair in how a workbook's parts hold together (ECMA-376 Part 1, §18; the package rules
//! of Part 2), each [`Issue`] by code with the first address it was met at and how many
//! times ([`issues`]). The one home of the 19 codes ([`CODES`]); the save gate and `check`
//! compare a version's issues with those the workbook opened with (`ooxml-session-sheets`).
//!
//! A workbook checked version after version (an open workbook's, which its session holds)
//! is checked through one [`Checker`], which keeps the calculation chain's entries by the
//! part's content ([`PartIdentity`]): a chain no edit wrote is read once, not at every save.
//!
//! The codes:
//! * `row_order`, `cell_order`, `cell_row`, `bad_reference` -- rows and cells out of order,
//!   a cell naming another row, a reference that is not one or is off the grid;
//! * `shared_string`, `shared_string_count` -- a `t="s"` cell whose index is no item of the
//!   table; the table's `uniqueCount` (or `count`, of a whole check) not what it holds;
//! * `style` -- an `s` that is no index into `cellXfs`;
//! * `dimension` -- a `dimension` that is no range or does not hold every cell with a value
//!   or formula;
//! * `table_ref`, `table_overlap`, `table_columns`, `table_name`, `table_header` -- a
//!   table's `ref`, two tables overlapping on a sheet, a table's column count, a name or id
//!   two tables share, a header cell whose text is not its column's name;
//! * `name_duplicate`, `name_scope` -- two defined names alike in one scope, a
//!   `localSheetId` naming no sheet;
//! * `missing_part`, `no_content_type`, `stray_override` -- a relationship to a part the
//!   package lacks, a part without a content type, an `Override` for no part;
//! * `calc_chain` -- the calculation chain naming a cell with no formula.
//!
//! Must not: name a cell's text, a formula or a name's formula in an issue (addresses,
//! parts and names only), or change the workbook.

mod sheet;

use crate::address::{format_cell, format_sheet};
use crate::book::SheetEntry;
use crate::items::SML_STRICT_NS;
use crate::{SheetsError, Workbook, SML_NS};
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_space;
use ooxml_opc::name::rels_for;
use ooxml_opc::{Package, PartIdentity, CONTENT_TYPES_NS, CONTENT_TYPES_PART};
use ooxml_xml::{scan, Token, XmlError};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// Every code [`issues`] gives, in the order it lists them.
pub const CODES: [&str; 19] = [
    "row_order",
    "cell_order",
    "cell_row",
    "bad_reference",
    "shared_string",
    "shared_string_count",
    "style",
    "dimension",
    "table_ref",
    "table_overlap",
    "table_columns",
    "table_name",
    "table_header",
    "name_duplicate",
    "name_scope",
    "missing_part",
    "no_content_type",
    "stray_override",
    "calc_chain",
];

/// One structure issue: its code, the first address it was met at (a cell, rows, a sheet, a
/// part, a name, or a relationships part and id) and how many times, in the part it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// One of [`CODES`].
    pub code: &'static str,
    /// Where it was met first.
    pub address: String,
    /// The part it is in.
    pub part: String,
    /// How many times it was met (on one sheet, or in the workbook's parts).
    pub count: usize,
}

/// Issues counted by code and place: the first address of each, and how many.
#[derive(Default)]
struct Found {
    seen: Vec<Issue>,
    at: HashMap<(&'static str, String), usize>,
}

impl Found {
    /// One more `code` at `address` in `part`, counted with the others of its `group` (the
    /// sheet's label, or none for the workbook's parts).
    fn add(&mut self, code: &'static str, address: String, part: &str, group: &str) {
        match self.at.get(&(code, group.to_owned())) {
            Some(&k) => {
                if let Some(issue) = self.seen.get_mut(k) {
                    issue.count += 1;
                }
            }
            None => {
                self.at.insert((code, group.to_owned()), self.seen.len());
                self.seen.push(Issue {
                    code,
                    address,
                    part: part.to_owned(),
                    count: 1,
                });
            }
        }
    }

    fn issues(mut self) -> Vec<Issue> {
        self.seen
            .sort_by_key(|i| CODES.iter().position(|c| *c == i.code).unwrap_or(CODES.len()));
        self.seen
    }
}

/// The structure issues of `book`, each by code with its first address and count, in
/// [`CODES`]' order; none when it has none. `sheets` (sheet parts) limits the cell checks
/// (cells, dimension, tables' headers, the calculation chain) to those sheets, and leaves
/// the shared strings' `count` unchecked; the workbook-wide checks always run.
///
/// # Errors
/// A part's XML or the package's relationships.
pub fn issues(book: &Workbook, sheets: Option<&[String]>) -> Result<Vec<Issue>, SheetsError> {
    Checker::default().issues(book, sheets)
}

/// A calculation chain's entries as the check reads them: each entry's sheet id (its own
/// `i`, or the last one before it) and the cell its `r` names, in order; an entry whose `r`
/// is no cell reference left out.
type Chain = [(Option<u64>, u32, u32)];

/// How many chains a [`Checker`] keeps: the opened workbook's and the latest version's.
const KEPT_CHAINS: usize = 2;

/// A workbook's structure checked version after version ([`issues`]), with the calculation
/// chains it read kept by their part's content, the most recent first: a version whose edit
/// did not write the chain reads none.
#[derive(Debug, Default)]
pub struct Checker(Mutex<Vec<(PartIdentity, Arc<Chain>)>>);

impl Checker {
    /// [`issues`], reading a calculation chain this checker has read before from what it kept.
    ///
    /// # Errors
    /// A part's XML or the package's relationships.
    pub fn issues(&self, book: &Workbook, sheets: Option<&[String]>) -> Result<Vec<Issue>, SheetsError> {
        check(book, sheets, self)
    }

    /// The entries of the chain `part`, with `content`, in `package`: kept, or read and kept.
    fn chain(&self, package: &Package, part: &str, content: PartIdentity) -> Result<Arc<Chain>, SheetsError> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, chain)) = kept.iter().find(|(c, _)| *c == content) {
            return Ok(Arc::clone(chain));
        }
        drop(kept);
        let chain: Arc<Chain> = read_chain(package, part)?.into();
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(c, _)| *c != content);
        kept.insert(0, (content, Arc::clone(&chain)));
        kept.truncate(KEPT_CHAINS);
        Ok(chain)
    }
}

fn check(book: &Workbook, sheets: Option<&[String]>, checker: &Checker) -> Result<Vec<Issue>, SheetsError> {
    let mut found = Found::default();
    let package = book.package();
    let strings_part = book.related("sharedStrings")?;
    let strings = match &strings_part {
        Some(_) => Some(book.strings_as_stored()?),
        None => None,
    };
    let styles = style_count(book)?;
    let every: Vec<&SheetEntry> = book
        .sheets()
        .iter()
        .filter(|s| s.part.is_some() && s.holds_cells())
        .collect();
    let headers = tables(book, &mut found)?;
    let mut formulas: HashMap<&str, HashSet<(u32, u32)>> = HashMap::new();
    let mut uses = 0usize;
    for entry in &every {
        let part = entry.part.as_deref().unwrap_or_default();
        if sheets.is_some_and(|chosen| !chosen.iter().any(|p| p == part)) {
            continue;
        }
        let label = label(entry);
        let empty = HashMap::new();
        let own = headers.get(entry.name.as_str()).unwrap_or(&empty);
        let bytes = package.read(part)?.unwrap_or_else(|| std::sync::Arc::from(&[][..]));
        let checked = sheet::Context {
            label: &label,
            part,
            strings: strings.as_deref(),
            styles,
            headers: own,
        }
        .check(&bytes, &mut found)
        .map_err(|error| xml_error(part, error))?;
        formulas.insert(part, checked.formulas);
        uses += checked.uses;
    }
    if let Some(part) = &strings_part {
        let items = strings.as_ref().map_or(0, |s| s.len());
        string_counts(book, part, items, sheets.is_none().then_some(uses), &mut found)?;
    }
    names(book, &mut found)?;
    package_issues(book, &mut found)?;
    calc_chain(book, &every, &formulas, checker, &mut found)?;
    Ok(found.issues())
}

/// A sheet as an issue's address writes it (0.1's `_label`): its stored name, or `#` and
/// its id.
fn label(sheet: &SheetEntry) -> String {
    let id = sheet.id.and_then(|i| u32::try_from(i).ok());
    format_sheet(Some(sheet.stored_name()), id).unwrap_or_default()
}

fn xml_error(part: &str, error: XmlError) -> SheetsError {
    SheetsError::Package(ooxml_opc::OpcError::Xml {
        part: part.to_owned(),
        error,
    })
}

/// A number as 0.1's `_number` reads one: digits (spaces around them aside), `0` too where
/// `zero`; one too large to hold is the largest.
pub(crate) fn number(text: Option<&str>, zero: bool) -> Option<u64> {
    let digits = text?.trim_matches(py_space);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = digits.parse::<u64>().unwrap_or(u64::MAX);
    (value > 0 || zero).then_some(value)
}

/// A column's number from its letters, any case, with no bound (0.1's `column_index`).
pub(crate) fn column_number(letters: &str) -> u32 {
    letters
        .bytes()
        .fold(0, |n, b| n * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1))
}

/// A cell reference as 0.1's `_CELL` matches one: `$`, one to three letters, `$`, one to
/// seven digits (a newline after them aside): its letters and row.
pub(crate) fn cell_reference(text: &str) -> Option<(&str, u32)> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let text = text.strip_prefix('$').unwrap_or(text);
    let split = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (letters, rest) = text.split_at(split);
    let digits = rest.strip_prefix('$').unwrap_or(rest);
    let fits = (1..=3).contains(&letters.len()) && (1..=7).contains(&digits.len());
    (fits && digits.bytes().all(|b| b.is_ascii_digit())).then(|| (letters, digits.parse().unwrap_or(0)))
}

/// How many cell formats `cellXfs` holds; `None` without a styles part.
fn style_count(book: &Workbook) -> Result<Option<usize>, SheetsError> {
    let Some(part) = book.related("styles")? else {
        return Ok(None);
    };
    let Some(tree) = book.package().tree(&part)? else {
        return Ok(Some(0));
    };
    let holder = tree
        .root()
        .child_elements()
        .find(|e| e.name().local() == "cellXfs" && matches!(e.name().namespace(), Some(SML_NS | SML_STRICT_NS)));
    Ok(Some(holder.map_or(0, |h| {
        h.child_elements().filter(|x| x.name().local() == "xf").count()
    })))
}

/// A sheet's table header cells (row, column) and the column name each must show.
type Headers = HashMap<(u32, u32), String>;

/// The tables' own issues; and each sheet's table header cells, by sheet name.
fn tables(book: &Workbook, found: &mut Found) -> Result<HashMap<String, Headers>, SheetsError> {
    let mut names: HashSet<String> = HashSet::new();
    let mut ids: HashSet<i64> = HashSet::new();
    let mut placed: HashMap<&str, Vec<crate::Area>> = HashMap::new();
    let mut headers: HashMap<String, Headers> = HashMap::new();
    let tables = book.tables()?;
    for table in tables.iter() {
        let Some(area) = table.area else {
            found.add("table_ref", table.part.clone(), &table.part, "");
            continue;
        };
        if table.columns.len() != area.columns() as usize || table.flags.iter().any(|(c, _)| c == "columns_mismatch") {
            found.add("table_columns", table.part.clone(), &table.part, "");
        }
        let folded = casefold(&table.name);
        if names.contains(&folded) || table.id.is_some_and(|id| ids.contains(&id)) {
            found.add("table_name", table.part.clone(), &table.part, "");
        }
        names.insert(folded);
        if let Some(id) = table.id {
            ids.insert(id);
        }
        let others = placed.entry(table.sheet.as_str()).or_default();
        for other in others.iter() {
            if overlap(*other, area) {
                found.add("table_overlap", table.part.clone(), &table.part, "");
            }
        }
        others.push(area);
        if table.header_rows != 0 {
            let row = area.first.row;
            let cells = headers.entry(table.sheet.clone()).or_default();
            for (offset, name) in (area.first.column..).zip(&table.columns) {
                cells.insert((row, offset), name.clone());
            }
        }
    }
    Ok(headers)
}

fn overlap(a: crate::Area, b: crate::Area) -> bool {
    !(a.last.row < b.first.row
        || b.last.row < a.first.row
        || a.last.column < b.first.column
        || b.last.column < a.first.column)
}

/// `shared_string_count`: the table's `uniqueCount` is not its number of items, or (`uses`
/// given, a whole check) its `count` not the number of cells that use it.
fn string_counts(
    book: &Workbook,
    part: &str,
    items: usize,
    uses: Option<usize>,
    found: &mut Found,
) -> Result<(), SheetsError> {
    let Some(bytes) = book.package().read(part)? else {
        return Ok(());
    };
    let (unique, count) = scan(&bytes, &ooxml_xml::Limits::default(), |reader| {
        let Some(Token::Start(root)) = reader.next()? else {
            return Ok((None, None));
        };
        let attribute = |n| root.attribute(None, n).map(|v| v.trim_matches(py_space).to_owned());
        Ok((attribute("uniqueCount"), attribute("count")))
    })
    .map_err(|error| xml_error(part, error))?;
    let wrong_unique = unique.is_some_and(|u| u != items.to_string());
    let wrong_count = uses.is_some_and(|n| count.is_some_and(|c| c != n.to_string()));
    if wrong_unique || wrong_count {
        found.add("shared_string_count", part.to_owned(), part, "");
    }
    Ok(())
}

/// `name_scope` and `name_duplicate`, by the name.
fn names(book: &Workbook, found: &mut Found) -> Result<(), SheetsError> {
    let mut seen: HashSet<(String, Option<String>)> = HashSet::new();
    for name in book.defined_names()?.iter() {
        if name.bad_scope.is_some() {
            found.add("name_scope", name.name.clone(), book.part(), "");
        }
        let scope = name.scope.as_deref().map(casefold).or_else(|| name.bad_scope.clone());
        if !seen.insert((casefold(&name.name), scope)) {
            found.add("name_duplicate", name.name.clone(), book.part(), "");
        }
    }
    Ok(())
}

/// `missing_part`, `stray_override` and `no_content_type`.
fn package_issues(book: &Workbook, found: &mut Found) -> Result<(), SheetsError> {
    let package = book.package();
    let parts: BTreeSet<String> = package.part_names().into_iter().collect();
    for source in parts.iter().filter(|p| p.ends_with(".rels")) {
        for rel in package.relationships(&owner(source))?.iter() {
            if !rel.external && rel.target_part.as_deref().is_some_and(|t| !parts.contains(t)) {
                found.add("missing_part", format!("{source}#{}", rel.id), source, "");
            }
        }
    }
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Ok(());
    };
    let (mut defaults, mut overrides) = (HashSet::new(), BTreeSet::new());
    for node in tree.root().child_elements() {
        if node.name().is(Some(CONTENT_TYPES_NS), "Default") {
            defaults.insert(node.attribute(None, "Extension").unwrap_or_default().to_lowercase());
        } else if node.name().is(Some(CONTENT_TYPES_NS), "Override") {
            let name = node.attribute(None, "PartName").unwrap_or_default();
            overrides.insert(name.trim_start_matches('/').to_owned());
        }
    }
    for name in overrides.iter().filter(|o| !parts.contains(*o)) {
        found.add("stray_override", name.clone(), CONTENT_TYPES_PART, "");
    }
    for part in parts.iter().filter(|p| *p != CONTENT_TYPES_PART) {
        let file = part.rsplit('/').next().unwrap_or(part);
        let extension = file.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
        if !overrides.contains(part) && !defaults.contains(&extension) {
            found.add("no_content_type", part.clone(), part, "");
        }
    }
    Ok(())
}

/// The part a relationships part belongs to (`""` for the package's own, and for one
/// named as no part's).
fn owner(rels: &str) -> String {
    let (folder, name) = rels.rsplit_once('/').unwrap_or(("", rels));
    let folder = folder.strip_suffix("_rels").map_or(folder, |f| f.trim_end_matches('/'));
    let base = name.strip_suffix(".rels").unwrap_or(name);
    let owner = if folder.is_empty() {
        base.to_owned()
    } else {
        format!("{folder}/{base}")
    };
    if rels_for(&owner) == rels {
        owner
    } else {
        String::new()
    }
}

/// A checked sheet's cells holding a formula (row, column).
type Formulas = HashSet<(u32, u32)>;

/// `calc_chain`: the calculation chain naming a cell of a checked sheet that holds no
/// formula. With no sheet checked (the open's baseline) there is nothing to compare an entry
/// with, and the part is not read (decision `xlsx-calc-chain-at-open-2026-12-10`: 0.1 parsed
/// it there, so an unreadable chain failed the open).
fn calc_chain(
    book: &Workbook,
    every: &[&SheetEntry],
    formulas: &HashMap<&str, Formulas>,
    checker: &Checker,
    found: &mut Found,
) -> Result<(), SheetsError> {
    if formulas.is_empty() {
        return Ok(());
    }
    let Some(part) = book.related("calcChain")? else {
        return Ok(());
    };
    let package = book.package();
    let Some(content) = package.part(&part).map(ooxml_opc::PartVersion::identity) else {
        return Ok(());
    };
    let chain = checker.chain(package, &part, content)?;
    // The first sheet with each id, and its formulas where it was checked; keyed as an
    // entry's `i` reads, so an id below zero (which no `i` writes) is the one met by an
    // entry before any `i`.
    let mut by_id: HashMap<Option<u64>, (&SheetEntry, Option<&Formulas>)> = HashMap::new();
    for sheet in every {
        if let Some(id) = sheet.id {
            let cells = formulas.get(sheet.part.as_deref().unwrap_or_default());
            by_id.entry(u64::try_from(id).ok()).or_insert((sheet, cells));
        }
    }
    for &(sheet_id, row, column) in chain.iter() {
        let Some(&(sheet, Some(cells))) = by_id.get(&sheet_id) else {
            continue;
        };
        if !cells.contains(&(row, column)) {
            let sheet_part = sheet.part.as_deref().unwrap_or_default();
            found.add("calc_chain", format_cell(&label(sheet), row, column), &part, sheet_part);
        }
    }
    Ok(())
}

/// The entries of the calculation chain `part` ([`Chain`]), streamed: the root's `c`
/// children, never built as a tree.
fn read_chain(package: &Package, part: &str) -> Result<Vec<(Option<u64>, u32, u32)>, SheetsError> {
    let Some(bytes) = package.read(part)? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    let mut sheet_id: Option<u64> = None;
    scan(&bytes, &package.limits().xml, |reader| {
        let mut depth = 0usize;
        while let Some(token) = reader.next()? {
            match token {
                Token::Start(tag) if depth == 1 => {
                    if tag.name().local() == "c" {
                        if let Some(written) = tag.attribute(None, "i") {
                            sheet_id = number(Some(written), true);
                        }
                        if let Some((letters, row)) = cell_reference(tag.attribute(None, "r").unwrap_or_default()) {
                            entries.push((sheet_id, row, column_number(letters)));
                        }
                    }
                    reader.skip()?;
                }
                Token::Start(_) => depth += 1,
                Token::End => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        Ok(())
    })
    .map_err(|error| xml_error(part, error))?;
    Ok(entries)
}

#[cfg(test)]
mod tests;
