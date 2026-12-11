//! Owns: a table made over a block of a worksheet, as xlsx-agent 0.1.43's `edit/tables.py`
//! makes one (`_add_table`, `table_name_problem`, `suggest_name`, `taken_names`, `_style`), as
//! Excel made one from a range (measured by 0.1, Excel for Mac 16.106, 2026-11-08, `make new
//! list object`, saved):
//! - the part: `id` the workbook's next, `name` and `displayName` the same, `ref`,
//!   `totalsRowShown="0"`, an `autoFilter` over the same `ref`, a `tableColumn` per column (`id`
//!   from 1, `name` its header's text as an ST_Xstring) and `tableStyleInfo` with the style,
//!   `showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"`;
//!   declared by an `Override`, related to its sheet, and named in the sheet's `tableParts`
//!   (made, last but `extLst`, where the sheet has none);
//! - a name: 1 to 255 characters; the first a letter (any script), `_` or `\`; the rest
//!   letters, digits, `_`, `\`, `.`, `?` and characters beyond ASCII; not a cell reference on
//!   the grid nor in R1C1 form (`RC` taken); not another table's or a defined name, case aside.
//!   A refused name comes with one that would be taken. The default is `Table` and the lowest
//!   number free;
//! - the style: the workbook's `tableStyles defaultTableStyle` (`TableStyleMedium2` in a new
//!   workbook), or one asked for that the workbook defines or that is built in.
//!
//! Must not: write a cell (the block's cells are written first), or make a table over cells
//! that are not checked free.

use crate::address::names::{column_number, number};
use crate::book::{encode_xstring, Workbook};
use crate::items::is;
use crate::{Area, SheetsError, MAX_COLUMN, MAX_ROW, SML_NS};
use ooxml_base::pystr::{casefold, is_decimal, is_word};
use ooxml_opc::write::{unused_name, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, NamespaceDecl, QName, Tree};
use std::collections::HashSet;
use std::sync::Arc;

/// The relationships namespace (`r:id`).
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// A sheet's relationship to a table part.
const REL_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
/// A table part's content type.
const CT_TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
/// The longest table name Excel takes (measured: 255 characters taken, 256 refused).
pub const MAX_TABLE_NAME: usize = 255;
/// The table style a workbook without `tableStyles defaultTableStyle` gives a table: a new
/// workbook's (measured).
pub const FALLBACK_TABLE_STYLE: &str = "TableStyleMedium2";

/// A table to make over a block whose cells are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTable<'a> {
    /// Its name, checked ([`name_problem`]).
    pub name: &'a str,
    /// The block: the header row and the data rows.
    pub area: Area,
    /// The columns' names, one per column of `area`: the headers written.
    pub columns: &'a [String],
    /// The style's name, checked ([`TableStyles::style`]).
    pub style: &'a str,
}

/// The table styles a workbook defines and its default (its styles part's `tableStyles`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStyles {
    /// The `tableStyle` names, in order.
    pub own: Vec<String>,
    /// `defaultTableStyle`, where it is there and not empty.
    pub default: Option<String>,
}

impl TableStyles {
    /// `book`'s table styles.
    ///
    /// # Errors
    /// The styles part's XML error.
    pub fn of(book: &Workbook) -> Result<TableStyles, SheetsError> {
        let Some(part) = book.related("styles")? else {
            return Ok(TableStyles::default());
        };
        let Some(tree) = book.package().tree(&part)? else {
            return Ok(TableStyles::default());
        };
        let Some(node) = tree.root().child_elements().find(|e| is(e, "tableStyles")) else {
            return Ok(TableStyles::default());
        };
        Ok(TableStyles {
            own: node
                .child_elements()
                .filter(|e| is(e, "tableStyle"))
                .map(|e| e.attribute(None, "name").unwrap_or_default().to_owned())
                .collect(),
            default: node
                .attribute(None, "defaultTableStyle")
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        })
    }

    /// The style a table is given (0.1's `_style`): `asked` where the workbook defines it or it
    /// is built in (`TableStyleMedium2`), else why not; the workbook's default where none is
    /// asked for.
    ///
    /// # Errors
    /// Why `asked` is no table style, naming the ones there are.
    pub fn style(&self, asked: Option<&str>) -> Result<String, String> {
        let Some(asked) = asked else {
            return Ok(self.default.clone().unwrap_or_else(|| FALLBACK_TABLE_STYLE.to_owned()));
        };
        if self.own.iter().any(|s| s == asked) || is_builtin_style(asked) {
            return Ok(asked.to_owned());
        }
        let own: Vec<&str> = self.own.iter().take(10).map(String::as_str).collect();
        let own = if own.is_empty() {
            "none".to_owned()
        } else {
            own.join(", ")
        };
        Err(format!(
            "not a table style: one the workbook defines ({own}) or a built-in, as {FALLBACK_TABLE_STYLE}, \
             TableStyleLight1, TableStyleDark1"
        ))
    }
}

/// `TableStyle(Light|Medium|Dark)[0-9]{1,2}`.
fn is_builtin_style(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("TableStyle") else {
        return false;
    };
    let digits = ["Light", "Medium", "Dark"]
        .iter()
        .find_map(|kind| rest.strip_prefix(kind));
    digits.is_some_and(|d| (1..=2).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

/// Every table's name and display name and every defined name, case folded (0.1's
/// `taken_names`).
///
/// # Errors
/// A table part's XML error.
pub fn taken_names(book: &Workbook) -> Result<HashSet<String>, SheetsError> {
    let mut out = HashSet::new();
    for table in book.tables()?.iter() {
        out.insert(casefold(&table.name));
        out.insert(casefold(&table.object_name));
    }
    for name in book.defined_names()?.iter() {
        out.insert(casefold(&name.name));
    }
    Ok(out)
}

/// The first character of a name: `[^\W\d]|[_\\]`.
fn starts_name(c: char) -> bool {
    (is_word(c) && !is_decimal(c)) || c == '\\'
}

/// A character after the first: `[\w\\.?\u0080-\U0010ffff]`.
fn continues_name(c: char) -> bool {
    is_word(c) || matches!(c, '\\' | '.' | '?') || u32::from(c) >= 0x80
}

/// Whether `name` reads as a cell on the grid: `\$?[A-Za-z]{1,3}\$?[0-9]+`.
fn reads_as_cell(name: &str) -> bool {
    let rest = name.strip_prefix('$').unwrap_or(name);
    let letters: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
    if !(1..=3).contains(&letters.len()) {
        return false;
    }
    let rest = &rest[letters.len()..];
    let digits = rest.strip_prefix('$').unwrap_or(rest);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let row = number(digits);
    column_number(&letters) <= MAX_COLUMN && (1..=u64::from(MAX_ROW)).contains(&row)
}

/// Whether `name` reads as an R1C1 reference: `[Rr][0-9]*[Cc][0-9]*|[Rr][0-9]*|[Cc][0-9]*`.
fn reads_as_r1c1(name: &str) -> bool {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut rest = name;
    let mut row = false;
    if let Some(after) = rest.strip_prefix(['R', 'r']) {
        rest = &after[digits(after)..];
        row = true;
    }
    if rest.is_empty() {
        return row;
    }
    match rest.strip_prefix(['C', 'c']) {
        Some(after) => digits(after) == after.len(),
        None => false,
    }
}

/// Why Excel would refuse `name` for a table (0.1's `table_name_problem`), or `None`;
/// `taken`: the names used, case folded ([`taken_names`]).
#[must_use]
pub fn name_problem(name: &str, taken: &HashSet<String>) -> Option<&'static str> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Some("a table's name is text");
    };
    if name.chars().count() > MAX_TABLE_NAME {
        return Some("longer than 255 characters");
    }
    if !starts_name(first) {
        return Some("it must start with a letter, _ or \\");
    }
    if !chars.all(continues_name) {
        return Some("only letters, digits, _, \\, . and ? (no spaces or other punctuation)");
    }
    if reads_as_cell(name) {
        return Some("it reads as a cell reference");
    }
    // RC too: Excel refuses it as a table's name and repairs a file holding it (measured,
    // excel/observations/table-names-excel.json), where 0.1 let it through
    if reads_as_r1c1(name) {
        return Some("it reads as an R1C1 reference");
    }
    if taken.contains(&casefold(name)) {
        return Some("another table or a defined name has it");
    }
    None
}

/// A table name close to `name` that [`name_problem`] takes (0.1's `suggest_name`).
#[must_use]
pub fn suggest_name(name: &str, taken: &HashSet<String>) -> String {
    // re.sub(r"[^\w\\.?]+", "_", text).strip("_")[:MAX - 4] or "Table"
    let mut swapped = String::with_capacity(name.len());
    let mut run = false;
    for c in name.chars() {
        if is_word(c) || matches!(c, '\\' | '.' | '?') {
            swapped.push(c);
            run = false;
        } else if !run {
            swapped.push('_');
            run = true;
        }
    }
    let mut text: String = swapped.trim_matches('_').chars().take(MAX_TABLE_NAME - 4).collect();
    if text.is_empty() {
        text = "Table".to_owned();
    }
    if !text.chars().next().is_some_and(|c| starts_name(c) || c == '_') {
        text = format!("_{text}");
    }
    for candidate in [text.clone(), format!("{text}_"), format!("_{text}")] {
        if name_problem(&candidate, taken).is_none() {
            return candidate;
        }
    }
    let stem = if name_problem(&format!("{text}_1"), &HashSet::new()).is_none() {
        format!("{text}_")
    } else {
        "Table".to_owned()
    };
    (1u64..)
        .map(|n| format!("{stem}{n}"))
        .find(|candidate| name_problem(candidate, taken).is_none())
        .unwrap_or(stem)
}

/// The default name of a new table: `Table` and the lowest number free (0.1's
/// `_default_name`).
#[must_use]
pub fn default_name(taken: &HashSet<String>) -> String {
    let number = (1u64..).find(|n| !taken.contains(&format!("table{n}"))).unwrap_or(1);
    format!("Table{number}")
}

/// The area of the worksheet `sheet_part`'s own AutoFilter, where it has one that reads as an
/// area (0.1's `_sheet_filter`): a table brings its own, so none is made over it.
///
/// # Errors
/// The part's XML error.
pub fn sheet_filter(package: &Package, sheet_part: &str) -> Result<Option<Area>, SheetsError> {
    let Some(tree) = package.tree(sheet_part)? else {
        return Ok(None);
    };
    let found = tree.root().child_elements().find(|e| is(e, "autoFilter"));
    Ok(found.and_then(|node| Area::parse(node.attribute(None, "ref").unwrap_or_default()).ok()))
}

/// `package` with `table` made over its block of the worksheet `sheet_part` (0.1's
/// `_add_table`; see the module); the table part's name.
///
/// # Errors
/// [`SheetsError::NoSheet`] where the sheet's part is not there; a part's XML error.
pub fn with_table(package: &Package, sheet_part: &str, table: &NewTable<'_>) -> Result<(Package, String), SheetsError> {
    let id = next_table_id(package)?;
    let part = unused_name(package, "xl/tables/table{n}.xml");
    let reference = table.area.reference()?;
    let named = |local: &str| Owned::named(None, local, Some(SML_NS));
    let mut columns = named("tableColumns").with_attr("count", &table.columns.len().to_string());
    for (n, text) in (1u64..).zip(table.columns) {
        columns.push(
            named("tableColumn")
                .with_attr("id", &n.to_string())
                .with_attr("name", &encode_xstring(text)),
        );
    }
    let info = [
        ("name", table.style),
        ("showFirstColumn", "0"),
        ("showLastColumn", "0"),
        ("showRowStripes", "1"),
        ("showColumnStripes", "0"),
    ]
    .iter()
    .fold(named("tableStyleInfo"), |node, (key, value)| node.with_attr(key, value));
    let root = Element::new(
        Arc::new(QName::new(None, "table", Some(SML_NS))),
        vec![NamespaceDecl {
            prefix: None,
            uri: Arc::from(SML_NS),
        }],
        Vec::new(),
        Vec::new(),
    );
    let root = [
        ("id", id.to_string().as_str()),
        ("name", table.name),
        ("displayName", table.name),
        ("ref", reference.as_str()),
        ("totalsRowShown", "0"),
    ]
    .iter()
    .fold(Owned::open(&root), |node, (key, value)| node.with_attr(key, value))
    .with(named("autoFilter").with_attr("ref", &reference))
    .with(columns)
    .with(info);
    let mut out = package.with_new_tree(&part, Tree::from_root(Arc::new(root.close())));
    out = with_override(&out, &part, CT_TABLE)?;
    let (made, rel_id) = with_relationship(&out, sheet_part, REL_TABLE, &part)?;
    out = made;
    let tree = out
        .tree(sheet_part)?
        .ok_or_else(|| SheetsError::NoSheet(sheet_part.to_owned()))?;
    let mut sheet = Owned::open(tree.root());
    let r_prefix = tree
        .root()
        .namespaces()
        .iter()
        .find(|d| &*d.uri == NS_R)
        .and_then(|d| d.prefix.as_deref().map(str::to_owned));
    let mut entry = Owned::like(sheet.name(), "tablePart");
    entry = match &r_prefix {
        Some(prefix) => entry.with_ns_attr((prefix, NS_R), "id", &rel_id),
        None => entry.declaring("ns0", NS_R).with_ns_attr(("ns0", NS_R), "id", &rel_id),
    };
    let held = (0..sheet.len()).find(|i| sheet.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "tableParts")));
    let holder = match held {
        Some(place) => sheet.at(place),
        None => {
            // last but `extLst` (CT_Worksheet, ECMA-376 Part 1, §18.3.1.99)
            let ext = (0..sheet.len()).find(|i| sheet.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "extLst")));
            let at = ext.unwrap_or(sheet.len());
            let made = Owned::like(sheet.name(), "tableParts");
            sheet.insert(at, made);
            sheet.at(at)
        }
    }
    .ok_or_else(|| SheetsError::NoSheet(sheet_part.to_owned()))?;
    holder.push(entry);
    let count = (0..holder.len())
        .filter(|i| holder.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "tablePart")))
        .count();
    holder.set_attr("count", &count.to_string());
    out = out.with_tree(sheet_part, tree.with_root(Arc::new(sheet.close())))?;
    Ok((out, part))
}

/// The workbook's next table id: one past the highest of its table parts' (0.1 reads every part
/// of the table's content type, an `id` of digits only).
fn next_table_id(package: &Package) -> Result<u64, SheetsError> {
    let types = package.content_types()?;
    let mut highest = 0u64;
    for part in package.part_names() {
        if types.of(&part) != Some(CT_TABLE) {
            continue;
        }
        let Some(tree) = package.tree(&part)? else { continue };
        let raw = tree.root().attribute(None, "id").unwrap_or_default();
        if let Some(id) = ooxml_base::pystr::str_is_digit(raw)
            .then(|| raw.parse::<u64>().ok())
            .flatten()
        {
            highest = highest.max(id);
        }
    }
    Ok(highest + 1)
}

#[cfg(test)]
mod tests;
