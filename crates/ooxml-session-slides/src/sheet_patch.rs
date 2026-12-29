//! Owns: a sheet part's change (a slide's, layout's or master's) as patches keyed by shape
//! (phase 4 CF-D2): [`patched`] gives the patches from one version of the part's tree to
//! another, each with the keys it writes -- a change inside a member of the shape tree
//! (`p:spTree`'s `p:sp`, `p:pic`, `p:cxnSp`, `p:grpSp`, `p:graphicFrame`, or an
//! `mc:AlternateContent` drawing one) writes that member's [`DeckKey::Shape`]; members added,
//! removed or moved write the sheet's [`DeckKey::Sheet`] and their own shape keys; any other
//! change of the part (its root's or `p:cSld`'s children outside the tree, the tree's own
//! properties) writes [`DeckKey::Sheet`]. Members are told apart by their local id
//! ([`ShapeIndex`]), never by place: a patch is made inside a member only where the member
//! holds the same local id on both sides, so two writers of two shapes never meet in one
//! patch. [`member_of`]: the top-level member a shape's local id is in (what a reader of the
//! shape reads).
//!
//! An icon tied to a table's cell (`ooxml_slides::cell_bond`), put in, taken out or tied otherwise,
//! writes the table's key too: an edit of that table, which moves its icons along, meets one it did
//! not see, and no edit of another shape does. It writes [`DeckKey::Tied`] for an edit of the slide's
//! design, which does the same for every table.
//!
//! A part whose change cannot be told by member (no shape tree, its root's head changed, a
//! changed member without a durable local id: none, or one made of a path) is `None`: the
//! part is written whole.
//!
//! Must not: decide what a transaction read (the editor does), or apply a patch.

use crate::model::DeckKey;
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_slides::cell_bond::bonds_in;
use ooxml_slides::{tree_members, ShapeIndex};
use ooxml_xml::view::{child, local};
use ooxml_xml::{diff, Element, Node, NodePath, Patch, Tree};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The tags of the shape tree's members that are shapes.
const SHAPES: [&str; 5] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame"];

/// One patch of a sheet part and the keys it writes (the part's [`DeckKey::Content`] aside).
pub(crate) type Keyed = (Patch, Vec<DeckKey>);

/// A part's shape tree: where it is, and the local id of each of its children that is a
/// member (`None`: not a member, or a member without a durable local id).
struct Members {
    /// The `p:spTree`'s path.
    path: NodePath,
    /// The tree itself.
    tree: Arc<Element>,
    /// Each child as a member or not, by its place among the tree's children.
    tokens: Vec<Token>,
    /// The part's shapes.
    index: ShapeIndex,
}

impl Members {
    /// The members that are, or hold, the tables the icons in `shape` are tied to, by local id.
    fn tied(&self, shape: Option<&Node>) -> BTreeSet<String> {
        let bonds = shape
            .and_then(Node::as_element)
            .map(|e| bonds_in(e))
            .unwrap_or_default();
        let shapes = bonds.iter().filter_map(|bond| {
            let named = |id: &Option<String>| id.as_deref().and_then(|id| id.parse().ok()) == Some(bond.table);
            self.index.shapes().iter().find(|shape| named(&shape.cnv_id))
        });
        let members = shapes.filter_map(|shape| self.index.local_at(shape.path.get(..1)?));
        members.map(str::to_owned).collect()
    }
}

/// The patches that make `new` of `old`, both trees of the sheet part `part`, in the order
/// they apply (each made on the tree the ones before it leave), with the keys each writes;
/// `None` where the change is not one of members (the part is then written whole).
pub(crate) fn patched(part: &str, old: &Tree, new: &Tree) -> Option<Vec<Keyed>> {
    if old.root().head() != new.root().head() {
        return None;
    }
    let before = members(old.root())?;
    // (the tree may move within the part: its members' patches are made where it was, the
    // rest after them)
    let after = members(new.root())?;
    let mut out = tree_patches(part, &before, &after)?;
    out.extend(outside_patches(part, old, new, &before, &after)?);
    Some(out)
}

/// The patches of the shape tree `before` that make it `after`, last first (so each one's
/// place is still the old tree's): a member changed in place patched inside, members added,
/// removed or moved spliced.
fn tree_patches(part: &str, before: &Members, after: &Members) -> Option<Vec<Keyed>> {
    let (old, new) = (before.tree.children(), after.tree.children());
    let token = |members: &Members, k: usize| members.tokens.get(k).cloned().unwrap_or(Token::Other);
    let alike = |i: usize, j: usize| match (token(before, i), token(after, j)) {
        (Token::Member(x), Token::Member(y)) => x == y,
        (Token::Other, Token::Other) => old.get(i) == new.get(j),
        // a member without a durable id is matched only where it did not change
        (Token::Placed, Token::Placed) => old.get(i).zip(new.get(j)).is_some_and(|(x, y)| x.same(y) || x == y),
        _ => false,
    };
    let pairs = aligned(old.len(), new.len(), alike)?;
    let shape = |local: String| DeckKey::Shape {
        part: part.to_owned(),
        local,
    };
    // (an icon tied to these tables, or to them no longer)
    let tie_keys = |tables: BTreeSet<String>| {
        let ties = (!tables.is_empty()).then(|| DeckKey::Tied(part.to_owned()));
        ties.into_iter()
            .chain(tables.into_iter().map(&shape))
            .collect::<Vec<_>>()
    };
    let mut out = Vec::new();
    let mut ends = (old.len(), new.len());
    // each pair, last first, then the start: the run between it and the pair after it spliced
    for pair in pairs.iter().rev().map(Some).chain([None]) {
        let starts = pair.map_or((0, 0), |&(i, j)| (i + 1, j + 1));
        let (run_old, run_new) = (starts.0..ends.0, starts.1..ends.1);
        if !run_old.is_empty() || !run_new.is_empty() {
            let mut keys = vec![DeckKey::Sheet(part.to_owned())];
            let tied = (run_old.clone().map(|k| before.tied(old.get(k))))
                .chain(run_new.clone().map(|k| after.tied(new.get(k))));
            keys.extend(tie_keys(tied.flatten().collect()));
            for tok in run_old
                .clone()
                .map(|k| token(before, k))
                .chain(run_new.clone().map(|k| token(after, k)))
            {
                match tok {
                    Token::Member(local) => keys.push(shape(local)),
                    Token::Placed => return None,
                    Token::Other => {}
                }
            }
            let removed = run_old.clone().filter_map(|k| old.get(k).cloned()).collect();
            let inserted = run_new.filter_map(|k| new.get(k).cloned()).collect();
            out.push((
                Patch::splice(before.path.clone(), run_old.start, removed, inserted),
                keys,
            ));
        }
        let Some(&(i, j)) = pair else { break };
        ends = (i, j);
        if let (Token::Member(local), Some(Node::Element(x)), Some(Node::Element(y))) =
            (token(before, i), old.get(i), new.get(j))
        {
            if !Arc::ptr_eq(x, y) && x != y {
                let (was, is) = (before.tied(old.get(i)), after.tied(new.get(j)));
                let tied = if was == is { BTreeSet::new() } else { &was | &is };
                let keys: Vec<DeckKey> = tie_keys(tied).into_iter().chain([shape(local)]).collect();
                let patches = inside(x, y, &before.path, i).into_iter();
                out.extend(patches.map(|patch| (patch, keys.clone())));
            }
        }
    }
    Some(out)
}

/// The patches of the rest of the part, outside its shape tree: made on `old` with the new
/// shape tree in it (what the tree's patches leave), each writing the sheet.
fn outside_patches(part: &str, old: &Tree, new: &Tree, before: &Members, after: &Members) -> Option<Vec<Keyed>> {
    let below_root = before.path.0.get(1..)?;
    let middle = old.with_root(Arc::new(with_at(old.root(), below_root, &after.tree)?));
    let mut out = Vec::new();
    for patch in diff(&middle, new) {
        let parent = patch.parent();
        // (the shape tree is alike on both sides: no patch reaches into it or replaces it)
        let covers = parent.is_ancestor_of(&before.path)
            && before
                .path
                .0
                .get(parent.0.len())
                .is_some_and(|&k| (patch.start()..patch.start() + patch.removed().len()).contains(&k));
        if parent.0.is_empty() || covers || before.path.is_ancestor_of(parent) || *parent == before.path {
            return None;
        }
        out.push((patch, vec![DeckKey::Sheet(part.to_owned())]));
    }
    Some(out)
}

/// A child of a shape tree as the alignment tells it apart.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A member, by its durable local id.
    Member(String),
    /// A member without a durable local id (none, or one made of a path).
    Placed,
    /// Anything else (the tree's own properties, white space).
    Other,
}

/// The most children of two child lists (`n` and `m` long) that can be kept in order, as
/// pairs of places (a longest common subsequence under `alike`); `None` where the lists are
/// too long to compare (the part is then written whole).
fn aligned(n: usize, m: usize, alike: impl Fn(usize, usize) -> bool) -> Option<Vec<(usize, usize)>> {
    // the ends alike are kept as they are
    let mut head = 0;
    while head < n.min(m) && alike(head, head) {
        head += 1;
    }
    let mut tail = 0;
    while tail < (n - head).min(m - head) && alike(n - 1 - tail, m - 1 - tail) {
        tail += 1;
    }
    let (a, b) = (n - head - tail, m - head - tail);
    if a.saturating_mul(b) > MAX_COMPARED {
        return None;
    }
    // lengths[i * (b + 1) + j]: the longest kept of the middles from i and j on
    let width = b + 1;
    let mut lengths = vec![0u32; (a + 1) * width];
    let at = |lengths: &[u32], i: usize, j: usize| lengths.get(i * width + j).copied().unwrap_or(0);
    for i in (0..a).rev() {
        for j in (0..b).rev() {
            let kept = if alike(head + i, head + j) {
                at(&lengths, i + 1, j + 1) + 1
            } else {
                at(&lengths, i + 1, j).max(at(&lengths, i, j + 1))
            };
            if let Some(slot) = lengths.get_mut(i * width + j) {
                *slot = kept;
            }
        }
    }
    let mut pairs: Vec<(usize, usize)> = (0..head).map(|k| (k, k)).collect();
    let (mut i, mut j) = (0, 0);
    while i < a && j < b {
        if alike(head + i, head + j) {
            pairs.push((head + i, head + j));
            i += 1;
            j += 1;
        } else if at(&lengths, i + 1, j) >= at(&lengths, i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs.extend((0..tail).map(|k| (n - tail + k, m - tail + k)));
    Some(pairs)
}

/// The most pairs of changed places compared within one shape tree (beyond: written whole).
const MAX_COMPARED: usize = 1 << 20;

/// The patches that make `new` of `old`, the member at place `at` of the shape tree at
/// `tree`: inside it, or the member replaced where its own head changed.
fn inside(old: &Arc<Element>, new: &Arc<Element>, tree: &NodePath, at: usize) -> Vec<Patch> {
    let wrap = |e: &Arc<Element>| Tree::new(None, Vec::new(), Arc::clone(e), Vec::new());
    diff(&wrap(old), &wrap(new))
        .into_iter()
        .map(|patch| match patch.parent().0.split_first() {
            Some((_, below)) => {
                let mut path = tree.child(at);
                path.0.extend_from_slice(below);
                Patch::splice(path, patch.start(), patch.removed().to_vec(), patch.inserted().to_vec())
            }
            None => Patch::splice(
                tree.clone(),
                at,
                vec![Node::Element(Arc::clone(old))],
                vec![Node::Element(Arc::clone(new))],
            ),
        })
        .collect()
}

/// `root` with the element at `path` (child places below it) replaced by `with`.
fn with_at(root: &Element, path: &[usize], with: &Arc<Element>) -> Option<Element> {
    let Some((&i, below)) = path.split_first() else {
        return Some((**with).clone());
    };
    let Some(Node::Element(next)) = root.children().get(i) else {
        return None;
    };
    let made = with_at(next, below, with)?;
    let children = root.children().splice(i..i + 1, vec![Node::Element(Arc::new(made))])?;
    Some(root.with_children(children))
}

/// The shape tree of a sheet part's root (`p:cSld/p:spTree`), with each child's local id.
fn members(root: &Element) -> Option<Members> {
    let (c, common) = element_child(root, "cSld")?;
    let (t, tree) = element_child(common, "spTree")?;
    let index = ShapeIndex::of_part(root);
    let reading = Compatibility::powerpoint().along([root, common.as_ref()]);
    // an element child that is a shape is a member, durable where the index names it so
    let mut tokens: Vec<Token> = tree
        .children()
        .iter()
        .map(|node| match node {
            Node::Element(e) if SHAPES.contains(&local(e)) || local(e) == "AlternateContent" => Token::Placed,
            _ => Token::Other,
        })
        .collect();
    // each member by the place of the tree's child it is or is in (never by node identity:
    // the parser shares equal small subtrees)
    for member in tree_members(tree, &reading) {
        if let Some(slot) = tokens.get_mut(member.place) {
            *slot = match index.local_at(&[member.index]) {
                Some(l) if !l.contains('#') => Token::Member(l.to_owned()),
                _ => Token::Placed,
            };
        }
    }
    Some(Members {
        path: NodePath::root().child(c).child(t),
        tree: Arc::clone(tree),
        tokens,
        index,
    })
}

/// The first child element of `parent` named `name`, with its place among the children.
fn element_child<'a>(parent: &'a Element, name: &str) -> Option<(usize, &'a Arc<Element>)> {
    parent
        .children()
        .iter()
        .enumerate()
        .find_map(|(k, node)| node.as_element().filter(|e| local(e) == name).map(|e| (k, e)))
}

/// The local id of the top-level member of a part's shape tree, whose shapes are `index`, that the
/// shape `local` is or is in (a group's member reads the group); `None` where the part has no such
/// shape or the member has no durable local id.
pub(crate) fn member_of(index: &ShapeIndex, local: &str) -> Option<String> {
    let first = *index.find(local)?.path.first()?;
    let member = index.local_at(&[first])?;
    (!member.contains('#')).then(|| member.to_owned())
}

/// The top-level member of `root`'s shape tree whose durable local id is `local`.
pub(crate) fn member(root: &Element, local: &str) -> Option<Arc<Element>> {
    let members = members(root)?;
    let at = members
        .tokens
        .iter()
        .position(|t| matches!(t, Token::Member(l) if l == local))?;
    members.tree.children().get(at).and_then(Node::as_element).cloned()
}

/// The patches that make `made` of `merged`, the root of the sheet part `part` with shapes
/// renumbered in place (every node at its place): each member changed replaced, keyed by its
/// local id before -- as `here`, the version it comes from, had it: two may have shared one in
/// `merged` -- and after; each other child of the root and of `p:cSld` changed, by the sheet.
pub(crate) fn renumbered(part: &str, merged: &Element, made: &Element, here: &Element) -> Vec<Keyed> {
    let (Some(old), Some(new)) = (members(merged), members(made)) else {
        return Vec::new();
    };
    let here = members(here);
    let local_of = |members: &Members, k: usize| match members.tokens.get(k) {
        Some(Token::Member(local)) => Some(local.clone()),
        _ => None,
    };
    let before = |element: &Arc<Element>, k: usize| {
        let was = here.as_ref().and_then(|here| {
            let mut nodes = here.tree.children().iter();
            let k = nodes.position(|n| n.as_element().is_some_and(|e| Arc::ptr_eq(e, element)))?;
            local_of(here, k)
        });
        was.or_else(|| local_of(&old, k))
    };
    let mut out = Vec::new();
    for (k, was, is) in replaced(&old.tree, &new.tree) {
        let locals = [before(was, k), local_of(&new, k)];
        let mut keys: Vec<DeckKey> = Vec::new();
        for local in locals.into_iter().flatten() {
            let part = part.to_owned();
            keys.push(DeckKey::Shape { part, local });
        }
        if keys.is_empty() {
            keys.push(DeckKey::Sheet(part.to_owned()));
        }
        out.push((replacement(&old.path, k, was, is), keys));
    }
    let mut outside = |parent: &NodePath, old: &Element, new: &Element| {
        for (k, was, is) in replaced(old, new).filter(|(_, was, _)| !["cSld", "spTree"].contains(&local(was))) {
            out.push((replacement(parent, k, was, is), vec![DeckKey::Sheet(part.to_owned())]));
        }
    };
    outside(&NodePath::root(), merged, made);
    if let (Some((c, old)), Some((_, new))) = (element_child(merged, "cSld"), element_child(made, "cSld")) {
        outside(&NodePath::root().child(c), old, new);
    }
    out
}

/// The child elements of `old` that `new` has another of in its place.
fn replaced<'a>(
    old: &'a Element,
    new: &'a Element,
) -> impl Iterator<Item = (usize, &'a Arc<Element>, &'a Arc<Element>)> {
    let pairs = old.children().iter().zip(new.children().iter()).enumerate();
    pairs
        .filter_map(|(k, (was, is))| Some((k, was.as_element()?, is.as_element()?)))
        .filter(|(_, was, is)| !Arc::ptr_eq(was, is))
}

/// The child `was` of the element at `parent`, at place `k`, replaced by `is`.
fn replacement(parent: &NodePath, k: usize, was: &Arc<Element>, is: &Arc<Element>) -> Patch {
    let node = |e: &Arc<Element>| vec![Node::Element(Arc::clone(e))];
    Patch::splice(parent.clone(), k, node(was), node(is))
}

/// Whether `root` is a sheet's (it has a shape tree).
pub(crate) fn is_sheet(root: &Element) -> bool {
    child(root, "cSld").and_then(|c| child(c, "spTree")).is_some()
}

#[cfg(test)]
mod tests;
