//! Owns: what a cell edit may change in a workbook, checked ([`outside_footprint`]), as
//! ooxml-edit 0.1's Python footprint check checked it: two packages of the same workbook --
//! before and after -- compared, and every difference outside the writer's footprint named:
//!
//! * the cells written: each cell's element; a row made for a cell (`r` and `spans` only), and
//!   a row left empty, removed;
//! * the sheet's bookkeeping: a row's `spans` and the `dimension`'s `ref`;
//! * shared strings: items appended at the end, items dropped (the others kept in their
//!   order: the table compacted as Excel saves it), and the root's `count` and `uniqueCount`;
//!   every shared-string cell is compared by the content of the item it names, so an item
//!   a cell not written uses cannot change, whatever its index;
//! * styles: number formats and cell formats appended (a `numFmts` made for the first), and
//!   their `count`;
//! * calculation: the calculation chain removed with its relationship and its content-type
//!   override; `calcPr fullCalcOnLoad` set to `1` (`calcPr` made for it).
//!
//! Elements are compared as canonical XML compares them: names, attributes in any order,
//! and content. Reports carry part names and cell addresses only, never a cell's text.
//!
//! Must not: change either package.

use crate::address::names::{cell_parts, column_number, number};
use crate::{SheetsError, SML_NS};
use ooxml_opc::name::normalize;
use ooxml_xml::{parse, Element, Limits as XmlLimits, Node};
use ooxml_zip::{Archive, Limits as ZipLimits};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

const PR: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

type Parts = BTreeMap<String, Vec<u8>>;

fn parts(data: &[u8]) -> Result<Parts, SheetsError> {
    let archive = Archive::read(Arc::from(data), &ZipLimits::default()).map_err(ooxml_opc::OpcError::from)?;
    let mut out = BTreeMap::new();
    for entry in archive.entries() {
        if entry.meta().is_dir() {
            continue;
        }
        let bytes = archive.read_entry(entry).map_err(ooxml_opc::OpcError::from)?;
        out.insert(entry.meta().name.trim_start_matches('/').to_owned(), bytes);
    }
    Ok(out)
}

fn tree(part: &str, bytes: &[u8]) -> Result<Arc<Element>, SheetsError> {
    let tree = parse(bytes, &XmlLimits::default()).map_err(|error| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })?;
    Ok(Arc::clone(tree.root()))
}

fn rels_path(part: &str) -> String {
    let (directory, name) = part.rsplit_once('/').unwrap_or(("", part));
    if directory.is_empty() {
        format!("_rels/{name}.rels")
    } else {
        format!("{directory}/_rels/{name}.rels")
    }
}

/// `target` of a relationship from `source`, as a part name.
fn resolve(source: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return normalize(absolute);
    }
    let directory = source.rsplit_once('/').map_or("", |(d, _)| d);
    normalize(&if directory.is_empty() {
        target.to_owned()
    } else {
        format!("{directory}/{target}")
    })
}

fn relationships(parts: &Parts, source: &str) -> Result<Vec<(String, String, Arc<Element>)>, SheetsError> {
    let path = rels_path(source);
    let Some(bytes) = parts.get(&path) else {
        return Ok(Vec::new());
    };
    let root = tree(&path, bytes)?;
    Ok(root
        .child_elements()
        .filter(|e| e.name().is(Some(PR), "Relationship"))
        .map(|e| {
            let target = resolve(source, e.attribute(None, "Target").unwrap_or_default());
            (
                e.attribute(None, "Type").unwrap_or_default().to_owned(),
                target,
                Arc::clone(e),
            )
        })
        .collect())
}

fn related(parts: &Parts, source: &str, kind: &str) -> Result<BTreeSet<String>, SheetsError> {
    Ok(relationships(parts, source)?
        .into_iter()
        .filter(|(t, _, _)| t == kind)
        .map(|(_, target, _)| target)
        .collect())
}

fn main_part(parts: &Parts) -> Result<Option<String>, SheetsError> {
    Ok(related(parts, "", &format!("{REL}officeDocument"))?.into_iter().next())
}

/// Each sheet's name to its part.
fn sheets(parts: &Parts, main: &str) -> Result<HashMap<String, String>, SheetsError> {
    let Some(bytes) = parts.get(main) else {
        return Ok(HashMap::new());
    };
    let root = tree(main, bytes)?;
    let rels: HashMap<String, String> = relationships(parts, main)?
        .into_iter()
        .filter_map(|(_, target, e)| e.attribute(None, "Id").map(|id| (id.to_owned(), target)))
        .collect();
    let mut out = HashMap::new();
    for holder in root.child_elements().filter(|e| e.name().is(Some(SML_NS), "sheets")) {
        for sheet in holder.child_elements().filter(|e| e.name().is(Some(SML_NS), "sheet")) {
            let id = sheet.attribute(Some(R), "id").unwrap_or_default();
            if let (Some(name), Some(part)) = (sheet.attribute(None, "name"), rels.get(id)) {
                out.insert(name.to_owned(), part.clone());
            }
        }
    }
    Ok(out)
}

/// An element's canonical form for comparison: its name, its attributes in any order, and
/// its content (adjoining text one run).
fn same(a: &Element, b: &Element) -> bool {
    if a.name().namespace() != b.name().namespace() || a.name().local() != b.name().local() {
        return false;
    }
    let attrs = |e: &Element| {
        let mut v: Vec<(Option<String>, String, String)> = e
            .attributes()
            .iter()
            .map(|x| {
                (
                    x.name.namespace().map(str::to_owned),
                    x.name.local().to_owned(),
                    x.value.to_string(),
                )
            })
            .collect();
        v.sort();
        v
    };
    if attrs(a) != attrs(b) {
        return false;
    }
    let content = |e: &Element| {
        let mut out: Vec<Result<Arc<Element>, String>> = Vec::new();
        for node in e.children() {
            match node {
                Node::Element(child) => out.push(Ok(Arc::clone(child))),
                Node::Text(t) => match out.last_mut() {
                    Some(Err(text)) => text.push_str(t),
                    _ => out.push(Err(t.to_string())),
                },
                other => out.push(Err(format!("{other:?}"))),
            }
        }
        out
    };
    let (x, y) = (content(a), content(b));
    x.len() == y.len()
        && x.iter().zip(&y).all(|pair| match pair {
            (Ok(p), Ok(q)) => same(p, q),
            (Err(p), Err(q)) => p == q,
            _ => false,
        })
}

fn attrs_without(e: &Element, ignore: &[&str]) -> Vec<(Option<String>, String, String)> {
    let mut v: Vec<_> = e
        .attributes()
        .iter()
        .filter(|a| !(a.name.namespace().is_none() && ignore.contains(&a.name.local())))
        .map(|x| {
            (
                x.name.namespace().map(str::to_owned),
                x.name.local().to_owned(),
                x.value.to_string(),
            )
        })
        .collect();
    v.sort();
    v
}

fn name_key(e: &Element) -> (Option<String>, String) {
    (e.name().namespace().map(str::to_owned), e.name().local().to_owned())
}

fn is_x(e: &Element, local: &str) -> bool {
    e.name().is(Some(SML_NS), local)
}

fn kids(e: &Element) -> Vec<Arc<Element>> {
    e.child_elements().cloned().collect()
}

fn position(reference: &str) -> Option<(u64, u64)> {
    let (letters, digits) = cell_parts(reference.trim())?;
    Some((number(digits), u64::from(column_number(letters))))
}

fn letters(column: u64) -> String {
    crate::address::column_letters(u32::try_from(column).unwrap_or(0)).unwrap_or_default()
}

fn same_root(part: &str, a: &Element, b: &Element) -> Vec<String> {
    if name_key(a) != name_key(b)
        || attrs_without(a, &[]) != attrs_without(b, &[])
        || a.head().namespaces != b.head().namespaces
    {
        return vec![format!(
            "{part}: its root element, attributes or namespace declarations changed"
        )];
    }
    Vec::new()
}

/// Every difference between two packages of the same workbook that a cell edit may not
/// make; empty when the edit stayed inside its footprint. `cells` maps a sheet's name to the
/// references written: a change to any other cell is reported too; without it any cell may
/// change, but nothing else.
///
/// # Errors
/// A package or a part's XML that cannot be read, or a cell reference that is not one.
pub fn outside_footprint(
    before: &[u8],
    after: &[u8],
    cells: Option<&HashMap<String, Vec<String>>>,
) -> Result<Vec<String>, SheetsError> {
    let (old, new) = (parts(before)?, parts(after)?);
    let mut found = Vec::new();
    let main = main_part(&old)?;
    let sheets = match &main {
        Some(main) => sheets(&old, main)?,
        None => HashMap::new(),
    };
    let allowed: Option<HashMap<String, BTreeSet<(u64, u64)>>> = cells.map(|cells| {
        sheets
            .iter()
            .map(|(name, part)| {
                let written = cells
                    .get(name)
                    .map(|refs| refs.iter().filter_map(|r| position(r)).collect())
                    .unwrap_or_default();
                (part.clone(), written)
            })
            .collect()
    });
    let chains = match &main {
        Some(main) => related(&old, main, &format!("{REL}calcChain"))?,
        None => BTreeSet::new(),
    };
    let removed: BTreeSet<&String> = old.keys().filter(|k| !new.contains_key(*k)).collect();
    for part in &removed {
        if !chains.contains(*part) {
            found.push(format!("{part}: removed"));
        }
    }
    for part in new.keys().filter(|k| !old.contains_key(*k)) {
        found.push(format!("{part}: added"));
    }
    let strings = match &main {
        Some(main) => related(&old, main, &format!("{REL}sharedStrings"))?,
        None => BTreeSet::new(),
    };
    let styles = match &main {
        Some(main) => related(&old, main, &format!("{REL}styles"))?,
        None => BTreeSet::new(),
    };
    let items = match strings.iter().next() {
        Some(part) => Some(Items {
            old: string_items(part, old.get(part))?,
            new: string_items(part, new.get(part))?,
        }),
        None => None,
    };
    let known = Known {
        main,
        sheets,
        allowed,
        chains,
        strings,
        styles,
        items,
        removed: removed.into_iter().cloned().collect(),
    };
    for (part, a_bytes) in &old {
        let Some(b_bytes) = new.get(part) else { continue };
        if a_bytes != b_bytes {
            found.extend(changed_part(&known, part, a_bytes, b_bytes)?);
        }
    }
    Ok(found)
}

/// What the comparison knows of the workbook before the edit.
struct Known {
    main: Option<String>,
    sheets: HashMap<String, String>,
    allowed: Option<HashMap<String, BTreeSet<(u64, u64)>>>,
    chains: BTreeSet<String>,
    strings: BTreeSet<String>,
    styles: BTreeSet<String>,
    /// The shared-string items before and after, to compare a shared-string cell by content.
    items: Option<Items>,
    removed: BTreeSet<String>,
}

/// The items of a shared-string table, before and after.
struct Items {
    old: Vec<Arc<Element>>,
    new: Vec<Arc<Element>>,
}

/// The items of the shared-string table `part` (`bytes`: none for a part not there).
fn string_items(part: &str, bytes: Option<&Vec<u8>>) -> Result<Vec<Arc<Element>>, SheetsError> {
    Ok(match bytes {
        Some(bytes) => tree(part, bytes)?
            .child_elements()
            .filter(|k| is_x(k, "si"))
            .cloned()
            .collect(),
        None => Vec::new(),
    })
}

/// The differences in a part whose bytes changed that the footprint does not allow.
fn changed_part(known: &Known, part: &str, a_bytes: &[u8], b_bytes: &[u8]) -> Result<Vec<String>, SheetsError> {
    if !(part.ends_with(".xml") || part.ends_with(".rels")) {
        return Ok(vec![format!("{part}: changed")]);
    }
    let (a, b) = (tree(part, a_bytes)?, tree(part, b_bytes)?);
    let main = known.main.as_deref();
    Ok(if known.sheets.values().any(|p| p == part) {
        let allowed = known
            .allowed
            .as_ref()
            .map(|all| all.get(part).cloned().unwrap_or_default());
        sheet(part, &a, &b, allowed.as_ref(), known.items.as_ref())
    } else if known.strings.contains(part) {
        compacted(part, &a, &b)
    } else if known.styles.contains(part) {
        appended(
            part,
            &a,
            &b,
            &[("numFmts", "numFmt"), ("cellXfs", "xf")],
            &[],
            Some("numFmts"),
        )
    } else if main == Some(part) {
        workbook(part, &a, &b)
    } else if main.map(rels_path).as_deref() == Some(part) {
        let main = main.unwrap_or_default();
        without(part, &a, &b, |node| {
            node.name().is(Some(PR), "Relationship")
                && node.attribute(None, "Type") == Some(&format!("{REL}calcChain"))
                && known
                    .chains
                    .contains(&resolve(main, node.attribute(None, "Target").unwrap_or_default()))
        })
    } else if part == "[Content_Types].xml" {
        without(part, &a, &b, |node| {
            let name = normalize(node.attribute(None, "PartName").unwrap_or_default());
            node.name().is(Some(CT), "Override") && known.removed.contains(&name) && known.chains.contains(&name)
        })
    } else {
        vec![format!("{part}: changed")]
    })
}

fn sheet(
    part: &str,
    a: &Element,
    b: &Element,
    allowed: Option<&BTreeSet<(u64, u64)>>,
    items: Option<&Items>,
) -> Vec<String> {
    let mut found = same_root(part, a, b);
    let (xs, ys) = (kids(a), kids(b));
    if xs.iter().map(|k| name_key(k)).ne(ys.iter().map(|k| name_key(k))) {
        found.push(format!("{part}: its elements changed"));
        return found;
    }
    for (x, y) in xs.iter().zip(&ys) {
        if is_x(x, "dimension") {
            if attrs_without(x, &["ref"]) != attrs_without(y, &["ref"])
                || x.child_elements().next().is_some()
                || y.child_elements().next().is_some()
            {
                found.push(format!("{part}: dimension changed beyond its ref"));
            }
        } else if is_x(x, "sheetData") {
            found.extend(rows(part, x, y, allowed, items));
        } else if !same(x, y) {
            found.push(format!("{part}: {} changed", x.name().local()));
        }
    }
    found
}

fn numbered(data: &Element) -> BTreeMap<u64, Arc<Element>> {
    let mut out = BTreeMap::new();
    let mut number = 0u64;
    for row in data.child_elements().filter(|e| is_x(e, "row")) {
        number = row
            .attribute(None, "r")
            .filter(|r| !r.is_empty())
            .and_then(|r| r.parse().ok())
            .unwrap_or(number + 1);
        out.entry(number).or_insert_with(|| Arc::clone(row));
    }
    out
}

fn row_cells(row: &Element) -> BTreeMap<u64, Arc<Element>> {
    let mut out = BTreeMap::new();
    let mut column = 0u64;
    for node in row.child_elements().filter(|e| is_x(e, "c")) {
        column = node
            .attribute(None, "r")
            .filter(|r| !r.is_empty())
            .and_then(position)
            .map_or(column + 1, |p| p.1);
        out.entry(column).or_insert_with(|| Arc::clone(node));
    }
    out
}

fn rows(
    part: &str,
    a: &Element,
    b: &Element,
    allowed: Option<&BTreeSet<(u64, u64)>>,
    items: Option<&Items>,
) -> Vec<String> {
    let mut found = Vec::new();
    let (ra, rb) = (numbered(a), numbered(b));
    let numbers: BTreeSet<u64> = ra.keys().chain(rb.keys()).copied().collect();
    for number in numbers {
        let (x, y) = (ra.get(&number), rb.get(&number));
        let (cx, cy) = (
            x.map(|r| row_cells(r)).unwrap_or_default(),
            y.map(|r| row_cells(r)).unwrap_or_default(),
        );
        match (x, y) {
            (Some(x), Some(y)) => {
                if attrs_without(x, &["spans"]) != attrs_without(y, &["spans"]) {
                    found.push(format!("{part}: row {number}'s attributes changed"));
                }
                let others = |r: &Element| {
                    r.child_elements()
                        .filter(|k| !is_x(k, "c"))
                        .cloned()
                        .collect::<Vec<_>>()
                };
                let (ox, oy) = (others(x), others(y));
                if ox.len() != oy.len() || !ox.iter().zip(&oy).all(|(p, q)| same(p, q)) {
                    found.push(format!("{part}: row {number}'s other content changed"));
                }
            }
            (Some(row), None) | (None, Some(row)) => {
                let extra =
                    !attrs_without(row, &["r", "spans"]).is_empty() || row.child_elements().any(|k| !is_x(k, "c"));
                if extra {
                    let what = if x.is_none() { "added" } else { "removed" };
                    found.push(format!("{part}: row {number} {what} with more than cells"));
                }
            }
            (None, None) => {}
        }
        let columns: BTreeSet<u64> = cx.keys().chain(cy.keys()).copied().collect();
        for column in columns {
            if let (Some(p), Some(q)) = (cx.get(&column), cy.get(&column)) {
                let kept = match items {
                    Some(items) if shared_cell(p) && shared_cell(q) => same_string(p, q, items),
                    _ => same(p, q),
                };
                if kept {
                    continue;
                }
            }
            if allowed.is_some_and(|allowed| !allowed.contains(&(number, column))) {
                found.push(format!(
                    "{part}: cell {}{number} changed but was not written",
                    letters(column)
                ));
            }
        }
    }
    found
}

/// Whether `c` is a shared-string cell.
fn shared_cell(c: &Element) -> bool {
    c.attribute(None, "t") == Some("s")
}

/// Whether two shared-string cells hold the same item, their indices aside: the same
/// attributes and content, and each `v`'s index naming items of the same content.
fn same_string(p: &Element, q: &Element, items: &Items) -> bool {
    if attrs_without(p, &[]) != attrs_without(q, &[]) {
        return false;
    }
    let (xs, ys) = (kids(p), kids(q));
    let item = |v: &Element, list: &[Arc<Element>]| -> Option<Arc<Element>> {
        let index: usize = v.text_content().trim().parse().ok()?;
        list.get(index).cloned()
    };
    xs.len() == ys.len()
        && xs.iter().zip(&ys).all(|(x, y)| {
            if is_x(x, "v") && is_x(y, "v") {
                match (item(x, &items.old), item(y, &items.new)) {
                    (Some(i), Some(j)) => same(&i, &j),
                    _ => same(x, y),
                }
            } else {
                same(x, y)
            }
        })
}

/// A shared-string table whose only changes are items dropped (the others kept in their
/// order), items appended, and the root's `count` and `uniqueCount`.
fn compacted(part: &str, a: &Element, b: &Element) -> Vec<String> {
    let mut found = Vec::new();
    if name_key(a) != name_key(b)
        || a.head().namespaces != b.head().namespaces
        || attrs_without(a, &["count", "uniqueCount"]) != attrs_without(b, &["count", "uniqueCount"])
    {
        found.push(format!("{part}: its root changed"));
    }
    let rest = |e: &Element| {
        e.child_elements()
            .filter(|k| !is_x(k, "si"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let (rx, ry) = (rest(a), rest(b));
    if rx.len() != ry.len() || !rx.iter().zip(&ry).all(|(p, q)| same(p, q)) {
        found.push(format!("{part}: changed beyond its items"));
    }
    found
}

fn workbook(part: &str, a: &Element, b: &Element) -> Vec<String> {
    let mut found = same_root(part, a, b);
    let others = |e: &Element| {
        e.child_elements()
            .filter(|k| !is_x(k, "calcPr"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let (oa, ob) = (others(a), others(b));
    if oa.len() != ob.len() || !oa.iter().zip(&ob).all(|(p, q)| same(p, q)) {
        found.push(format!("{part}: changed beyond calcPr"));
    }
    let find = |e: &Element| e.child_elements().find(|k| is_x(k, "calcPr")).cloned();
    let (old, new) = (find(a), find(b));
    let Some(new) = new else {
        if old.is_some() {
            found.push(format!("{part}: calcPr removed"));
        }
        return found;
    };
    let before = old
        .as_ref()
        .map(|o| attrs_without(o, &["fullCalcOnLoad"]))
        .unwrap_or_default();
    let after = attrs_without(&new, &["fullCalcOnLoad"]);
    let full = new.attribute(None, "fullCalcOnLoad");
    let was = old.as_ref().and_then(|o| o.attribute(None, "fullCalcOnLoad"));
    let count = |e: &Element| e.child_elements().count();
    if before != after || (full != was && full != Some("1")) || count(&new) != old.as_ref().map_or(0, |o| count(o)) {
        found.push(format!("{part}: calcPr changed beyond fullCalcOnLoad"));
    }
    found
}

/// A part whose only changes are items appended to lists (`(holder, item)`, the holder
/// empty for the root itself), the lists' `count`, and `counts` on the root.
fn appended(
    part: &str,
    a: &Element,
    b: &Element,
    lists: &[(&str, &str)],
    counts: &[&str],
    creatable: Option<&str>,
) -> Vec<String> {
    let mut found = Vec::new();
    if name_key(a) != name_key(b)
        || a.head().namespaces != b.head().namespaces
        || attrs_without(a, counts) != attrs_without(b, counts)
    {
        found.push(format!("{part}: its root changed"));
    }
    let own = lists
        .iter()
        .find(|(holder, _)| holder.is_empty())
        .map(|(_, item)| *item);
    if let Some(item) = own {
        found.extend(list(part, "root", a, b, item, counts));
    }
    let holders: HashMap<&str, &str> = lists.iter().filter(|(h, _)| !h.is_empty()).copied().collect();
    let kids_a: Vec<Arc<Element>> = a
        .child_elements()
        .filter(|k| own.is_none_or(|i| !is_x(k, i)))
        .cloned()
        .collect();
    let kids_b: Vec<Arc<Element>> = b
        .child_elements()
        .filter(|k| own.is_none_or(|i| !is_x(k, i)))
        .filter(|k| {
            !creatable.is_some_and(|c| {
                is_x(k, c)
                    && !a.child_elements().any(|x| is_x(x, c))
                    && holders
                        .get(c)
                        .is_some_and(|item| k.child_elements().all(|i| is_x(i, item)))
            })
        })
        .cloned()
        .collect();
    if kids_a
        .iter()
        .map(|k| name_key(k))
        .ne(kids_b.iter().map(|k| name_key(k)))
    {
        found.push(format!("{part}: its elements changed"));
        return found;
    }
    for (x, y) in kids_a.iter().zip(&kids_b) {
        let name = x.name().local();
        match holders.get(name) {
            Some(item) if is_x(x, name) => found.extend(list(part, name, x, y, item, &["count"])),
            _ if !same(x, y) => found.push(format!("{part}: {name} changed")),
            _ => {}
        }
    }
    found
}

fn list(part: &str, label: &str, x: &Element, y: &Element, item: &str, counts: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    if label != "root" && attrs_without(x, counts) != attrs_without(y, counts) {
        found.push(format!("{part}: {label}'s attributes changed"));
    }
    let items = |e: &Element| {
        e.child_elements()
            .filter(|k| is_x(k, item))
            .cloned()
            .collect::<Vec<_>>()
    };
    let (ix, iy) = (items(x), items(y));
    if iy.len() < ix.len() || !ix.iter().zip(&iy).all(|(p, q)| same(p, q)) {
        found.push(format!("{part}: existing {item} items changed"));
    }
    if label != "root" {
        let rest = |e: &Element| {
            e.child_elements()
                .filter(|k| !is_x(k, item))
                .cloned()
                .collect::<Vec<_>>()
        };
        let (rx, ry) = (rest(x), rest(y));
        if rx.len() != ry.len() || !rx.iter().zip(&ry).all(|(p, q)| same(p, q)) {
            found.push(format!("{part}: {label} changed beyond its items"));
        }
    }
    found
}

/// A part whose only change is children removed that `may_go` allows.
fn without(part: &str, a: &Element, b: &Element, may_go: impl Fn(&Element) -> bool) -> Vec<String> {
    if attrs_without(a, &[]) != attrs_without(b, &[]) {
        return vec![format!("{part}: its root changed")];
    }
    let kept: Vec<Arc<Element>> = a.child_elements().filter(|k| !may_go(k)).cloned().collect();
    let now: Vec<Arc<Element>> = b.child_elements().cloned().collect();
    if kept.len() != now.len() || !kept.iter().zip(&now).all(|(p, q)| same(p, q)) {
        return vec![format!("{part}: changed beyond the calculation chain's entries")];
    }
    Vec::new()
}
