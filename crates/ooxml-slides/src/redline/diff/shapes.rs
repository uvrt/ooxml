//! Owns: a slide's shapes paired with its base version's and each pair compared: by local id,
//! then by [`match_shapes`]; a group's members within the pair the same way.
//!
//! Must not: write a part (the diff's [`super::SlideDiff::applied`] does).

use super::{kind_word, named, parts, table};
use crate::ids::{tree_members, ShapeIndex};
use crate::matching::{kind_of, match_shapes, Frame, SlideShape};
use crate::redline::Slide;
use crate::touched::canonical;
use crate::SlidesError;
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_drawingml::redline::{inserted_body, marked_body, same_text};
use ooxml_opc::{Package, Relationships};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Tree};
use std::collections::HashSet;

/// What the shapes of a slide show changed.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// Shapes replaced, by path.
    pub shapes: Vec<(Vec<usize>, Element)>,
    /// Chart parts replaced, by relationship id.
    pub charts: Vec<(String, Element)>,
    /// Label lines, in the slide's order.
    pub lines: Vec<String>,
    /// The names of shapes changed in formatting or position only.
    pub formatted: Vec<String>,
}

/// One version's slide as the walk reads it.
pub(super) struct Side<'a> {
    /// The version's package.
    pub package: &'a Package,
    /// The slide part's relationships.
    pub rels: Relationships,
    index: ShapeIndex,
}

/// One shape of a container: its path, its element and what it is read with.
struct Member<'a> {
    path: Vec<usize>,
    element: &'a Element,
    reading: Compatibility,
}

/// The shapes of `base` and `now` compared.
///
/// # Errors
/// A part that cannot be read.
pub(super) fn compare(base: Slide<'_>, now: Slide<'_>) -> Result<Found, SlidesError> {
    let (base_tree, now_tree) = (tree(base)?, tree(now)?);
    let mut walk = Walk {
        base: side(base, &base_tree)?,
        now: side(now, &now_tree)?,
        found: Found::default(),
    };
    let (b, n) = (spt_of(base_tree.root()), spt_of(now_tree.root()));
    let reading = |root: &Element| {
        let common = child(root, "cSld");
        Compatibility::powerpoint().along([Some(root), common].into_iter().flatten())
    };
    if let (Some(b), Some(n)) = (b, n) {
        walk.members(
            &members(b, &reading(base_tree.root()), &[]),
            &members(n, &reading(now_tree.root()), &[]),
        )?;
    }
    if background(base_tree.root()) != background(now_tree.root()) {
        walk.found.formatted.push("background".to_owned());
    }
    Ok(walk.found)
}

fn tree(slide: Slide<'_>) -> Result<Tree, SlidesError> {
    super::tree_of(slide.package, slide.part)
}

fn side<'a>(slide: Slide<'a>, tree: &Tree) -> Result<Side<'a>, SlidesError> {
    Ok(Side {
        package: slide.package,
        rels: slide.package.relationships(slide.part)?,
        index: ShapeIndex::of_part(tree.root()),
    })
}

fn spt_of(root: &Element) -> Option<&Element> {
    child(root, "cSld").and_then(|c| child(c, "spTree"))
}

/// The slide's background and transition, as compared.
fn background(root: &Element) -> String {
    let bg = child(root, "cSld").and_then(|c| child(c, "bg")).map(canonical);
    let transition = child(root, "transition").map(canonical);
    format!("{}|{}", bg.unwrap_or_default(), transition.unwrap_or_default())
}

/// Whether `element` holds a text body at any depth.
fn has_body(element: &Element) -> bool {
    local(element) == "txBody" || element.child_elements().any(|e| has_body(e))
}

fn members<'a>(container: &'a Element, reading: &Compatibility, prefix: &[usize]) -> Vec<Member<'a>> {
    tree_members(container, reading)
        .into_iter()
        .map(|m| {
            let mut path = prefix.to_vec();
            path.push(m.index);
            Member {
                path,
                element: m.element,
                reading: m.reading,
            }
        })
        .collect()
}

/// A group's members.
fn inner<'a>(group: &Member<'a>) -> Vec<Member<'a>> {
    members(group.element, &group.reading, &group.path)
}

/// A shape's own frame (`a:xfrm` or `p:xfrm`), EMU, where it states one.
fn frame(element: &Element) -> Option<Frame> {
    let properties = ["spPr", "grpSpPr"].iter().find_map(|n| child(element, n));
    let xfrm = properties
        .and_then(|p| child(p, "xfrm"))
        .or_else(|| child(element, "xfrm"))?;
    let num = |e: Option<&Element>, name: &str| e.and_then(|e| attr(e, name)).and_then(|v| v.parse().ok());
    let (off, ext) = (child(xfrm, "off"), child(xfrm, "ext"));
    Some((num(off, "x")?, num(off, "y")?, num(ext, "cx")?, num(ext, "cy")?))
}

/// `base`'s and `now`'s members paired: (base, now) indexes, either side missing for a
/// shape only one has; now's order, then the base's shapes left in its order.
fn paired(walk: &Walk<'_>, base: &[Member<'_>], now: &[Member<'_>]) -> Vec<(Option<usize>, Option<usize>)> {
    let local = |side: &Side<'_>, m: &Member<'_>| side.index.local_at(&m.path).map(str::to_owned);
    let mut with: Vec<Option<usize>> = vec![None; now.len()];
    let mut taken: HashSet<usize> = HashSet::new();
    for (j, n) in now.iter().enumerate() {
        let Some(id) = local(&walk.now, n) else { continue };
        let found = base.iter().enumerate().find(|(i, b)| {
            !taken.contains(i)
                && local(&walk.base, b).as_deref() == Some(&id)
                && kind_of(b.element) == kind_of(n.element)
        });
        if let (Some((i, _)), Some(slot)) = (found, with.get_mut(j)) {
            *slot = Some(i);
            taken.insert(i);
        }
    }
    let rest_b: Vec<usize> = (0..base.len()).filter(|i| !taken.contains(i)).collect();
    let rest_n: Vec<usize> = (0..now.len())
        .filter(|j| with.get(*j).is_some_and(Option::is_none))
        .collect();
    let read = |list: &[usize], members: &[Member<'_>]| -> Vec<SlideShape> {
        list.iter()
            .filter_map(|&k| members.get(k))
            .map(|m| SlideShape::read(m.element, None, frame(m.element)))
            .collect()
    };
    let (shapes_b, shapes_n) = (read(&rest_b, base), read(&rest_n, now));
    for group in match_shapes(&[(0u8, shapes_b.as_slice()), (1u8, shapes_n.as_slice())]) {
        let (Some(b), Some(n)) = (group.on(&0), group.on(&1)) else {
            continue;
        };
        let (Some(&i), Some(&j)) = (rest_b.get(b), rest_n.get(n)) else {
            continue;
        };
        let same_kind = base.get(i).map(|m| kind_of(m.element)) == now.get(j).map(|m| kind_of(m.element));
        if let (true, Some(slot)) = (same_kind, with.get_mut(j)) {
            *slot = Some(i);
            taken.insert(i);
        }
    }
    let mut out: Vec<(Option<usize>, Option<usize>)> = with.iter().enumerate().map(|(j, i)| (*i, Some(j))).collect();
    out.extend((0..base.len()).filter(|i| !taken.contains(i)).map(|i| (Some(i), None)));
    out
}

struct Walk<'a> {
    base: Side<'a>,
    now: Side<'a>,
    found: Found,
}

impl Walk<'_> {
    fn members(&mut self, base: &[Member<'_>], now: &[Member<'_>]) -> Result<(), SlidesError> {
        for pair in paired(self, base, now) {
            match pair {
                (Some(i), Some(j)) => {
                    if let (Some(b), Some(n)) = (base.get(i), now.get(j)) {
                        self.pair(b, n)?;
                    }
                }
                (None, Some(j)) => {
                    if let Some(n) = now.get(j) {
                        self.added(n);
                    }
                }
                (Some(i), None) => {
                    if let Some(b) = base.get(i) {
                        self.found
                            .lines
                            .push(format!("Removed: {} {}", kind_word(b.element), named(b.element)));
                    }
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    fn added(&mut self, n: &Member<'_>) {
        self.found
            .lines
            .push(format!("Added: {} {}", kind_word(n.element), named(n.element)));
        if has_body(n.element) {
            let marked = crate::redline::copy::marked(n.element, inserted_body);
            self.found.shapes.push((n.path.clone(), marked));
        }
    }

    fn pair(&mut self, b: &Member<'_>, n: &Member<'_>) -> Result<(), SlidesError> {
        let formatted = match kind_of(n.element) {
            "group" => {
                self.members(&inner(b), &inner(n))?;
                look(b.element, &["grpSpPr"]) != look(n.element, &["grpSpPr"])
            }
            "table" => match table::marked(b.element, n.element) {
                table::Table::Alike => false,
                table::Table::Formatted => true,
                table::Table::Marked(frame) => {
                    self.found.shapes.push((n.path.clone(), frame));
                    false
                }
                table::Table::Unaligned => {
                    self.found.lines.push(format!("Table changed: {}", named(n.element)));
                    false
                }
            },
            "chart" => self.chart(b.element, n.element)?,
            "smartart" => self.smartart(b.element, n.element)?,
            "picture" => {
                if parts::image_changed(&self.base, b.element, &self.now, n.element)? {
                    self.found.lines.push(format!("Picture changed: {}", named(n.element)));
                }
                look(b.element, &["spPr", "style"]) != look(n.element, &["spPr", "style"])
            }
            _ => self.text(b, n),
        };
        if formatted {
            self.found.formatted.push(named(n.element));
        }
        Ok(())
    }

    /// A shape's text marked where it changed: whether it changed otherwise.
    fn text(&mut self, b: &Member<'_>, n: &Member<'_>) -> bool {
        let bodies = (child(b.element, "txBody"), child(n.element, "txBody"));
        let frame_changed = look(b.element, &["spPr", "style"]) != look(n.element, &["spPr", "style"]);
        match bodies {
            (Some(old), Some(new)) if !same_text(old, new) => {
                let body = marked_body(old, new);
                if let Some(shape) = with_child(n.element, "txBody", body) {
                    self.found.shapes.push((n.path.clone(), shape));
                }
                false
            }
            (Some(old), Some(new)) => frame_changed || canonical(old) != canonical(new),
            (None, Some(new)) => {
                if let Some(shape) = with_child(n.element, "txBody", inserted_body(new)) {
                    self.found.shapes.push((n.path.clone(), shape));
                }
                false
            }
            (Some(_), None) => {
                self.found.lines.push(format!("Text removed: {}", named(n.element)));
                false
            }
            (None, None) => frame_changed,
        }
    }

    fn chart(&mut self, b: &Element, n: &Element) -> Result<bool, SlidesError> {
        let chart = parts::chart(&self.base, b, &self.now, n)?;
        if let Some((rid, root)) = chart.title {
            self.found.charts.push((rid, root));
        }
        if chart.data {
            self.found.lines.push(format!("Chart data changed: {}", named(n)));
        }
        Ok(chart.formatted || look(b, &["xfrm"]) != look(n, &["xfrm"]))
    }

    fn smartart(&mut self, b: &Element, n: &Element) -> Result<bool, SlidesError> {
        if let Some(texts) = parts::smartart_texts(&self.base, b, &self.now, n)? {
            self.found.lines.push(format!("SmartArt {}: {texts}", named(n)));
        }
        Ok(look(b, &["xfrm"]) != look(n, &["xfrm"]))
    }
}

/// The children of `element` named `names`, as compared.
fn look(element: &Element, names: &[&str]) -> String {
    element
        .child_elements()
        .filter(|e| names.contains(&local(e)))
        .map(|e| canonical(e))
        .collect::<Vec<_>>()
        .join("|")
}

/// `element` with its first child of local name `name` replaced by `new`.
fn with_child(element: &Element, name: &str, new: Element) -> Option<Element> {
    crate::reshape::replaced_at(element, &crate::reshape::child_path(element, &[name])?, new)
}
