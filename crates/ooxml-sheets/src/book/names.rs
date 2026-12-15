//! Owns: the workbook's defined names ([`DefinedName`]), each read as a range on one sheet or
//! said not to be one, never evaluated -- as xlsx-agent 0.1's `read/names.py` reads them:
//!
//! ```text
//! Stock!$B$2:$B$9            a range
//! 0.21, SUM(Stock!B2:B9)     "formula": a constant or a formula
//! Stock!$A$1,Stock!$C$1      "formula": more than one area
//! [1]Stock!$A$1              "external": another workbook's cells
//! #REF!, Stock!#REF!         "ref_error": what the name pointed at was deleted
//! Gone!$A$1                  "unknown_sheet": a sheet the workbook does not have
//! ```
//!
//! Must not: evaluate a name, or put its formula in a message.

use super::calc::on;
use super::sheets::SheetEntry;
use super::strings::decode_xstring;
use crate::address::{parse_address, quote_sheet, Address, RangeAddress};
use crate::items::{leading_text, local};
use ooxml_base::pystr::{casefold, is_alnum};
use ooxml_base::pystr::{py_int, py_space};
use ooxml_xml::Element;
use std::collections::HashMap;

/// The prefix ECMA-376 reserves for the built-in names (§18.2.5).
const BUILTIN_PREFIX: &str = "_xlnm.";

/// What may not stand in a bare sheet name in a formula.
const NOT_IN_FORMULA_SHEET: &str = " ()+-*/^&=<>,;\"{}%:[]'!";

/// Why a defined name is not a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotARange {
    /// A constant or a formula, more than one area, or a reference over several sheets.
    Formula,
    /// Another workbook's cells.
    External,
    /// What it pointed at was deleted (`#REF!`).
    RefError,
    /// A sheet the workbook does not have.
    UnknownSheet,
}

impl NotARange {
    /// The reason as 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            NotARange::Formula => "formula",
            NotARange::External => "external",
            NotARange::RefError => "ref_error",
            NotARange::UnknownSheet => "unknown_sheet",
        }
    }
}

/// One defined name.
#[derive(Debug, Clone, PartialEq)]
pub struct DefinedName {
    /// As the workbook spells it.
    pub name: String,
    /// The sheet it is local to (its name), or `None` for a workbook-wide name.
    pub scope: Option<String>,
    /// Hidden in Excel's interface.
    pub hidden: bool,
    /// One of the names ECMA-376 reserves (`_xlnm.`).
    pub builtin: bool,
    /// The cells it names, when it names one rectangle on one sheet.
    pub range: Result<RangeAddress, NotARange>,
    /// Its formula's text, for a program only (never in a message).
    pub formula: String,
    /// The `localSheetId` as written, when it names no sheet.
    pub bad_scope: Option<String>,
}

/// The `definedName` children of the workbook part's `definedNames` (`holder`), in the
/// file's order; `sheets` the workbook's sheets, in order.
pub(crate) fn read_names(holder: Option<&Element>, sheets: &[SheetEntry]) -> Vec<DefinedName> {
    let Some(holder) = holder else {
        return Vec::new();
    };
    let mut folded: HashMap<String, &str> = HashMap::new();
    for sheet in sheets {
        folded.insert(casefold(&sheet.name), &sheet.name);
    }
    // A sheet whose name a redaction changed by its stored name too, which formulas hold.
    for sheet in sheets.iter().filter(|s| s.stored.is_some()) {
        folded.entry(casefold(sheet.stored_name())).or_insert(&sheet.name);
    }
    let mut out = Vec::new();
    for node in holder.child_elements().filter(|e| local(e) == "definedName") {
        let name = decode_xstring(node.attribute(None, "name").unwrap_or_default());
        if name.is_empty() {
            continue;
        }
        let (mut scope, mut bad_scope) = (None, None);
        if let Some(written) = node.attribute(None, "localSheetId") {
            let index = py_int(written).and_then(|i| usize::try_from(i).ok());
            match index.and_then(|i| sheets.get(i)).filter(|s| !s.name.is_empty()) {
                Some(sheet) => scope = Some(sheet.name.clone()),
                None => bad_scope = Some(written.to_owned()),
            }
        }
        let formula = leading_text(node).unwrap_or_default();
        out.push(DefinedName {
            builtin: casefold(&name).starts_with(&casefold(BUILTIN_PREFIX)),
            range: range_of(&formula, &folded),
            name,
            scope,
            hidden: on(node.attribute(None, "hidden")),
            formula,
            bad_scope,
        });
    }
    out
}

/// A name's formula as a range when it is one rectangle on one sheet, else why not.
pub(crate) fn range_of(formula: &str, sheets: &HashMap<String, &str>) -> Result<RangeAddress, NotARange> {
    let mut text = formula.trim_matches(py_space);
    if let Some(rest) = text.strip_prefix('=') {
        text = rest.trim_start_matches(py_space);
    }
    if text.to_uppercase().contains("#REF!") {
        return Err(NotARange::RefError);
    }
    if text.starts_with('[') || text.starts_with("'[") {
        return Err(NotARange::External);
    }
    let Some((sheet, rest)) = sheet_and_rest(text) else {
        return Err(NotARange::Formula);
    };
    if sheet.starts_with('[') || (!sheet.starts_with('\'') && sheet.contains('[')) {
        return Err(NotARange::External);
    }
    let found = sheets.get(&casefold(&sheet)).copied();
    if rest.is_empty() || !rest.chars().all(|c| is_alnum(c) || c == '$' || c == ':') {
        return Err(NotARange::Formula);
    }
    let quoted = quote_sheet(found.unwrap_or(&sheet)).map_err(|_| NotARange::Formula)?;
    let address = parse_address(&format!("{quoted}!{rest}")).map_err(|_| NotARange::Formula)?;
    if found.is_none() {
        return Err(NotARange::UnknownSheet);
    }
    match address {
        Address::Range(range) => Ok(range),
        _ => Err(NotARange::Formula),
    }
}

/// A formula's sheet (unquoted) and what follows its `!`; `None` when it does not start
/// with a sheet and a `!`.
fn sheet_and_rest(text: &str) -> Option<(String, String)> {
    if let Some(body) = text.strip_prefix('\'') {
        let mut name = String::new();
        let mut rest = body;
        loop {
            let at = rest.find('\'')?;
            let (part, after) = rest.split_at(at);
            name.push_str(part);
            if let Some(more) = after.strip_prefix("''") {
                name.push('\'');
                rest = more;
                continue;
            }
            rest = after.get(1..).unwrap_or_default();
            break;
        }
        let tail = rest.strip_prefix('!')?;
        if name.is_empty() {
            return None;
        }
        return Some((name, tail.to_owned()));
    }
    let bang = text.find('!').filter(|&b| b > 0)?;
    let (name, tail) = text.split_at(bang);
    let tail = tail.get(1..).unwrap_or_default();
    if name.starts_with('[') {
        return Some((name.to_owned(), tail.to_owned()));
    }
    if name.chars().any(|c| NOT_IN_FORMULA_SHEET.contains(c) || py_space(c)) {
        return None;
    }
    Some((name.to_owned(), tail.to_owned()))
}
