//! Owns: the sample's piece of XML with the numbers a copy keeps ([`Settled`]) put in: a
//! transform, a shape's or group's properties, a picture's fill.
//!
//! Must not: decide which are kept ([`super::boxes`]).

use super::boxes::Settled;
use ooxml_schema::orders::local::{BLIP_FILL, LINE, SHAPE_PROPERTIES};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;

/// DrawingML's namespace.
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// `owner`'s child `name` made `own` (none: taken off), in `order`'s place.
fn swapped(owner: &mut Owned, names: &[&str], own: Option<&Element>, order: ooxml_xml::owned::Order) {
    for name in names {
        if let Some(at) = owner.place(name) {
            owner.remove(at);
        }
    }
    if let Some(own) = own {
        owner.insert_ordered(Some(order), Owned::open(own));
    }
}

fn set(holder: &mut Owned, name: &str, value: &str) {
    if value.is_empty() {
        holder.remove_attr(name);
    } else {
        holder.set_attr(name, value);
    }
}

impl Settled {
    /// Whether any number stays unlike the sample's.
    pub(super) fn keeps(&self) -> bool {
        !self.kept.is_empty()
    }

    /// `transform` (the sample's) with the box kept, its turn and flips.
    pub(super) fn boxed(&self, transform: &Element) -> Element {
        let mut owned = Owned::open(transform);
        for (name, value) in &self.kept {
            match name.as_str() {
                "rot" => set(&mut owned, "rot", value),
                "fh" => set(&mut owned, "flipH", value),
                "fv" => set(&mut owned, "flipV", value),
                "x" | "y" | "w" | "h" if !value.contains(':') => {
                    let (tag, a) = match name.as_str() {
                        "x" => ("off", "x"),
                        "y" => ("off", "y"),
                        "w" => ("ext", "cx"),
                        _ => ("ext", "cy"),
                    };
                    if let Some(part) = owned.child(tag) {
                        set(part, a, value);
                    }
                }
                _ => {}
            }
        }
        owned.close()
    }

    /// `group` (the sample's transform) with each axis the copy keeps its own `mine`'s.
    fn grouped(&self, group: &Element, mine: &Element) -> Element {
        let mut owned = Owned::open(&self.boxed(group));
        for (axis, at, size) in [("x", "x", "cx"), ("y", "y", "cy")] {
            if !self.kept.contains_key(axis) {
                continue;
            }
            for (tag, a) in [("off", at), ("ext", size), ("chOff", at), ("chExt", size)] {
                if let (Some(part), Some(value)) = (owned.child(tag), child(mine, tag).and_then(|t| attr(t, a))) {
                    part.set_attr(a, value);
                }
            }
        }
        owned.close()
    }

    /// The sample's shape properties `theirs` with the numbers the copy keeps, from its own
    /// `mine`.
    pub(super) fn written(&self, theirs: &Element, mine: &Element) -> Element {
        if !self.keeps() {
            return theirs.clone();
        }
        let mut owned = Owned::open(theirs);
        let own = child(mine, "xfrm");
        if self.whole_box {
            swapped(&mut owned, &["xfrm"], own, SHAPE_PROPERTIES);
        } else if let Some(at) = owned.place("xfrm") {
            if let Some(transform) = owned.read(at) {
                let new = match own.filter(|_| local(theirs) == "grpSpPr") {
                    Some(own) => self.grouped(&transform, own),
                    None => self.boxed(&transform),
                };
                owned.remove(at);
                owned.insert(at, Owned::open(&new));
            }
        }
        if self.whole_shape {
            let own = child(mine, "prstGeom").or_else(|| child(mine, "custGeom"));
            swapped(&mut owned, &["prstGeom", "custGeom"], own, SHAPE_PROPERTIES);
        }
        let guides = |n: &&String| n.starts_with("a:");
        if !self.whole_shape && self.kept.keys().any(|n| guides(&n)) {
            if let Some(preset) = owned.child("prstGeom") {
                let list = preset.child_or_insert("avLst", None, || Owned::named(Some("a"), "avLst", Some(A)));
                for name in self.kept.keys().filter(guides) {
                    let named = |e: &Element| attr(e, "name") == Some(&name[2..]);
                    let held = list.places("gd").into_iter();
                    let held = held.into_iter().find(|at| list.read(*at).is_some_and(|g| named(&g)));
                    let own = child(mine, "prstGeom").and_then(|p| child(p, "avLst"));
                    let own = own.and_then(|l| l.child_elements().find(|g| named(g)));
                    let at = held.unwrap_or(list.len());
                    if held.is_some() {
                        list.remove(at);
                    }
                    if let Some(own) = own {
                        list.insert(at, Owned::open(own));
                    }
                }
            }
        }
        if ["lw", "lh", "lt"].iter().any(|n| self.kept.contains_key(*n)) {
            let own = child(mine, "ln");
            let line = owned.child_or_insert("ln", Some(SHAPE_PROPERTIES), || Owned::named(Some("a"), "ln", Some(A)));
            if let Some(width) = self.kept.get("lw") {
                set(line, "w", width);
            }
            for (name, tag) in [("lh", "headEnd"), ("lt", "tailEnd")] {
                if self.kept.contains_key(name) {
                    swapped(line, &[tag], own.and_then(|l| child(l, tag)), LINE);
                }
            }
        }
        owned.close()
    }

    /// The sample's picture fill `theirs` with the copy's own crop.
    pub(super) fn cropped(&self, theirs: &Element, mine: Option<&Element>) -> Element {
        let mut owned = Owned::open(theirs);
        if self.keeps() {
            let own = mine.and_then(|m| child(m, "srcRect"));
            swapped(&mut owned, &["srcRect"], own, BLIP_FILL);
        }
        owned.close()
    }
}
