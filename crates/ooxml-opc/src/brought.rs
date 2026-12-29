//! Owns: what another editor's version needs beyond the parts it changed, where this side took a part or a
//! relationship away since their base (co-authoring refresh, beside [`crate::merge`], which merges entry by
//! entry and asks no more): [`brought`] weighs three packages -- the base, ours now, theirs -- and says which of
//! their entries stay out (ours took them away, and their text uses them no more than it did), which parts
//! come from their version with what those lead to (a picture they show again, whose file went here), which
//! file of ours moves to a name of its own first (a picture or chart put since under the name of one they show), and
//! which entries of ours are kept though the base had them (an edit of ours uses one they took away, or gave
//! its id to another).
//!
//! Must not: write anything (each format's arrival does, [`Brought`]), or answer anything where neither side
//! took a part or an entry away.

use crate::name::{directory, normalize, rels_for};
use crate::write::relative_to;
use crate::{merge, OpcError, Package, Relationship, CONTENT_TYPES_PART};
use ooxml_xml::{Element, Node, QName, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Relationships.
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What an arrival does beside its own parts. Empty where nothing is needed.
#[derive(Debug, Clone, Default)]
pub struct Brought {
    /// Files of ours to move first, each with the name it moves to ([`merge::moved`]).
    pub moved: BTreeMap<String, String>,
    /// Parts of theirs to put in place whole, relationships parts included, before any merge of entries.
    pub parts: BTreeSet<String>,
    /// The relationships parts to merge with another base or other entries of theirs than the packages hold
    /// ([`merge::relinked`]'s `base` and `theirs`), whether or not their version changed them.
    pub links: BTreeMap<String, (Option<Tree>, Tree)>,
}

/// One relationships part in the three packages.
struct Links {
    source: String,
    /// Whether their version changed it: it is merged whatever [`brought`] says.
    merged: bool,
    base: Vec<Relationship>,
    ours: Vec<Relationship>,
    theirs: Vec<Relationship>,
}

/// Entries, each by its relationships part and its id.
type Entries<'a> = BTreeSet<(&'a str, &'a str)>;

/// Whether two entries are one link: the same type to the same part (however its name is spelt) or address.
fn same_link(a: &Relationship, b: &Relationship) -> bool {
    let target = |r: &'_ Relationship| r.target_part.as_deref().map_or_else(|| r.target.clone(), normalize);
    a.rel_type == b.rel_type && a.external == b.external && target(a) == target(b)
}

/// How often `part`'s content names the relationship `id`.
fn uses(package: &Package, part: &str, id: &str) -> Result<usize, OpcError> {
    fn walk(e: &Element, id: &str) -> usize {
        let named =
            |a: &&ooxml_xml::Attribute| &*a.value == id && (a.name.namespace() == Some(R) || a.name.local() == "relid");
        e.attributes().iter().filter(named).count() + e.child_elements().map(|c| walk(c, id)).sum::<usize>()
    }
    Ok(package.tree(part)?.map_or(0, |tree| walk(tree.root(), id)))
}

/// Whether `part` is something shown, its place in the text apart from it (a picture, a chart, its workbook, a
/// diagram): two may stand beside each other, where a header or the styles are one for all that relate to them.
fn is_shown(part: &str) -> bool {
    let folder = directory(part).rsplit('/').next().unwrap_or_default();
    ["media", "charts", "embeddings", "diagrams"].contains(&folder)
}

/// What `from`, another editor's version made from `base`, needs where it lands on `ours`.
///
/// # Errors
/// When a relationships part, or the content of a part whose entries are weighed, is not XML.
pub fn brought(base: &Package, ours: &Package, from: &Package) -> Result<Brought, OpcError> {
    let mut out = Brought::default();
    let here = ours.changed_parts(base);
    let taken = here
        .iter()
        .any(|name| base.has_part(name) && (!ours.has_part(name) || is_shown(name)));
    let links = weighed(base, ours, from, (&here, taken))?;
    let removed = |now: &[Relationship], links: &Links| !links.base.iter().all(|b| now.iter().any(|e| same_link(e, b)));
    if !taken && !links.values().any(|l| removed(&l.ours, l) || removed(&l.theirs, l)) {
        return Ok(out);
    }
    // the entries of theirs that stay out, and those that show a file more than the base did
    let mut left: Entries<'_> = BTreeSet::new();
    let mut again: Entries<'_> = BTreeSet::new();
    for (rels, l) in &links {
        for e in &l.theirs {
            // (a part may have two entries that are one link: their uses count together)
            let counted = |package: &Package, all: &[Relationship]| {
                let ids = all.iter().filter(|r| same_link(r, e)).map(|r| &r.id);
                ids.map(|id| uses(package, &l.source, id))
                    .sum::<Result<usize, OpcError>>()
            };
            let had = l.base.iter().any(|b| same_link(b, e));
            let more = !had || counted(from, &l.theirs)? > counted(base, &l.base)?;
            if more {
                again.insert((rels, &e.id));
                if let Some(target) = &e.target_part {
                    need(&mut out, (base, ours, from), &normalize(target))?;
                }
            } else if !l.ours.iter().any(|o| same_link(o, e)) {
                left.insert((rels, &e.id));
            }
        }
    }
    for (rels, l) in &links {
        let own = own_entries(&out, (base, ours), (rels, l), (&left, &again))?;
        let retargeted = |e: &Element| {
            let id = e.attribute(None, "Id").unwrap_or_default();
            let entry = l.theirs.iter().find(|t| t.id == id)?;
            let to = out.moved.get(&normalize(entry.target_part.as_deref()?))?;
            let ours = l.ours.iter().any(|o| same_link(o, entry)) && !again.contains(&(rels.as_str(), id));
            ours.then(|| merge::with_attribute(e, "Target", &relative_to(to, directory(&l.source))))
        };
        let Some(theirs) = from.tree(rels)? else { continue };
        let kept = entries(&theirs, |e, id| match left.contains(&(rels.as_str(), id)) {
            true => None,
            false => Some(retargeted(e).map_or_else(|| Arc::clone(e), Arc::new)),
        });
        let based = base.tree(rels)?;
        let without = based
            .as_ref()
            .and_then(|t| entries(t, |e, id| (!own.contains(id)).then(|| Arc::clone(e))));
        // (shown again where ours has no such entry, or one that leads to a file of ours moved since)
        let back = |e: &Relationship| {
            let moved = || {
                let target = e.target_part.as_deref().map(normalize);
                target.is_some_and(|t| out.moved.contains_key(&t))
            };
            again.contains(&(rels.as_str(), e.id.as_str())) && (moved() || !l.ours.iter().any(|o| same_link(o, e)))
        };
        // (theirs merge anyway: said where they merge otherwise; one only this side changed merges where theirs
        // shows again what went)
        let otherwise = match l.merged {
            true => kept.is_some() || without.is_some(),
            false => l.theirs.iter().any(back),
        };
        if otherwise {
            out.links
                .insert(rels.clone(), (without.or(based), kept.unwrap_or(theirs)));
        }
    }
    Ok(out)
}

/// The ids of the base's entries of `l` (the relationships part `rels`) that ours gave another link, or whose
/// link theirs took away and an edit of ours uses: ours are entries added here, for the merge. `left`, `again`:
/// the entries of theirs that stay out, and those that show more than the base did.
fn own_entries<'l>(
    out: &Brought,
    (base, ours): (&Package, &Package),
    (rels, l): (&str, &'l Links),
    (left, again): (&Entries<'_>, &Entries<'_>),
) -> Result<BTreeSet<&'l str>, OpcError> {
    let mut own: BTreeSet<&str> = BTreeSet::new();
    for o in &l.ours {
        let Some(b) = l.base.iter().find(|b| b.id == o.id) else {
            continue;
        };
        let moved = o
            .target_part
            .as_deref()
            .is_some_and(|t| out.moved.contains_key(&normalize(t)));
        let given = !same_link(b, o) || (moved && again.contains(&(rels, o.id.as_str())));
        let gone = !l.theirs.iter().any(|t| same_link(t, b));
        let used = uses(ours, &l.source, &o.id)?;
        // (one no content names, a slide's layout, is ours where the base's stays out)
        let out = l
            .theirs
            .iter()
            .any(|t| same_link(t, b) && left.contains(&(rels, t.id.as_str())));
        if (given && (used > 0 || out)) || (gone && used > uses(base, &l.source, &b.id)?) {
            own.insert(&o.id);
        }
    }
    Ok(own)
}

/// The relationships parts either side changed since `base` (`here`: the parts ours did), and where ours took a
/// file away or gave it other bytes (`taken`) those of each part theirs changed (one may show that file by an
/// entry neither side changed), read; none of a part this side took away.
fn weighed(
    base: &Package,
    ours: &Package,
    from: &Package,
    (here, taken): (&[String], bool),
) -> Result<BTreeMap<String, Links>, OpcError> {
    let there = from.changed_parts(base);
    let mut out = BTreeMap::new();
    let shown = there.iter().filter(|_| taken).map(|part| rels_for(part));
    let shown: Vec<String> = shown.collect();
    let all = here.iter().chain(&there).chain(&shown);
    for rels in all.filter(|name| from.has_part(name)) {
        let Some(source) = merge::source_of(rels) else { continue };
        if base.has_part(&source) && !ours.has_part(&source) {
            continue;
        }
        let read = |package: &Package| Ok::<_, OpcError>(package.relationships(&source)?.iter().cloned().collect());
        let links = Links {
            merged: there.contains(rels),
            base: read(base)?,
            ours: read(ours)?,
            theirs: read(from)?,
            source,
        };
        out.insert(rels.clone(), links);
    }
    Ok(out)
}

/// `target`, which theirs shows more than the base did, and what it leads to: brought where this side took it
/// away; one of ours under its name with other content (put there since, or changed) moved first, so that each
/// place keeps what it showed.
fn need(out: &mut Brought, (base, ours, from): (&Package, &Package, &Package), target: &str) -> Result<(), OpcError> {
    // (a part of theirs the base had not lands with their version)
    if !base.has_part(target) || !from.has_part(target) || out.parts.contains(target) {
        return Ok(());
    }
    let rels = rels_for(target);
    if ours.has_part(target) {
        let here = ours.read(target)?;
        if !is_shown(target) || here == base.read(target)? || here == from.read(target)? {
            return Ok(());
        }
        // (past the names given to the files moved before it)
        let given = out
            .moved
            .values()
            .fold(ours.clone(), |p, to| p.with_bytes(to, Arc::from([])));
        let to = merge::fresh_name(&given, from, target);
        if ours.has_part(&rels) {
            out.moved.insert(rels.clone(), rels_for(&to));
        }
        out.moved.insert(target.to_owned(), to);
    }
    out.parts.insert(target.to_owned());
    if from.has_part(&rels) {
        out.parts.insert(rels);
    }
    for next in from
        .relationships(target)?
        .iter()
        .filter_map(|r| r.target_part.as_deref())
    {
        need(out, (base, ours, from), &normalize(next))?;
    }
    Ok(())
}

/// `tree`'s entries as `keep` gives each (with its id); `None` where that changes none.
fn entries(tree: &Tree, keep: impl Fn(&Arc<Element>, &str) -> Option<Arc<Element>>) -> Option<Tree> {
    let mut changed = false;
    let children = tree.root().children().iter().filter_map(|node| {
        let Node::Element(e) = node else {
            return Some(node.clone());
        };
        let kept = keep(e, e.attribute(None, "Id").unwrap_or_default());
        changed |= !kept.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, e));
        kept.map(Node::Element)
    });
    let children = children.collect();
    changed.then(|| tree.with_root(Arc::new(tree.root().with_children(children))))
}

/// The content types of `package` with each of `parts`, put there from `from`, declared as `from` declares it;
/// `None` where they all are.
///
/// # Errors
/// When the content types are not XML.
pub fn typed(package: &Package, from: &Package, parts: &BTreeSet<String>) -> Result<Option<Tree>, OpcError> {
    let (here, there) = (package.content_types()?, from.content_types()?);
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Ok(None);
    };
    let mut children: Vec<Node> = tree.root().children().iter().cloned().collect();
    let had = children.len();
    for part in parts {
        let Some(kind) = there.of(part).filter(|kind| here.of(part) != Some(*kind)) else {
            continue;
        };
        let root = tree.root().name();
        let name = Arc::new(QName::new(root.prefix(), "Override", root.namespace()));
        let bare = Element::new(name, Vec::new(), Vec::new(), Vec::new());
        let named = merge::with_attribute(&bare, "PartName", &format!("/{part}"));
        let declared = merge::with_attribute(&named, "ContentType", kind);
        children.push(Node::Element(Arc::new(declared)));
    }
    let root = || tree.root().with_children(children.iter().cloned().collect());
    Ok((children.len() > had).then(|| tree.with_root(Arc::new(root()))))
}
