//! Owns: a deck's review comments merged by comment where another editor's version lands
//! (co-authoring refresh, phase 4 CF-D3). The parts that hold them ([`Kind`]) -- a slide's
//! modern threads (`p188:cmLst`) or legacy comments (`p:cmLst`), the modern authors
//! (`p188:authorLst`) and the legacy ones (`p:cmAuthorLst`) -- merged three ways, from the
//! version their save was made from (the base), theirs and the part here, by unit: a thread's
//! head (the thread less its replies) and each of its replies by GUID, a legacy comment by
//! its author and index ([`merged`]); an author by id, else by name, one of ours that theirs
//! holds under another id taking theirs, the comments of ours naming it renamed with it
//! ([`authors_merged`], [`Renames`]). Each unit is theirs where they changed it, else as it is
//! here; one only ours added is kept, a thread or a reply where its `created` puts it (theirs
//! first at one moment, as PowerPoint orders threads by `created`). What a version changed,
//! by unit ([`changes`]), by which a step of ours that changed what theirs changed -- the same
//! unit, or a thread one side removed and the other changed -- is handed back
//! ([`Changes::meets`]); authors never meet.
//!
//! Must not: decide what is handed back (the arrival does), or read a part: it is handed trees.

use super::P188;
use crate::new_parts::P;
use ooxml_xml::view::{attr, local};
use ooxml_xml::{Attribute, Element, Node, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A part that holds comments or their authors, by its root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A slide's modern threads.
    Threads,
    /// The modern authors.
    Authors,
    /// A slide's legacy comments.
    Legacy,
    /// The legacy authors.
    LegacyAuthors,
}

impl Kind {
    /// The kind of the part whose root is `root`; `None` for any other part.
    #[must_use]
    pub fn of(root: &Element) -> Option<Kind> {
        match (root.name().namespace(), local(root)) {
            (Some(P188), "cmLst") => Some(Kind::Threads),
            (Some(P188), "authorLst") => Some(Kind::Authors),
            (Some(P), "cmLst") => Some(Kind::Legacy),
            (Some(P), "cmAuthorLst") => Some(Kind::LegacyAuthors),
            _ => None,
        }
    }

    /// Whether it lists authors.
    #[must_use]
    pub fn is_authors(self) -> bool {
        matches!(self, Kind::Authors | Kind::LegacyAuthors)
    }

    /// The local name of its units.
    fn unit(self) -> &'static str {
        match self {
            Kind::Threads | Kind::Legacy => "cm",
            Kind::Authors => "author",
            Kind::LegacyAuthors => "cmAuthor",
        }
    }

    /// A unit's key: its id; a legacy comment's author and index.
    fn key(self, unit: &Element) -> Option<String> {
        match self {
            Kind::Legacy => Some(format!("{}.{}", attr(unit, "authorId")?, attr(unit, "idx")?)),
            _ => attr(unit, "id").map(str::to_owned),
        }
    }
}

/// Each author id of ours (here) that lands under another: id here to id merged.
pub type Renames = BTreeMap<String, String>;

/// What a version changed in one comments part, by unit: each thread head, reply (as
/// `<thread>/<reply>`) or legacy comment changed, added or removed, and the threads removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    units: BTreeSet<String>,
    removed: BTreeSet<String>,
}

impl Changes {
    /// Whether it changed nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    /// Whether it meets `other`, a change of the same part from the same version: both
    /// changed one unit, or one removed a thread the other changed (its head or a reply).
    #[must_use]
    pub fn meets(&self, other: &Changes) -> bool {
        let gone = |a: &Changes, b: &Changes| {
            a.removed.iter().any(|t| {
                b.units
                    .iter()
                    .any(|u| u == t || u.strip_prefix(t.as_str()).is_some_and(|r| r.starts_with('/')))
            })
        };
        !self.units.is_disjoint(&other.units) || gone(self, other) || gone(other, self)
    }
}

/// `tree`'s root, where there is one.
fn root_of(tree: Option<&Tree>) -> Option<&Element> {
    tree.map(|t| t.root().as_ref())
}

/// The units of `root` (a part of `kind`), keyed, in order.
fn units(kind: Kind, root: Option<&Element>) -> Vec<(String, Arc<Element>)> {
    root.into_iter()
        .flat_map(|r| r.child_elements())
        .filter(|e| local(e) == kind.unit())
        .filter_map(|e| Some((kind.key(e)?, Arc::clone(e))))
        .collect()
}

/// A thread's replies, keyed by GUID, in order.
fn replies(thread: &Element) -> Vec<(String, Arc<Element>)> {
    thread
        .child_elements()
        .filter(|e| local(e) == "replyLst")
        .flat_map(|list| list.child_elements())
        .filter(|e| local(e) == "reply")
        .filter_map(|e| Some((attr(e, "id")?.to_owned(), Arc::clone(e))))
        .collect()
}

/// A thread's head: the thread without its replies.
fn head(thread: &Element) -> Element {
    let children = thread
        .children()
        .iter()
        .filter(|n| n.as_element().is_none_or(|e| local(e) != "replyLst"))
        .cloned()
        .collect();
    thread.with_children(children)
}

/// What `after` changed in a part of `kind` against `before` (either `None`: no part); an
/// authors part changes nothing that meets.
#[must_use]
pub fn changes(kind: Kind, before: Option<&Element>, after: Option<&Element>) -> Changes {
    let mut out = Changes::default();
    if kind.is_authors() {
        return out;
    }
    let (b, a): (BTreeMap<_, _>, BTreeMap<_, _>) = (
        units(kind, before).into_iter().collect(),
        units(kind, after).into_iter().collect(),
    );
    let keys: BTreeSet<&String> = b.keys().chain(a.keys()).collect();
    for key in keys {
        let (x, y) = (b.get(key), a.get(key));
        if x.zip(y).is_some_and(|(x, y)| Arc::ptr_eq(x, y) || x == y) {
            continue;
        }
        if kind == Kind::Legacy {
            out.units.insert(key.clone());
            continue;
        }
        if x.is_none() || y.is_none() || x.zip(y).is_some_and(|(x, y)| head(x) != head(y)) {
            out.units.insert(key.clone());
        }
        if y.is_none() {
            out.removed.insert(key.clone());
        }
        let (rb, ra): (BTreeMap<_, _>, BTreeMap<_, _>) = (
            x.map(|x| replies(x)).unwrap_or_default().into_iter().collect(),
            y.map(|y| replies(y)).unwrap_or_default().into_iter().collect(),
        );
        for reply in rb.keys().chain(ra.keys()) {
            if rb.get(reply) != ra.get(reply) {
                out.units.insert(format!("{key}/{reply}"));
            }
        }
    }
    out
}

/// `element` with every `authorId` that `renames` names renamed, below it too; itself where
/// none is.
fn renamed(element: &Arc<Element>, renames: &Renames) -> Arc<Element> {
    if renames.is_empty() {
        return Arc::clone(element);
    }
    let mut changed = false;
    let attributes: Vec<Attribute> = element
        .attributes()
        .iter()
        .map(|a| match renames.get(&*a.value) {
            Some(new) if a.name.namespace().is_none() && a.name.local() == "authorId" => {
                changed = true;
                Attribute {
                    name: Arc::clone(&a.name),
                    value: Arc::from(new.as_str()),
                }
            }
            _ => a.clone(),
        })
        .collect();
    let children: Vec<Node> = element
        .children()
        .iter()
        .map(|n| match n {
            Node::Element(e) => {
                let made = renamed(e, renames);
                changed |= !Arc::ptr_eq(&made, e);
                Node::Element(made)
            }
            other => other.clone(),
        })
        .collect();
    if !changed {
        return Arc::clone(element);
    }
    let mut head = (**element.head()).clone();
    head.attributes = attributes.into();
    Arc::new(Element::from_head(Arc::new(head), children.into_iter().collect()))
}

/// The part of `kind` (threads or legacy comments) merged where theirs lands: `here` (the
/// part here, its authors renamed by `renames`) with `theirs` (made from `base`), maybe left
/// without a unit (a slide's comments then go: [`super::rewired`]); `None` where neither
/// side has the part.
#[must_use]
pub fn merged(
    kind: Kind,
    base: Option<&Tree>,
    here: Option<&Tree>,
    theirs: Option<&Tree>,
    renames: &Renames,
) -> Option<Tree> {
    let here = here.map(|h| h.with_root(renamed(h.root(), renames)));
    let backbone = theirs.or(here.as_ref())?;
    let b: BTreeMap<String, Arc<Element>> = units(kind, root_of(base)).into_iter().collect();
    let h: Vec<(String, Arc<Element>)> = units(kind, root_of(here.as_ref()));
    let hm: BTreeMap<&String, &Arc<Element>> = h.iter().map(|(k, e)| (k, e)).collect();
    let t = units(kind, root_of(theirs));
    let tk: BTreeSet<&String> = t.iter().map(|(k, _)| k).collect();
    let mut nodes: Vec<Node> = Vec::new();
    for node in backbone.root().children().iter() {
        let Some(unit) = node.as_element().filter(|e| local(e) == kind.unit()) else {
            nodes.push(node.clone());
            continue;
        };
        let Some(key) = kind.key(unit) else {
            nodes.push(node.clone());
            continue;
        };
        if theirs.is_none() {
            // (theirs removed the part: only what ours added since the base stays)
            if !b.contains_key(&key) {
                nodes.push(node.clone());
            }
            continue;
        }
        let made = match (b.get(&key), hm.get(&key)) {
            // unchanged by theirs: as it is here
            (Some(before), mine) if before == unit => mine.map(|m| Arc::clone(m)),
            (Some(before), Some(mine)) if kind == Kind::Threads => Some(thread_merged(before, mine, unit)),
            _ => Some(Arc::clone(unit)),
        };
        nodes.extend(made.map(Node::Element));
    }
    if theirs.is_some() {
        for (key, unit) in &h {
            if !b.contains_key(key) && !tk.contains(key) {
                placed(&mut nodes, unit, kind == Kind::Threads);
            }
        }
    }
    Some(backbone.with_root(Arc::new(backbone.root().with_children(nodes.into_iter().collect()))))
}

/// `unit` among `nodes`: before the first unit `created` later (where `by_created`; theirs
/// first at one moment), else at the end.
fn placed(nodes: &mut Vec<Node>, unit: &Arc<Element>, by_created: bool) {
    let created = attr(unit, "created").unwrap_or_default();
    let at = by_created
        .then(|| {
            nodes.iter().position(|n| {
                n.as_element()
                    .is_some_and(|e| local(e) == local(unit) && attr(e, "created").unwrap_or_default() > created)
            })
        })
        .flatten()
        .unwrap_or(nodes.len());
    nodes.insert(at, Node::Element(Arc::clone(unit)));
}

/// A thread both have, changed by theirs (`theirs`, from `base`) and maybe here (`here`): its
/// head theirs where they changed it, else ours; its replies merged by GUID.
fn thread_merged(base: &Element, here: &Arc<Element>, theirs: &Arc<Element>) -> Arc<Element> {
    let chosen = if head(theirs) == head(base) { here } else { theirs };
    let b: BTreeMap<String, Arc<Element>> = replies(base).into_iter().collect();
    let h = replies(here);
    let hm: BTreeMap<&String, &Arc<Element>> = h.iter().map(|(k, e)| (k, e)).collect();
    let t = replies(theirs);
    let tk: BTreeSet<&String> = t.iter().map(|(k, _)| k).collect();
    let mut nodes: Vec<Node> = Vec::new();
    for (key, reply) in &t {
        let made = match b.get(key) {
            Some(before) if before == reply => hm.get(key).map(|m| Arc::clone(m)),
            _ => Some(Arc::clone(reply)),
        };
        nodes.extend(made.map(Node::Element));
    }
    for (key, reply) in &h {
        if !b.contains_key(key) && !tk.contains(key) {
            placed(&mut nodes, reply, true);
        }
    }
    let list = [theirs, here]
        .into_iter()
        .flat_map(|e| e.child_elements())
        .find(|e| local(e) == "replyLst")
        .map(|list| list.with_children(nodes.iter().cloned().collect()));
    let mut children: Vec<Node> = chosen
        .children()
        .iter()
        .filter(|n| n.as_element().is_none_or(|e| local(e) != "replyLst"))
        .cloned()
        .collect();
    if let Some(list) = list.filter(|_| !nodes.is_empty()) {
        // measured: the replies before the thread's text
        let at = children
            .iter()
            .position(|n| n.as_element().is_some_and(|e| local(e) == "txBody"))
            .unwrap_or(children.len());
        children.insert(at, Node::Element(Arc::new(list)));
    }
    Arc::new(chosen.with_children(children.into_iter().collect()))
}

/// The authors part of `kind` merged where theirs lands: theirs (made from `base`; `None`:
/// removed) with every author here it does not hold by id or name; an author of ours that
/// theirs holds by name under another id takes theirs, and a legacy author of ours whose id
/// theirs gives another name a new one -- each such id in [`Renames`].
#[must_use]
pub fn authors_merged(kind: Kind, here: &Tree, theirs: Option<&Tree>) -> (Tree, Renames) {
    let mut renames = Renames::new();
    let Some(backbone) = theirs else {
        return (here.clone(), renames);
    };
    let t = units(kind, Some(backbone.root()));
    let h = units(kind, Some(here.root()));
    let name = |e: &Element| attr(e, "name").unwrap_or_default().to_owned();
    let mut nodes: Vec<Node> = backbone.root().children().iter().cloned().collect();
    let mut next = t
        .iter()
        .chain(&h)
        .filter_map(|(id, _)| id.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    for (id, author) in &h {
        let same_id = t.iter().find(|(k, _)| k == id);
        let same_name = t.iter().find(|(_, e)| name(e) == name(author));
        match (same_id, same_name) {
            (Some((_, e)), _) if kind == Kind::Authors || name(e) == name(author) => {}
            (_, Some((theirs_id, _))) => {
                renames.insert(id.clone(), theirs_id.clone());
            }
            (Some(_), None) => {
                next += 1;
                let fresh = next.to_string();
                renames.insert(id.clone(), fresh.clone());
                let mut head = (**author.head()).clone();
                head.attributes = author
                    .attributes()
                    .iter()
                    .map(|a| match a.name.local() {
                        "id" if a.name.namespace().is_none() => Attribute {
                            name: Arc::clone(&a.name),
                            value: Arc::from(fresh.as_str()),
                        },
                        _ => a.clone(),
                    })
                    .collect::<Vec<_>>()
                    .into();
                nodes.push(Node::Element(Arc::new(Element::from_head(
                    Arc::new(head),
                    author.children().clone(),
                ))));
            }
            (None, None) => nodes.push(Node::Element(Arc::clone(author))),
        }
    }
    let root = backbone.root().with_children(nodes.into_iter().collect());
    (backbone.with_root(Arc::new(root)), renames)
}

#[cfg(test)]
mod tests;
