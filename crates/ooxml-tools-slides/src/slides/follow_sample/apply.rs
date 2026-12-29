//! Owns: a copy's slide part as following leaves it, as pptx-agent 0.1.27 leaves it
//! (`_follow_one`): each followed shape put in place; the matched shapes put in the sample's
//! stacking order in the places they hold (`_restack`); the shapes going taken off, the
//! connectors glued to them let go (`_delete`, `_detach`); then each new shape: the sample's
//! brought, without its identity, under fresh ids drawn from the session's ledger
//! (`renumber_copy`), every connector glue taken off, a placeholder going to another layout
//! made a plain shape in its box (`_drop_placeholder`, `_write_frame`), put just above the
//! copy's shape named as the nearest shape below it on the sample, else at the bottom
//! (`_add`); an icon tied to a table's cell on the sample tied to the copy's own ([`tied`]), which
//! puts it in its row there.
//!
//! Must not: decide what follows (the engine and the pair do), or word the reply.

use super::pair::{cnv_pr, CONNECTOR, GRAPHIC_FRAME, GROUP, MEMBERS, PICTURE};
use crate::edit::Working;
use crate::shapes::arrange::delete::let_go;
use crate::shapes::glued::raw_ids_within;
use ooxml_schema::orders::local::{SHAPE, SHAPE_PROPERTIES, XFRM};
use ooxml_slides::cell_bond::{with_bond, CellBond};
use ooxml_slides::copies::{new_ids, renumbered_beside, shape_count};
use ooxml_slides::matching::Frame;
use ooxml_slides::reshape::{node_path, shape_at, with_shape};
use ooxml_slides::{LedgerKey, ShapeIndex, SlideEntry};
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Children, Element, Node};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// DrawingML's namespace.
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// What following does to a copy's slide part.
#[derive(Default)]
pub(super) struct Plan {
    /// The followed shapes as following leaves them, by local id.
    pub edits: Vec<(String, Element)>,
    /// The matched shapes' local ids in the sample's stacking order, where the copy stacks
    /// them otherwise.
    pub restack: Option<Vec<String>>,
    /// The local ids of the shapes going.
    pub removes: Vec<String>,
    /// The sample's shapes the copy gets.
    pub adds: Vec<Add>,
}

impl Plan {
    /// Whether it changes nothing.
    fn is_empty(&self) -> bool {
        self.edits.is_empty() && self.restack.is_none() && self.removes.is_empty() && self.adds.is_empty()
    }
}

/// A sample's shape the copy gets.
pub(super) struct Add {
    /// The sample's shape, brought (its relationships carried to the copy).
    pub element: Element,
    /// Its address on the sample.
    pub from: String,
    /// The names of the sample's shapes below it, bottom first.
    pub below: Vec<Option<String>>,
    /// A placeholder going to another layout: a plain shape in this box (where known).
    pub loose: Option<Option<Frame>>,
}

/// The shapes a copy got.
#[derive(Default)]
pub(super) struct Added {
    pub said: Vec<Value>,
    pub pairs: Vec<(String, String)>,
}

/// The `cNvPr@id` of `shape` and of the shapes in it, in document order.
pub(super) fn shape_ids(shape: &Element, out: &mut Vec<String>) {
    out.push(cnv_pr(shape).and_then(|p| attr(p, "id")).unwrap_or_default().to_owned());
    for member in shape.child_elements().filter(|c| MEMBERS.contains(&local(c))) {
        shape_ids(member, out);
    }
}

/// The copy `entry` of `working` changed as `plan` says; the shapes added, as 0.1 lists them
/// (`{shape, name, from}`), and each shape in them paired: the sample's id and the copy's.
///
/// # Errors
/// As [`Working::tree`] and [`Working::new_shape_ids`].
pub(super) fn apply(working: &mut Working, entry: &SlideEntry, plan: Plan) -> Result<Added, ToolError> {
    if plan.is_empty() {
        return Ok(Added::default());
    }
    let (part, key) = (entry.part.as_str(), LedgerKey::Slide(entry.id));
    if !plan.removes.is_empty() {
        // the slide's ids as they are, those going among them, seen: never drawn again
        working.new_shape_ids(&key, part, 0)?;
    }
    let tree = working.tree(part)?;
    working.watch(part, &tree);
    let mut root = Arc::clone(tree.root());
    for (local, element) in plan.edits {
        if let Some(new) = with_shape(&root, &local, |_| Some(element)) {
            root = Arc::new(new);
        }
    }
    if let Some(wanted) = plan.restack {
        root = Arc::new(restacked(&root, &wanted));
    }
    if !plan.removes.is_empty() {
        root = Arc::new(without(&root, &plan.removes));
    }
    working.put(part, tree.with_root(root));
    let mut added = Added::default();
    // (a table and its icons that come together stay tied)
    let (mut drawn, mut beside) = (Vec::new(), HashMap::new());
    for add in &plan.adds {
        let ids = working.new_shape_ids(&key, part, shape_count(&add.element))?;
        beside.extend(new_ids(&add.element, &ids));
        drawn.push(ids);
    }
    for (add, ids) in plan.adds.into_iter().zip(drawn) {
        let mut copy = without_glue(&renumbered_beside(&add.element, &ids, &beside));
        let (mut theirs, mut mine) = (Vec::new(), Vec::new());
        shape_ids(&add.element, &mut theirs);
        shape_ids(&copy, &mut mine);
        added.pairs.extend(theirs.into_iter().zip(mine));
        let name = cnv_pr(&copy).and_then(|p| attr(p, "name")).map(str::to_owned);
        if let Some(frame) = add.loose {
            copy = loose(&copy, frame);
        }
        let tree = working.tree(part)?;
        if CellBond::of(&copy).is_none() {
            let bond = CellBond::of(&add.element);
            copy = bond.and_then(|bond| tied(tree.root(), &copy, bond)).unwrap_or(copy);
        }
        if let (Some(_), Some(id)) = (CellBond::of(&copy), ids.first()) {
            working.leaves_to_cell(part, &id.to_string());
        }
        let root = placed(tree.root(), copy, &add.below);
        working.put(part, tree.with_root(Arc::new(root)));
        added.said.push(json!({
            "shape": format!("{}.{}", entry.id, ids.first().copied().unwrap_or_default()),
            "name": name,
            "from": add.from,
        }));
    }
    Ok(added)
}

/// `icon`, new on the slide `root`, tied by `bond`, the sample's, to the cell of the slide's own table that
/// has its ids (a duplicated slide keeps them), where the two stand; `None` where it has none.
fn tied(root: &Element, icon: &Element, bond: CellBond) -> Option<Element> {
    let index = ShapeIndex::of_part(root);
    let cell = bond.cell(root, &index)?;
    let table = shape_at(root, &index.find(&cell.table)?.path)?;
    let (at, table_at) = (offset(icon)?, offset(table)?);
    with_bond(icon, Some(&CellBond { at, table_at, ..bond }))
}

/// The left and top `shape` states, EMU.
fn offset(shape: &Element) -> Option<(i64, i64)> {
    let holder = match local(shape) {
        "graphicFrame" => shape,
        "grpSp" => child(shape, "grpSpPr")?,
        _ => child(shape, "spPr")?,
    };
    let offset = child(child(holder, "xfrm")?, "off")?;
    let side = |name: &str| attr(offset, name)?.parse::<i64>().ok();
    Some((side("x")?, side("y")?))
}

/// The shape tree's children, and `root` with them replaced by `nodes`.
fn tree_nodes(root: &Element) -> Vec<Node> {
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .map(|t| t.children().to_vec())
        .unwrap_or_default()
}

/// `root` with its shape tree's children `nodes`.
fn with_tree(root: &Element, nodes: Vec<Node>) -> Element {
    let mut nodes = Some(nodes);
    let swap = |element: &Element, name: &str, change: &mut dyn FnMut(&Element) -> Element| {
        let children: Vec<Node> = element
            .children()
            .iter()
            .map(|node| match node.as_element() {
                Some(c) if local(c) == name => Node::Element(Arc::new(change(c))),
                _ => node.clone(),
            })
            .collect();
        element.with_children(Children::from_vec(children))
    };
    swap(root, "cSld", &mut |common| {
        swap(common, "spTree", &mut |tree| {
            tree.with_children(Children::from_vec(nodes.take().unwrap_or_default()))
        })
    })
}

/// Where each of `locals` sits among the shape tree's children (by its place, never by node
/// identity: the parser shares equal small subtrees).
fn places(root: &Element, locals: &[String]) -> Vec<Option<usize>> {
    let index = ShapeIndex::of_part(root);
    locals
        .iter()
        .map(|local| {
            let found = index.find(local)?;
            // `p:cSld`, `p:spTree`, then the tree's child that is or holds the shape
            node_path(root, found.path.first().map(std::slice::from_ref)?)?
                .get(2)
                .copied()
        })
        .collect()
}

/// `root` with the matched shapes (`wanted`, in the sample's stacking order) in the places
/// they hold (0.1's `_restack`).
fn restacked(root: &Element, wanted: &[String]) -> Element {
    let at: Vec<usize> = places(root, wanted).into_iter().flatten().collect();
    if at.len() != wanted.len() {
        return root.clone();
    }
    let mut slots = at.clone();
    slots.sort_unstable();
    let old = tree_nodes(root);
    let mut nodes = old.clone();
    for (slot, from) in slots.into_iter().zip(at) {
        if let (Some(place), Some(node)) = (nodes.get_mut(slot), old.get(from)) {
            *place = node.clone();
        }
    }
    with_tree(root, nodes)
}

/// `root` without the shapes `gone`, the connectors glued to them let go (0.1's `_delete`).
fn without(root: &Element, gone: &[String]) -> Element {
    let at: BTreeSet<usize> = places(root, gone).into_iter().flatten().collect();
    let mut ids = BTreeSet::new();
    let nodes: Vec<Node> = tree_nodes(root)
        .into_iter()
        .enumerate()
        .filter_map(|(i, node)| {
            if at.contains(&i) {
                if let Some(e) = node.as_element() {
                    ids.extend(raw_ids_within(e));
                }
                return None;
            }
            Some(node)
        })
        .collect();
    let root = with_tree(root, nodes);
    let present = child(&root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .map(raw_ids_within)
        .unwrap_or_default();
    let gone: BTreeSet<String> = ids.difference(&present).cloned().collect();
    let_go(&root, &gone).unwrap_or(root)
}

/// `element` without any connector glue (`a:stCxn`, `a:endCxn`).
fn without_glue(element: &Element) -> Element {
    let nodes: Vec<Node> = element
        .children()
        .iter()
        .filter_map(|node| match node.as_element() {
            Some(e) if matches!(local(e), "stCxn" | "endCxn") => None,
            Some(e) => Some(Node::Element(Arc::new(without_glue(e)))),
            None => Some(node.clone()),
        })
        .collect();
    element.with_children(Children::from_vec(nodes))
}

/// `shape` made a plain shape: its placeholder marks taken off, and `frame` (where known)
/// written as its box (0.1's `_drop_placeholder`, `_write_frame`).
fn loose(shape: &Element, frame: Option<Frame>) -> Element {
    fn unmarked(element: &Element) -> Element {
        let nodes: Vec<Node> = element
            .children()
            .iter()
            .filter_map(|node| match node.as_element() {
                Some(e) if local(e) == "ph" => None,
                Some(e) => Some(Node::Element(Arc::new(unmarked(e)))),
                None => Some(node.clone()),
            })
            .collect();
        element.with_children(Children::from_vec(nodes))
    }
    let shape = unmarked(shape);
    let Some((x, y, cx, cy)) = frame else {
        return shape;
    };
    let mut owned = Owned::open(&shape);
    let like = owned.name().clone();
    let xfrm = match owned.local() {
        "graphicFrame" => owned.child_or_insert("xfrm", Some(GRAPHIC_FRAME), || Owned::like(&like, "xfrm")),
        tag => {
            let (holder, order) = match tag {
                "grpSp" => ("grpSpPr", GROUP),
                "pic" => ("spPr", PICTURE),
                "cxnSp" => ("spPr", CONNECTOR),
                _ => ("spPr", SHAPE),
            };
            let holder = owned.sub(&like, holder, Some(order));
            holder.child_or_insert("xfrm", Some(SHAPE_PROPERTIES), || {
                Owned::named(Some("a"), "xfrm", Some(A))
            })
        }
    };
    let drawing = |name: &str| Owned::named(Some("a"), name, Some(A));
    let offset = xfrm.child_or_insert("off", Some(XFRM), || drawing("off"));
    offset.set_attr("x", &x.to_string());
    offset.set_attr("y", &y.to_string());
    let extent = xfrm.child_or_insert("ext", Some(XFRM), || drawing("ext"));
    extent.set_attr("cx", &cx.to_string());
    extent.set_attr("cy", &cy.to_string());
    owned.close()
}

/// `root` with `shape` in its shape tree just above the shape named as the nearest of
/// `below` (the sample's shapes below it, bottom first) that the tree has, else just above
/// the tree's own properties, else last (0.1's `_add`).
fn placed(root: &Element, shape: Element, below: &[Option<String>]) -> Element {
    let mut nodes = tree_nodes(root);
    let names: Vec<(Option<String>, usize)> = nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            let properties = cnv_pr(node.as_element()?)?;
            Some((attr(properties, "name").map(str::to_owned), i))
        })
        .collect();
    // the last child of a name stands for it (0.1's dictionary of names)
    let named = |name: &Option<String>| names.iter().rev().find(|(n, _)| n == name).map(|(_, i)| *i);
    let mut at = None;
    for name in below {
        if let Some(i) = named(name) {
            at = Some(i + 1);
        }
    }
    let at = at
        .or_else(|| {
            nodes
                .iter()
                .position(|n| n.as_element().is_some_and(|e| local(e) == "grpSpPr"))
                .map(|i| i + 1)
        })
        .unwrap_or_else(|| {
            nodes
                .iter()
                .position(|n| n.as_element().is_some_and(|e| local(e) == "extLst"))
                .unwrap_or(nodes.len())
        });
    nodes.insert(at.min(nodes.len()), Node::Element(Arc::new(shape)));
    with_tree(root, nodes)
}

#[cfg(test)]
mod identity {
    #![allow(clippy::unwrap_used)]

    use crate::identity_tests::{package, shared, sp};

    /// Two shapes of the same XML (one node under ooxml-xml's `share-all`) each sit at their
    /// own place in the shape tree.
    #[test]
    fn equal_shapes_each_have_their_own_place() {
        let (root, locals) = shared(&package(&format!("{}{}", sp("", "Same"), sp("", "Same"))), 2, 3);
        assert_eq!(super::places(&root, &locals), [Some(2), Some(3)]);
    }
}
