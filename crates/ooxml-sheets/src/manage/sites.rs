//! Owns: every formula a workbook's package holds that may name a sheet or a table
//! (xlsx-agent 0.1.43's `edit/sheets.py` `_sites`), found ([`sites`]) and written anew
//! ([`rewritten`]): defined names; on each worksheet its cells' formulas, conditional
//! formats, data validations, hyperlinks' locations and the `x14` extensions' formulas; the
//! tables' column formulas; the charts' references (`c:f`); the pivot caches' source sheets.
//! Each is named by kind and address, never by its text in a reply.
//!
//! A part is read only when its bytes hold one of the words asked for (0.1's `_mentions`),
//! the defined names always.
//!
//! Must not: decide what a site's new text is (the sheet operations do).

use crate::address::quote_sheet;
use crate::items::{is, local};
use crate::{SheetsError, Workbook, SML_NS};
use ooxml_base::pystr::py_int;
use ooxml_opc::release::relationship_sources;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Node};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a site is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteKind {
    /// A defined name.
    Name,
    /// A cell's formula (or an extension's formula of no known kind).
    Formula,
    /// A conditional format's rule.
    ConditionalFormat,
    /// A data validation.
    Validation,
    /// A sparkline's range.
    Sparkline,
    /// A hyperlink's location.
    Hyperlink,
    /// A chart's reference.
    Chart,
    /// A pivot cache's source sheet.
    PivotCache,
    /// A table column's calculated or totals formula.
    TableFormula,
}

impl SiteKind {
    /// The kind as 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            SiteKind::Name => "name",
            SiteKind::Formula => "formula",
            SiteKind::ConditionalFormat => "conditional_format",
            SiteKind::Validation => "validation",
            SiteKind::Sparkline => "sparkline",
            SiteKind::Hyperlink => "hyperlink",
            SiteKind::Chart => "chart",
            SiteKind::PivotCache => "pivot_cache",
            SiteKind::TableFormula => "table_formula",
        }
    }
}

/// A formula held somewhere in the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// What it is.
    pub kind: SiteKind,
    /// Where, by address (`Totals!B6`, a defined name, `Stock!C10:C200`, a chart's sheet and
    /// part, a pivot cache's part, `t:Rates[Tax]`).
    pub address: String,
    /// Its part.
    pub part: String,
    /// Its element's place, child by child from the part's root.
    pub path: Vec<usize>,
    /// The attribute holding it (`location`, `sheet`); `None`: the element's text.
    pub attr: Option<&'static str>,
    /// Its text.
    pub text: String,
    /// A defined name's `localSheetId`, as written.
    pub local_sheet: Option<String>,
}

/// Every site of `book`'s package that may name one of `words` (sheet or table names), in
/// 0.1's order: the defined names, each worksheet's sites and then its tables', the charts'
/// and pivot caches' in the package's order.
///
/// # Errors
/// A part that cannot be read.
pub fn sites(book: &Workbook, words: &[&str]) -> Result<Vec<Site>, SheetsError> {
    let package = book.package();
    let mut out = Vec::new();
    names(book, &mut out);
    for sheet in book.sheets() {
        let Some(part) = sheet.part.as_deref().filter(|_| sheet.holds_cells()) else {
            continue;
        };
        let label = quote_sheet(sheet.stored_name()).unwrap_or_default();
        if mentions(package.read(part)?.as_deref(), words) {
            if let Some(tree) = package.tree(part)? {
                sheet_sites(tree.root(), part, &label, &mut out);
            }
        }
        for rel in package.relationships(part)?.iter() {
            let Some(target) = rel
                .target_part
                .as_deref()
                .filter(|t| !rel.external && package.has_part(t))
            else {
                continue;
            };
            if rel.rel_type.ends_with("/table") && mentions(package.read(target)?.as_deref(), words) {
                if let Some(tree) = package.tree(target)? {
                    table_sites(tree.root(), target, &mut out);
                }
            }
        }
    }
    let types = package.content_types()?;
    for part in package.part_names() {
        let kind = types.of(&part).unwrap_or_default();
        let chart = kind.ends_with("drawingml.chart+xml") || kind.ends_with("chartex+xml");
        let cache = kind.ends_with("pivotCacheDefinition+xml");
        if !(chart || cache) || !mentions(package.read(&part)?.as_deref(), words) {
            continue;
        }
        let Some(tree) = package.tree(&part)? else { continue };
        if chart {
            let label = chart_label(book, &part);
            walk(tree.root(), &mut Vec::new(), &mut Vec::new(), &mut |e, path, _| {
                if local(e) == "f" {
                    out.push(site(SiteKind::Chart, label.clone(), &part, path, None, text_of(e)));
                }
            });
        } else {
            walk(tree.root(), &mut Vec::new(), &mut Vec::new(), &mut |e, path, _| {
                if is(e, "worksheetSource") {
                    if let Some(sheet) = e.attribute(None, "sheet") {
                        out.push(site(
                            SiteKind::PivotCache,
                            part.clone(),
                            &part,
                            path,
                            Some("sheet"),
                            sheet.into(),
                        ));
                    }
                }
            });
        }
    }
    Ok(out)
}

/// `package` with each site of `changes` holding its new text (the parts written anew).
///
/// # Errors
/// A part that cannot be read.
pub fn rewritten(package: &Package, changes: &[(&Site, String)]) -> Result<Package, SheetsError> {
    let mut by_part: BTreeMap<&str, Vec<(&Site, &str)>> = BTreeMap::new();
    for (site, text) in changes {
        by_part.entry(site.part.as_str()).or_default().push((site, text));
    }
    let mut out = package.clone();
    for (part, found) in by_part {
        let Some(tree) = out.tree(part)? else { continue };
        let mut root = Owned::open(tree.root());
        for (site, text) in found {
            let Some(node) = site.path.iter().try_fold(&mut root, |node, place| node.at(*place)) else {
                continue;
            };
            match site.attr {
                Some(attr) => node.set_attr(attr, text),
                None => node.set_text(text),
            }
        }
        out = out.with_tree(part, tree.with_root(Arc::new(root.close())))?;
    }
    Ok(out)
}

/// Whether `data` holds any of `words`, case aside (ASCII in the bytes, as Python's
/// `bytes.lower`), a `'` doubled or not: a cheap test before a part is parsed.
pub(crate) fn mentions(data: Option<&[u8]>, words: &[&str]) -> bool {
    let Some(data) = data.filter(|d| !d.is_empty()) else {
        return false;
    };
    let lowered = data.to_ascii_lowercase();
    words.iter().any(|word| {
        let word = word.to_lowercase();
        [word.clone(), word.replace('\'', "''")]
            .iter()
            .any(|form| contains(&lowered, form.as_bytes()))
    })
}

fn contains(data: &[u8], form: &[u8]) -> bool {
    form.is_empty() || data.windows(form.len()).any(|w| w == form)
}

fn site(kind: SiteKind, address: String, part: &str, path: &[usize], attr: Option<&'static str>, text: String) -> Site {
    Site {
        kind,
        address,
        part: part.to_owned(),
        path: path.to_vec(),
        attr,
        text,
        local_sheet: None,
    }
}

/// lxml's `.text`: the text before the first child node.
fn text_of(element: &Element) -> String {
    let mut out = String::new();
    for node in element.children().iter() {
        match node {
            Node::Text(text) => out.push_str(text),
            _ => break,
        }
    }
    out
}

/// Each element below `element` (itself too) in document order, with its path and its
/// ancestors (nearest last).
fn walk<'e>(
    element: &'e Element,
    path: &mut Vec<usize>,
    ancestors: &mut Vec<&'e Element>,
    visit: &mut impl FnMut(&'e Element, &[usize], &[&'e Element]),
) {
    visit(element, path, ancestors);
    ancestors.push(element);
    for (place, node) in element.children().iter().enumerate() {
        if let Node::Element(child) = node {
            path.push(place);
            walk(child, path, ancestors, visit);
            path.pop();
        }
    }
    ancestors.pop();
}

/// The element children of `element` that are SpreadsheetML's `name`, with their places.
fn children<'e>(element: &'e Element, name: &'e str) -> impl Iterator<Item = (usize, &'e Arc<Element>)> + 'e {
    element
        .children()
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.as_element().map(|e| (i, e)))
        .filter(move |(_, e)| is(e, name))
}

/// The defined names: each labelled by its name, a local one by its sheet too.
fn names(book: &Workbook, out: &mut Vec<Site>) {
    let root = book.root();
    let order = book.sheets();
    if let Some((holder_at, holder)) = children(root, "definedNames").next() {
        for (at, node) in children(holder, "definedName") {
            let mut label = node.attribute(None, "name").unwrap_or_default().to_owned();
            let local_sheet = node.attribute(None, "localSheetId").map(str::to_owned);
            if let Some(index) = local_sheet.as_deref() {
                let index = py_int(index).unwrap_or(-1);
                if let Some(sheet) = usize::try_from(index).ok().and_then(|i| order.get(i)) {
                    let name = if sheet.stored_name().is_empty() {
                        "?"
                    } else {
                        sheet.stored_name()
                    };
                    label = format!("{}!{label}", quote_sheet(name).unwrap_or_default());
                }
            }
            out.push(Site {
                local_sheet,
                ..site(
                    SiteKind::Name,
                    label,
                    book.part(),
                    &[holder_at, at],
                    None,
                    text_of(node),
                )
            });
        }
    }
}

/// A worksheet's sites (0.1's `_sheet_sites`).
fn sheet_sites(root: &Element, part: &str, label: &str, out: &mut Vec<Site>) {
    for (at, data) in children(root, "sheetData").take(1) {
        walk(data, &mut vec![at], &mut Vec::new(), &mut |f, path, ancestors| {
            if !is(f, "f") {
                return;
            }
            let text = text_of(f);
            if text.is_empty() {
                return;
            }
            let shared = matches!(f.attribute(None, "t"), Some("shared" | "array"));
            let cell = ancestors
                .last()
                .and_then(|c| c.attribute(None, "r"))
                .filter(|r| !r.is_empty());
            let at = match f.attribute(None, "ref").filter(|r| shared && !r.is_empty()) {
                Some(range) => range,
                None => cell.unwrap_or("?"),
            };
            out.push(site(SiteKind::Formula, format!("{label}!{at}"), part, path, None, text));
        });
    }
    for (at, rules) in children(root, "conditionalFormatting") {
        let place = format!("{label}!{}", first_of(rules.attribute(None, "sqref")));
        walk(rules, &mut vec![at], &mut Vec::new(), &mut |e, path, _| {
            if is(e, "formula") {
                out.push(site(
                    SiteKind::ConditionalFormat,
                    place.clone(),
                    part,
                    path,
                    None,
                    text_of(e),
                ));
            }
        });
    }
    for (at, holder) in children(root, "dataValidations").take(1) {
        for (rule_at, rule) in holder.children().iter().enumerate() {
            let Node::Element(rule) = rule else { continue };
            let place = format!("{label}!{}", first_of(rule.attribute(None, "sqref")));
            for name in ["formula1", "formula2"] {
                if let Some((f_at, f)) = children(rule, name).next() {
                    let path = [at, rule_at, f_at];
                    out.push(site(SiteKind::Validation, place.clone(), part, &path, None, text_of(f)));
                }
            }
        }
    }
    for (at, links) in children(root, "hyperlinks").take(1) {
        for (link_at, link) in links.children().iter().enumerate() {
            let Node::Element(link) = link else { continue };
            if let Some(location) = link.attribute(None, "location").filter(|l| !l.is_empty()) {
                let place = format!(
                    "{label}!{}",
                    link.attribute(None, "ref").filter(|r| !r.is_empty()).unwrap_or("?")
                );
                let path = [at, link_at];
                out.push(site(
                    SiteKind::Hyperlink,
                    place,
                    part,
                    &path,
                    Some("location"),
                    location.into(),
                ));
            }
        }
    }
    for (at, extensions) in children(root, "extLst").take(1) {
        walk(extensions, &mut vec![at], &mut Vec::new(), &mut |f, path, ancestors| {
            if local(f) != "f" || f.name().is(Some(SML_NS), "f") {
                return;
            }
            let (kind, place) = ext_kind(ancestors);
            out.push(site(kind, format!("{label}!{place}"), part, path, None, text_of(f)));
        });
    }
}

/// The first range of a `sqref`, `?` for none.
fn first_of(sqref: Option<&str>) -> &str {
    sqref
        .and_then(|s| s.split(ooxml_base::pystr::py_space).find(|p| !p.is_empty()))
        .unwrap_or("?")
}

/// An extension formula's kind and the cells it applies to, from its ancestors (nearest
/// last; 0.1's `_ext_kind`).
fn ext_kind(ancestors: &[&Element]) -> (SiteKind, String) {
    let (mut kind, mut place) = (SiteKind::Formula, "?".to_owned());
    for parent in ancestors.iter().rev() {
        match local(parent) {
            "conditionalFormatting" | "cfRule" => kind = SiteKind::ConditionalFormat,
            "dataValidation" => kind = SiteKind::Validation,
            "sparkline" | "sparklineGroup" => kind = SiteKind::Sparkline,
            _ => {}
        }
        for child in parent.child_elements() {
            if local(child) == "sqref" {
                let text = text_of(child);
                if let Some(first) = text.split(ooxml_base::pystr::py_space).find(|p| !p.is_empty()) {
                    place = first.to_owned();
                }
            }
        }
        if place != "?" && kind != SiteKind::Formula {
            break;
        }
    }
    (kind, place)
}

/// A table's column formulas (0.1's `_table_sites`).
fn table_sites(root: &Element, part: &str, out: &mut Vec<Site>) {
    let name = [root.attribute(None, "displayName"), root.attribute(None, "name")]
        .into_iter()
        .flatten()
        .find(|n| !n.is_empty())
        .unwrap_or(part)
        .to_owned();
    walk(root, &mut Vec::new(), &mut Vec::new(), &mut |column, path, _| {
        if !is(column, "tableColumn") {
            return;
        }
        let column_name = column.attribute(None, "name").filter(|n| !n.is_empty()).unwrap_or("?");
        for local in ["calculatedColumnFormula", "totalsRowFormula"] {
            if let Some((at, f)) = children(column, local).next() {
                let text = text_of(f);
                if !text.is_empty() {
                    let mut path = path.to_vec();
                    path.push(at);
                    out.push(site(
                        SiteKind::TableFormula,
                        format!("t:{name}[{column_name}]"),
                        part,
                        &path,
                        None,
                        text,
                    ));
                }
            }
        }
    });
}

/// A chart's address: the sheet whose drawing holds it, and its part (0.1's `_chart_label`).
fn chart_label(book: &Workbook, part: &str) -> String {
    let package = book.package();
    let by_part = |p: &str| book.sheets().iter().find(|s| s.part.as_deref() == Some(p));
    let labelled =
        |sheet: &crate::book::SheetEntry| format!("{}!{part}", quote_sheet(sheet.stored_name()).unwrap_or_default());
    for (source, _) in relationship_sources(package, part) {
        for (owner, _) in relationship_sources(package, &source) {
            if let Some(sheet) = by_part(&owner) {
                return labelled(sheet);
            }
        }
        if let Some(sheet) = by_part(&source) {
            return labelled(sheet);
        }
    }
    part.to_owned()
}
