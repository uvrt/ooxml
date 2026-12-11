//! Owns: a workbook's sheets managed as xlsx-agent 0.1.43's `edit/sheets.py` manages them,
//! each operation on one version giving the package it leaves ([`Managed`]) and what it did
//! ([`SheetChange`]), refused before anything changes ([`SheetError`]): a sheet added
//! ([`add_sheet`]), renamed with every reference to it rewritten ([`rename_sheet`]), hidden
//! or shown ([`set_sheet_state`]), deleted ([`delete_sheet`]) or cleared ([`clear_sheet`]); a
//! name checked as Excel checks one ([`name_problems`]); what refers to a sheet
//! ([`referents`]); the formulas that may name a sheet ([`sites`]).
//!
//! What Excel does, measured by 0.1 (Excel for Mac 16.106, 2026-11-08):
//! - *Add*: a worksheet part of a dimension `A1`, one sheet view, the first worksheet's sheet
//!   format, empty sheet data and the page margins 0.7/0.7/0.75/0.75/0.3/0.3; the next
//!   `sheetId`; defined names' `localSheetId` from the new sheet's place on moved up one; the
//!   active sheet stays the one it was.
//! - *Rename*: every formula, defined name, rule, validation (`x14` too), chart reference,
//!   pivot cache source and table column formula naming the sheet names the new name; a
//!   hyperlink's location is left as it is and listed (`not_rewritten`); `docProps/app.xml`'s
//!   titles brought up to date.
//! - *Hide*: `state="hidden"`; hiding the active sheet makes the next visible sheet to its
//!   right active and selected, else the one to its left; the last visible sheet is never
//!   hidden.
//! - *Delete* and *Clear All*: see [`delete_sheet`]'s and [`clear_sheet`]'s modules.
//! - *Names*: 1 to 31 characters, none of `: \ / ? * [ ]`, not starting or ending with `'`,
//!   unique as Excel compares names; control characters and text reading as an `_xHHHH_`
//!   escape refused.
//!
//! A workbook whose structure is locked refuses them; the host's write policy must cover the
//! sheet whole.
//!
//! Must not: name a cell's value or a formula's text in a change or a refusal.

mod clear;
mod delete;
mod protect;
pub mod sites;

pub use clear::clear_sheet;
pub use delete::{delete_sheet, referents, tables_on};
pub use protect::{protect_sheet, unprotect_sheet};

use crate::address::quote_sheet;
use crate::book::{fold_name, SheetEntry};
use crate::formula::sheets::{read_prefix, rename};
use crate::items::is;
use crate::policy::Allowed;
use crate::{SheetsError, Workbook};
use ooxml_opc::write::{unused_name, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::py_int;
use ooxml_xml::{Element, Node};
use sites::{rewritten, sites, Site, SiteKind};
use std::sync::Arc;

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_WORKSHEET: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
const CT_WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const APP: &str = "docProps/app.xml";
const VT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";

/// CT_Worksheet's children in order (ECMA-376 Part 1, §18.3.1.99).
pub const WORKSHEET_ORDER: [&str; 39] = [
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// A sheet's states (`ST_SheetState`, ECMA-376 Part 1, §18.18.68).
pub const STATES: [&str; 3] = ["visible", "hidden", "veryHidden"];
/// The longest sheet name Excel takes (measured: 31 characters).
pub const MAX_NAME: usize = 31;
/// Characters Excel refuses in a sheet name (measured).
const FORBIDDEN: &str = ":\\/?*[]";

/// Something that refers to a sheet: its kind and where, by address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Referent {
    /// `formula`, `name`, `conditional_format`, `validation`, `chart`, `pivot_cache`,
    /// `table_formula`, `hyperlink`, `sparkline`.
    pub kind: &'static str,
    /// Where (`Totals!B6`, a defined name, a chart's sheet and part).
    pub address: String,
}

/// What a sheet operation did (0.1's `SheetChange`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SheetChange {
    /// `add`, `rename`, `state`.
    pub action: &'static str,
    /// The sheet's name as stored (after a rename, its new one).
    pub sheet: String,
    /// Its `sheetId`.
    pub id: Option<i64>,
    /// False for an operation found already done (`note` says what).
    pub changed: bool,
    /// The referents written anew.
    pub rewritten: Vec<Referent>,
    /// The referents Excel leaves as they were (hyperlinks), now naming no sheet.
    pub not_rewritten: Vec<Referent>,
    /// What went with it.
    pub removed: Vec<String>,
    /// How many cells a clear removed.
    pub cells: usize,
    /// What an operation found already done says.
    pub note: Option<String>,
}

/// An operation's outcome: what it did, and the package it leaves (`None`: nothing changed).
#[derive(Debug, Clone)]
pub struct Managed {
    /// What it did.
    pub change: SheetChange,
    /// The package after it.
    pub package: Option<Package>,
}

/// A sheet operation refused (0.1's `SheetError`, or its `EditError` for `strict`): its
/// code, detail and the sheet's address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetError {
    /// 0.1's code (`bad_sheet_name`, `sheet_exists`, `bad_index`, `structure_locked`,
    /// `not_writable`, `last_visible`, `strict`).
    pub code: &'static str,
    /// What 0.1 says after the code's words.
    pub detail: Option<String>,
    /// The sheet concerned, as an address (`'Q3 sales'!`); for `referred`, each referent's.
    pub addresses: Vec<String>,
    /// What refers to the sheet (`referred`), every one.
    pub referents: Vec<Referent>,
}

/// What a refusal or an unreadable part is.
#[derive(Debug)]
pub enum Refused {
    /// The operation refused.
    Sheet(SheetError),
    /// A part that cannot be read.
    Unreadable(SheetsError),
}

impl From<SheetsError> for Refused {
    fn from(error: SheetsError) -> Refused {
        Refused::Unreadable(error)
    }
}

impl From<ooxml_opc::OpcError> for Refused {
    fn from(error: ooxml_opc::OpcError) -> Refused {
        Refused::Unreadable(error.into())
    }
}

fn refused(code: &'static str, detail: impl Into<Option<String>>) -> Refused {
    Refused::Sheet(SheetError {
        code,
        detail: detail.into(),
        addresses: Vec::new(),
        referents: Vec::new(),
    })
}

/// Why `name` cannot name a sheet of `book`, each as a short reason; empty when it can.
/// `keep`: the sheet being renamed (its place), whose own name is no clash.
#[must_use]
pub fn name_problems(book: &Workbook, name: &str, keep: Option<usize>) -> Vec<String> {
    let mut problems = Vec::new();
    if name.is_empty() {
        problems.push("a sheet's name is never empty".to_owned());
    }
    let count = name.chars().count();
    if count > MAX_NAME {
        problems.push(format!("{count} characters; a sheet's name has at most {MAX_NAME}"));
    }
    let mut bad: Vec<char> = name.chars().filter(|c| FORBIDDEN.contains(*c)).collect();
    bad.sort_unstable();
    bad.dedup();
    if !bad.is_empty() {
        let listed: Vec<String> = bad.iter().map(char::to_string).collect();
        problems.push(format!("Excel refuses {} in a sheet's name", listed.join(" ")));
    }
    if name.starts_with('\'') || name.ends_with('\'') {
        problems.push("a sheet's name does not start or end with '".to_owned());
    }
    if name
        .chars()
        .any(|c| u32::from(c) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}')
    {
        problems.push("a sheet's name holds no control characters (line breaks, tabs)".to_owned());
    }
    if escape_like(name) {
        problems.push("text that reads as an _xHHHH_ escape (as _x0041_) is not written in a sheet's name".to_owned());
    }
    if problems.is_empty() {
        let key = fold_name(name);
        let clash = book
            .sheets()
            .iter()
            .enumerate()
            .find(|(i, s)| Some(*i) != keep && fold_name(s.stored_name()) == key);
        if let Some((_, sheet)) = clash {
            problems.push(format!(
                "the workbook has a sheet {} already, which Excel takes for the same name",
                py_repr(sheet.stored_name())
            ));
        }
    }
    problems
}

/// Whether `name` holds `_xHHHH_`.
fn escape_like(name: &str) -> bool {
    let chars: Vec<char> = name.chars().collect();
    chars
        .windows(7)
        .any(|w| matches!(w, ['_', 'x', a, b, c, d, '_'] if [a, b, c, d].iter().all(|h| h.is_ascii_hexdigit())))
}

/// Python's `repr` of a string, as 0.1's messages quote a name.
fn py_repr(text: &str) -> String {
    ooxml_base::pyfmt::repr_str(text)
}

fn check_name(book: &Workbook, name: &str, keep: Option<usize>) -> Result<(), Refused> {
    let problems = name_problems(book, name, keep);
    let Some(first) = problems.first() else {
        return Ok(());
    };
    let code = if first.starts_with("the workbook has") {
        "sheet_exists"
    } else {
        "bad_sheet_name"
    };
    Err(refused(code, problems.join("; ")))
}

/// The refusals every operation shares (0.1's `_guard`): a strict workbook, a locked
/// structure (where `structure`: a clear changes none), the host's policies (`allowed`) not
/// covering the sheet whole.
fn guard(
    book: &Workbook,
    sheet: Option<&SheetEntry>,
    allowed: Option<&Allowed>,
    structure: bool,
) -> Result<(), Refused> {
    if book.strict() {
        return Err(refused("strict", None));
    }
    let locked = book
        .root()
        .child_elements()
        .find(|e| is(e, "workbookProtection"))
        .and_then(|p| p.attribute(None, "lockStructure"))
        .is_some_and(|v| matches!(v.trim_matches(ooxml_xml::view::py_space), "1" | "true"));
    if structure && locked {
        return Err(refused(
            "structure_locked",
            "the workbook's structure is protected (workbookProtection lockStructure): its sheets are not added, \
             deleted, renamed or hidden"
                .to_owned(),
        ));
    }
    if let (Some(sheet), Some(allowed)) = (sheet, allowed) {
        if !sheet.part.as_deref().is_some_and(|p| allowed.covers(p)) {
            let address = format!("{}!", quote_sheet(sheet.stored_name()).unwrap_or_default());
            return Err(Refused::Sheet(SheetError {
                code: "not_writable",
                detail: Some(format!(
                    "the host's write policy does not cover the sheet {} whole",
                    py_repr(sheet.stored_name())
                )),
                addresses: vec![address],
                referents: Vec::new(),
            }));
        }
    }
    Ok(())
}

/// The workbook part's root, opened for changes.
fn opened(package: &Package, part: &str) -> Result<(ooxml_xml::Tree, Owned), Refused> {
    let tree = package.tree(part)?.ok_or(SheetsError::NotAWorkbook)?;
    let root = Owned::open(tree.root());
    Ok((tree, root))
}

/// The place of the first child of `owned` that is SpreadsheetML's `local`.
fn place_of(owned: &Owned, local: &str) -> Option<usize> {
    (0..owned.len()).find(|i| owned.name_at(*i).is_some_and(|n| n.is(Some(crate::SML_NS), local)))
}

/// The places of the children of `owned` that are SpreadsheetML's `local`.
fn places_of(owned: &Owned, local: &str) -> Vec<usize> {
    (0..owned.len())
        .filter(|i| owned.name_at(*i).is_some_and(|n| n.is(Some(crate::SML_NS), local)))
        .collect()
}

/// An attribute read as 0.1's `_int_attr` reads it (`default` when it is no number).
fn int_attr(owned: &Owned, name: &str, default: i64) -> i64 {
    owned.attr(name).map_or(default, |v| py_int(v).unwrap_or(default))
}

/// Defined names' `localSheetId` from `index` on moved by `delta` (0.1's `_shift_locals`).
fn shift_locals(root: &mut Owned, index: i64, delta: i64) {
    let Some(holder) = place_of(root, "definedNames").and_then(|p| root.at(p)) else {
        return;
    };
    for place in places_of(holder, "definedName") {
        let Some(node) = holder.at(place) else { continue };
        if node.attr("localSheetId").is_some() && int_attr(node, "localSheetId", 0) >= index {
            let moved = int_attr(node, "localSheetId", 0) + delta;
            node.set_attr("localSheetId", &moved.to_string());
        }
    }
}

/// The workbook views, each opened in turn.
fn views(root: &mut Owned, mut each: impl FnMut(&mut Owned)) {
    let Some(holder) = place_of(root, "bookViews").and_then(|p| root.at(p)) else {
        return;
    };
    for place in places_of(holder, "workbookView") {
        if let Some(view) = holder.at(place) {
            each(view);
        }
    }
}

/// Add an empty worksheet called `name` at `index` (0 the first tab; `None` the end), as
/// Excel makes one; the active sheet stays the one it was.
///
/// # Errors
/// `bad_sheet_name`, `sheet_exists`, `bad_index`, a locked structure, a strict workbook; a
/// part that cannot be read.
pub fn add_sheet(book: &Workbook, name: &str, index: Option<usize>) -> Result<Managed, Refused> {
    guard(book, None, None, true)?;
    check_name(book, name, None)?;
    let count = book.sheets().len();
    let index = index.unwrap_or(count);
    if index > count {
        return Err(refused(
            "bad_index",
            format!("a sheet's place is 0 to {count} (the end)"),
        ));
    }
    let package = book.package();
    let part = unused_name(package, "xl/worksheets/sheet{n}.xml");
    let mut out = package.with_bytes(&part, Arc::from(new_sheet_xml(book)?.into_bytes()));
    out = with_override(&out, &part, CT_WORKSHEET)?;
    let (made, rel_id) = with_relationship(&out, book.part(), REL_WORKSHEET, &part)?;
    out = made;
    let (tree, mut root) = opened(&out, book.part())?;
    let sheet_id = book.sheets().iter().map(|s| s.id.unwrap_or(0)).max().unwrap_or(0) + 1;
    let r_prefix = tree
        .root()
        .namespaces()
        .iter()
        .find(|d| &*d.uri == NS_R)
        .and_then(|d| d.prefix.as_deref().map(str::to_owned));
    if let Some(holder_at) = place_of(&root, "sheets") {
        let holder = root.at(holder_at).ok_or(SheetsError::NotAWorkbook)?;
        let nodes = places_of(holder, "sheet");
        let mut node = Owned::like(holder.name(), "sheet")
            .with_attr("name", name)
            .with_attr("sheetId", &sheet_id.to_string());
        node = match &r_prefix {
            Some(prefix) => node.with_ns_attr((prefix, NS_R), "id", &rel_id),
            None => node.declaring("ns0", NS_R).with_ns_attr(("ns0", NS_R), "id", &rel_id),
        };
        let tail = nodes.first().map(|first| holder.tail(*first)).filter(|t| !t.is_empty());
        let at = nodes.get(index).copied().unwrap_or(holder.len());
        holder.insert(at, node);
        if let Some(tail) = tail {
            holder.insert_text(at + 1, &tail);
        }
    }
    let index = i64::try_from(index).unwrap_or(i64::MAX);
    shift_locals(&mut root, index, 1);
    views(&mut root, |view| {
        for attr in ["activeTab", "firstSheet"] {
            if view.attr(attr).is_some() && int_attr(view, attr, 0) >= index {
                let moved = int_attr(view, attr, 0) + 1;
                view.set_attr(attr, &moved.to_string());
            }
        }
    });
    out = out.with_tree(book.part(), tree.with_root(Arc::new(root.close())))?;
    Ok(Managed {
        change: SheetChange {
            action: "add",
            sheet: name.to_owned(),
            id: Some(sheet_id),
            changed: true,
            ..SheetChange::default()
        },
        package: Some(out),
    })
}

/// A new worksheet's part, as Excel writes one: the first worksheet's sheet format.
fn new_sheet_xml(book: &Workbook) -> Result<String, Refused> {
    let mut format = String::new();
    let first = book
        .sheets()
        .iter()
        .find(|s| s.kind.as_deref() == Some("worksheet") && s.part.is_some());
    if let Some(part) = first.and_then(|s| s.part.as_deref()) {
        if let Some(tree) = book.package().tree(part)? {
            let node = tree.root().child_elements().find(|e| is(e, "sheetFormatPr"));
            if let Some(node) = node.filter(|n| n.attribute(None, "defaultRowHeight").is_some_and(|v| !v.is_empty())) {
                let attrs: String = ["baseColWidth", "defaultRowHeight"]
                    .iter()
                    .filter_map(|a| node.attribute(None, a).map(|v| format!(" {a}=\"{v}\"")))
                    .collect();
                format = format!("<sheetFormatPr{attrs}/>");
            }
        }
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<worksheet xmlns=\"{}\" xmlns:r=\"{NS_R}\">\
         <dimension ref=\"A1\"/><sheetViews><sheetView workbookViewId=\"0\"/></sheetViews>{format}<sheetData/>\
         <pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/>\
         </worksheet>",
        crate::SML_NS
    ))
}

/// Call the sheet at `which` `name`, every reference to it rewritten as Excel rewrites it.
/// The same name, as stored: nothing to do.
///
/// # Errors
/// A name Excel refuses or another sheet has, a locked structure, a strict workbook, a sheet
/// `allowed` does not cover whole; a part that cannot be read.
pub fn rename_sheet(book: &Workbook, which: usize, name: &str, allowed: Option<&Allowed>) -> Result<Managed, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    let old = sheet.stored_name().to_owned();
    if name == old {
        return Ok(unchanged("rename", sheet, "the sheet has that name"));
    }
    guard(book, Some(sheet), allowed, true)?;
    check_name(book, name, Some(which))?;
    let mut changes: Vec<(&Site, String)> = Vec::new();
    let mut done: Vec<Referent> = Vec::new();
    let mut stale: Vec<Referent> = Vec::new();
    let found = sites(book, &[old.as_str()])?;
    for site in &found {
        let kind = site.kind.as_str();
        match site.kind {
            SiteKind::Hyperlink => {
                if location_names(&site.text, &old) {
                    stale.push(Referent {
                        kind,
                        address: site.address.clone(),
                    });
                }
            }
            SiteKind::PivotCache => {
                if fold_name(&site.text) == fold_name(&old) {
                    changes.push((site, name.to_owned()));
                    done.push(Referent {
                        kind,
                        address: site.address.clone(),
                    });
                }
            }
            _ => {
                if let Some(text) = rename(&site.text, &old, name) {
                    changes.push((site, text));
                    done.push(Referent {
                        kind,
                        address: renamed_address(&site.address, &old, name),
                    });
                }
            }
        }
    }
    let mut out = rewritten(book.package(), &changes)?;
    let (tree, mut root) = opened(&out, book.part())?;
    if let Some(holder) = place_of(&root, "sheets").and_then(|p| root.at(p)) {
        if let Some(node) = places_of(holder, "sheet")
            .get(which)
            .copied()
            .and_then(|p| holder.at(p))
        {
            node.set_attr("name", name);
        }
    }
    out = out.with_tree(book.part(), tree.with_root(Arc::new(root.close())))?;
    out = renamed_in_app(out, &old, name)?;
    let mut seen = std::collections::HashSet::new();
    done.retain(|r| seen.insert(r.clone()));
    Ok(Managed {
        change: SheetChange {
            action: "rename",
            sheet: name.to_owned(),
            id: sheet.id,
            changed: true,
            rewritten: done,
            not_rewritten: stale,
            ..SheetChange::default()
        },
        package: Some(out),
    })
}

fn unchanged(action: &'static str, sheet: &SheetEntry, note: &str) -> Managed {
    Managed {
        change: SheetChange {
            action,
            sheet: sheet.stored_name().to_owned(),
            id: sheet.id,
            changed: false,
            note: Some(note.to_owned()),
            ..SheetChange::default()
        },
        package: None,
    }
}

/// Whether a hyperlink's location (`Lists!A1`, `'Q3 sales'!B2`) names the sheet `name`.
#[must_use]
pub fn location_names(location: &str, name: &str) -> bool {
    let Some((prefix, _)) = location.rsplit_once('!') else {
        return false;
    };
    read_prefix(&format!("{prefix}!")).is_some_and(|p| fold_name(&p.first) == fold_name(name))
}

/// A referent's address on the renamed sheet, named as it is now.
fn renamed_address(address: &str, old: &str, new: &str) -> String {
    let prefix = format!("{}!", quote_sheet(old).unwrap_or_default());
    match address.strip_prefix(&prefix) {
        Some(rest) => format!("{}!{rest}", quote_sheet(new).unwrap_or_default()),
        None => address.to_owned(),
    }
}

/// `docProps/app.xml`'s titles brought up to date: the sheet's own entry and the names local
/// to it (`Lists!Local`), as Excel writes them on a rename.
fn renamed_in_app(package: Package, old: &str, new: &str) -> Result<Package, Refused> {
    if !package.has_part(APP) {
        return Ok(package);
    }
    let Ok(Some(tree)) = package.tree(APP) else {
        return Ok(package);
    };
    let mut changes: Vec<(Vec<usize>, String)> = Vec::new();
    collect_titles(tree.root(), &mut Vec::new(), old, new, &mut changes);
    if changes.is_empty() {
        return Ok(package);
    }
    let mut root = Owned::open(tree.root());
    for (path, text) in changes {
        if let Some(node) = path.iter().try_fold(&mut root, |node, place| node.at(*place)) {
            node.set_text(&text);
        }
    }
    Ok(package.with_tree(APP, tree.with_root(Arc::new(root.close())))?)
}

fn collect_titles(element: &Element, path: &mut Vec<usize>, old: &str, new: &str, out: &mut Vec<(Vec<usize>, String)>) {
    if element.name().is(Some(VT), "lpstr") {
        let text: String = element
            .children()
            .iter()
            .map_while(|n| match n {
                Node::Text(t) => Some(t.to_string()),
                _ => None,
            })
            .collect();
        if text == old {
            out.push((path.clone(), new.to_owned()));
        } else if let Some((prefix, rest)) = text.rsplit_once('!') {
            let read = read_prefix(&format!("{prefix}!"));
            if read.is_some_and(|r| r.last.is_none() && r.first == old) {
                out.push((path.clone(), format!("{}!{rest}", quote_sheet(new).unwrap_or_default())));
            }
        }
    }
    for (place, node) in element.children().iter().enumerate() {
        if let Node::Element(child) = node {
            path.push(place);
            collect_titles(child, path, old, new, out);
            path.pop();
        }
    }
}

/// Show or hide the sheet at `which`: `state` one of [`STATES`]. Already so: nothing to do.
///
/// # Errors
/// `bad_state`, hiding the last visible sheet (`last_visible`), a locked structure, a strict
/// workbook, a sheet `allowed` does not cover whole; a part that cannot be read.
pub fn set_sheet_state(
    book: &Workbook,
    which: usize,
    state: &str,
    allowed: Option<&Allowed>,
) -> Result<Managed, Refused> {
    if !STATES.contains(&state) {
        return Err(refused(
            "bad_state",
            format!("a sheet's state is one of {}", STATES.join(", ")),
        ));
    }
    let sheets = book.sheets();
    let sheet = sheets.get(which).ok_or(SheetsError::NotAWorkbook)?;
    if !listed(book.root(), which) {
        // 0.1 finds the sheet's node by the transitional namespace before its guards: a
        // strict workbook's is not found
        return Err(refused(
            "no_sheet",
            format!("no sheet {}", py_repr(sheet.stored_name())),
        ));
    }
    if sheet.state == state {
        return Ok(unchanged("state", sheet, &format!("the sheet is {state}")));
    }
    guard(book, Some(sheet), allowed, true)?;
    let states: Vec<&str> = sheets.iter().map(|s| s.state.as_str()).collect();
    if state != "visible" {
        let visible: Vec<usize> = (0..states.len())
            .filter(|i| states.get(*i) == Some(&"visible"))
            .collect();
        if visible == [which] {
            return Err(refused(
                "last_visible",
                "a workbook shows at least one sheet: show another first".to_owned(),
            ));
        }
    }
    let mut out = book.package().clone();
    let (tree, mut root) = opened(&out, book.part())?;
    let r_prefix = r_id_prefix(tree.root(), which);
    let mut selection = None;
    if state != "visible" && sheet.state == "visible" {
        selection = Some(moved_views(&mut root, &states, which, false));
    }
    if let Some(holder) = place_of(&root, "sheets").and_then(|p| root.at(p)) {
        if let Some(node) = places_of(holder, "sheet")
            .get(which)
            .copied()
            .and_then(|p| holder.at(p))
        {
            if state == "visible" {
                node.remove_attr("state");
            } else {
                node.set_attr("state", state);
                // the attribute after name and sheetId, before r:id, as Excel writes it
                if let Some((prefix, id)) = &r_prefix {
                    node.remove_ns_attr(NS_R, "id");
                    node.set_ns_attr((prefix, NS_R), "id", id);
                }
            }
        }
    }
    out = out.with_tree(book.part(), tree.with_root(Arc::new(root.close())))?;
    if let Some(target) = selection {
        out = selected(book, out, target, which)?;
    }
    Ok(Managed {
        change: SheetChange {
            action: "state",
            sheet: sheet.stored_name().to_owned(),
            id: sheet.id,
            changed: true,
            ..SheetChange::default()
        },
        package: Some(out),
    })
}

/// Whether the workbook part's `root` lists a sheet node at `which` (transitional).
fn listed(root: &Element, which: usize) -> bool {
    root.child_elements()
        .find(|e| is(e, "sheets"))
        .is_some_and(|h| h.child_elements().filter(|e| is(e, "sheet")).nth(which).is_some())
}

/// The `r:id` of the sheet at `which` in the workbook part's `root`: its prefix and value.
fn r_id_prefix(root: &Element, which: usize) -> Option<(String, String)> {
    let holder = root.child_elements().find(|e| is(e, "sheets"))?;
    let node = holder.child_elements().filter(|e| is(e, "sheet")).nth(which)?;
    let found = node.attributes().iter().find(|a| a.name.is(Some(NS_R), "id"))?;
    Some((found.name.prefix().unwrap_or("r").to_owned(), found.value.to_string()))
}

/// The workbook views' active and first tab once the sheet at `index` is hidden, or goes
/// (`removing`), as Excel moves them (0.1's `_move_views`): the sheet now active, if one moved
/// (its place before a removal).
fn moved_views(root: &mut Owned, states: &[&str], index: usize, removing: bool) -> Option<usize> {
    let mut target = None;
    let index = i64::try_from(index).unwrap_or(i64::MAX);
    views(root, |view| {
        let active = int_attr(view, "activeTab", 0);
        if active == index {
            target = next_visible(states, index);
            let mut new = target.and_then(|t| i64::try_from(t).ok()).unwrap_or(0);
            if removing && new > index {
                new -= 1;
            }
            if new == 0 {
                view.remove_attr("activeTab");
            } else {
                view.set_attr("activeTab", &new.to_string());
            }
        } else if removing && active > index {
            view.set_attr("activeTab", &(active - 1).to_string());
        }
        if view.attr("firstSheet").is_some() {
            let first = int_attr(view, "firstSheet", 0);
            if removing && first > index {
                view.set_attr("firstSheet", &(first - 1).to_string());
            } else if first == index {
                view.remove_attr("firstSheet");
            }
        }
    });
    target
}

/// The visible sheet to the right of `index`, else to its left (measured).
fn next_visible(states: &[&str], index: i64) -> Option<usize> {
    let index = usize::try_from(index).ok()?;
    (index + 1..states.len())
        .chain((0..index).rev())
        .find(|i| states.get(*i) == Some(&"visible"))
}

/// `package` with the sheet at `target` the selected tab and the one at `exclude` not (0.1's
/// `_select`).
fn selected(book: &Workbook, mut package: Package, target: Option<usize>, exclude: usize) -> Result<Package, Refused> {
    for (i, sheet) in book.sheets().iter().enumerate() {
        if Some(i) != target && i != exclude {
            continue;
        }
        let Some(part) = sheet.part.as_deref().filter(|p| package.has_part(p)) else {
            continue;
        };
        let Some(tree) = package.tree(part)? else { continue };
        let mut root = Owned::open(tree.root());
        let views_at = place_of(&root, "sheetViews");
        let has_view = views_at
            .and_then(|p| root.read(p))
            .is_some_and(|v| v.child_elements().any(|e| is(e, "sheetView")));
        let is_target = Some(i) == target;
        if !has_view && !is_target {
            continue;
        }
        let views_at = match views_at {
            Some(at) => at,
            None => {
                let views = Owned::like(root.name(), "sheetViews");
                let at = ordered_place(&root, "sheetViews");
                root.insert(at, views);
                at
            }
        };
        let views = root.at(views_at).ok_or(SheetsError::NotAWorkbook)?;
        let view = match place_of(views, "sheetView") {
            Some(at) => views.at(at).ok_or(SheetsError::NotAWorkbook)?,
            None => views.put(
                usize::MAX,
                Owned::like(views.name(), "sheetView").with_attr("workbookViewId", "0"),
            ),
        };
        let changed = if is_target {
            let on = matches!(view.attr("tabSelected"), Some("1" | "true"));
            if !on {
                view.set_attr("tabSelected", "1");
            }
            !on
        } else if view.attr("tabSelected").is_some() {
            view.remove_attr("tabSelected");
            true
        } else {
            false
        };
        if changed || !has_view {
            package = package.with_tree(part, tree.with_root(Arc::new(root.close())))?;
        }
    }
    Ok(package)
}

/// Where a new child named `local` goes among a worksheet root's children, as 0.1's `placed`:
/// before the first child CT_Worksheet ranks after it (others passed over), else last.
fn ordered_place(root: &Owned, local: &str) -> usize {
    let rank = |name: &str| WORKSHEET_ORDER.iter().position(|n| *n == name);
    let own = rank(local).unwrap_or(usize::MAX);
    (0..root.len())
        .find(|i| root.name_at(*i).and_then(|n| rank(n.local())).is_some_and(|r| r > own))
        .unwrap_or(root.len())
}

#[cfg(test)]
mod tests;
