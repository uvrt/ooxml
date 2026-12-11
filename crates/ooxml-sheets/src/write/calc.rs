//! Owns: the calculation bookkeeping a cell write keeps consistent, as ooxml-edit's
//! `Workbook` keeps it: the calculation chain dropped when a formula was written, replaced
//! or released -- the part, the main part's relationship to it and its content-type
//! `Override`, each list keeping its layout ([`drop_calc_chain`]) -- and `calcPr
//! fullCalcOnLoad="1"` set, `calcPr` made in its schema place when there is none
//! ([`request_full_calculation`]).
//!
//! Must not: rebuild a calculation chain (Excel does on load) or evaluate a formula.

use super::nodes::{element, insert_child, with_attr};
use crate::SheetsError;
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::{Package, CONTENT_TYPES_NS, CONTENT_TYPES_PART, RELS_NS};
use ooxml_xml::{Element, Node, Tree};
use std::sync::Arc;

const REL_CALC_CHAIN: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain";

/// `CT_Workbook`'s children in order (ECMA-376 Part 1, 18.2.27), for placing `calcPr`.
pub(super) const WORKBOOK_ORDER: [&str; 19] = [
    "fileVersion",
    "fileSharing",
    "workbookPr",
    "workbookProtection",
    "bookViews",
    "sheets",
    "functionGroups",
    "externalReferences",
    "definedNames",
    "calcPr",
    "oleSize",
    "customWorkbookViews",
    "pivotCaches",
    "smartTagPr",
    "smartTagTypes",
    "webPublishing",
    "fileRecoveryPr",
    "webPublishObjects",
    "extLst",
];

/// `parent` without its element child at `index`, its list's layout kept (ooxml-edit's
/// `_remove_keeping_layout`): the element goes with its tail, and when it was the last
/// element its tail -- the parent's closing indentation -- becomes the previous one's.
pub(crate) fn remove_keeping_layout(parent: &Element, index: usize) -> Element {
    let nodes: Vec<Node> = parent.children().iter().cloned().collect();
    let is_text = |i: usize| matches!(nodes.get(i), Some(Node::Text(_)));
    let tail_end = if is_text(index + 1) { index + 2 } else { index + 1 };
    let previous = (0..index)
        .rev()
        .find(|&i| matches!(nodes.get(i), Some(Node::Element(_))));
    let next = (index + 1..nodes.len()).find(|&i| matches!(nodes.get(i), Some(Node::Element(_))));
    let mut out: Vec<Node> = Vec::with_capacity(nodes.len());
    match (previous, next) {
        (Some(previous), None) => {
            // the previous element's own tail is replaced by the removed one's
            let previous_tail = if is_text(previous + 1) {
                previous + 2
            } else {
                previous + 1
            };
            out.extend(nodes.get(..=previous).unwrap_or_default().iter().cloned());
            out.extend(nodes.get(previous_tail..index).unwrap_or_default().iter().cloned());
            if is_text(index + 1) {
                out.extend(nodes.get(index + 1).cloned());
            }
            out.extend(nodes.get(tail_end..).unwrap_or_default().iter().cloned());
        }
        _ => {
            out.extend(nodes.get(..index).unwrap_or_default().iter().cloned());
            out.extend(nodes.get(tail_end..).unwrap_or_default().iter().cloned());
        }
    }
    parent.with_children(ooxml_xml::Children::from_vec(out))
}

/// `root` with its first element child that `matches` removed, its layout kept.
fn without_child(root: &Element, matches: impl Fn(&Element) -> bool) -> Option<Element> {
    let index = root
        .children()
        .iter()
        .enumerate()
        .find(|(_, n)| n.as_element().is_some_and(|e| matches(e)))
        .map(|(i, _)| i)?;
    Some(remove_keeping_layout(root, index))
}

fn with_root(package: &Package, part: &str, root: Element) -> Result<Package, SheetsError> {
    let tree = package
        .tree(part)?
        .unwrap_or_else(|| Tree::from_root(Arc::new(root.clone())));
    Ok(package.with_tree(part, tree.with_root(Arc::new(root)))?)
}

/// `package` without the calculation chain of the main part `main`: each chain part, the
/// relationships to it, its relationships part and its content-type `Override` removed.
///
/// # Errors
/// A part's XML error.
pub(crate) fn drop_calc_chain(package: &Package, main: &str) -> Result<Package, SheetsError> {
    let rels = package.relationships(main)?;
    let chains: Vec<String> = rels
        .iter()
        .filter(|r| r.rel_type == REL_CALC_CHAIN)
        .filter_map(|r| r.target_part.clone())
        .collect();
    let mut out = package.clone();
    for chain in chains {
        let rels_part = rels_for(main);
        let ids: Vec<String> = out
            .relationships(main)?
            .iter()
            .filter(|r| r.target_part.as_deref() == Some(chain.as_str()))
            .map(|r| r.id.clone())
            .collect();
        for id in ids {
            if let Some(tree) = out.tree(&rels_part)? {
                let found = without_child(tree.root(), |e| {
                    e.name().is(Some(RELS_NS), "Relationship") && e.attribute(None, "Id") == Some(id.as_str())
                });
                if let Some(root) = found {
                    out = with_root(&out, &rels_part, root)?;
                }
            }
        }
        if out.has_part(&chain) {
            let chain_rels = rels_for(&chain);
            if chain_rels != chain && out.has_part(&chain_rels) {
                out = out.without(&chain_rels)?;
            }
            out = out.without(&chain)?;
            if let Some(tree) = out.tree(CONTENT_TYPES_PART)? {
                let wanted = normalize(&chain);
                let found = without_child(tree.root(), |e| {
                    e.name().is(Some(CONTENT_TYPES_NS), "Override")
                        && normalize(e.attribute(None, "PartName").unwrap_or_default()) == wanted
                });
                if let Some(root) = found {
                    out = with_root(&out, CONTENT_TYPES_PART, root)?;
                }
            }
        }
    }
    Ok(out)
}

/// The main part's root asking for a full recalculation on load (`calcPr fullCalcOnLoad="1"`,
/// the rest of `calcPr` kept; `calcPr` made in its place when there is none); `None` when it
/// asks already.
pub(crate) fn request_full_calculation(root: &Element) -> Option<Element> {
    let found = root.children().iter().enumerate().find(|(_, n)| {
        n.as_element()
            .is_some_and(|e| e.name().is(Some(crate::SML_NS), "calcPr"))
    });
    if let Some((index, node)) = found {
        let node = node.as_element()?;
        if matches!(node.attribute(None, "fullCalcOnLoad"), Some("1" | "true")) {
            return None;
        }
        let changed = with_attr(node, "fullCalcOnLoad", "1");
        return Some(super::nodes::replace_child(
            root,
            index,
            Node::Element(Arc::new(changed)),
        ));
    }
    let rank = |local: &str| WORKBOOK_ORDER.iter().position(|n| *n == local);
    let mine = rank("calcPr").unwrap_or(0);
    let at = root
        .children()
        .iter()
        .enumerate()
        .find(|(_, n)| {
            n.as_element()
                .filter(|e| e.name().namespace() == Some(crate::SML_NS))
                .and_then(|e| rank(e.name().local()))
                .is_some_and(|r| r > mine)
        })
        .map_or(root.children().len(), |(i, _)| i);
    let node = element(root, "calcPr", &[("fullCalcOnLoad", "1")], Vec::new());
    Some(insert_child(root, at, Node::Element(Arc::new(node))))
}
