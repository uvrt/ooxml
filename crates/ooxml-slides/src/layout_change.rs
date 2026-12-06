//! Owns: a finished slide moved onto another layout as PowerPoint's Layout menu does it
//! (pptx-agent 0.1's `edit/layoutchange.py`, measured in PowerPoint 16 in 0.1's round 7, A1-A9,
//! B2 and the follow-up's A2): which of the slide's placeholders goes to which of the layout's
//! ([`Plan`]), and the slide's shape tree rewritten for it ([`apply`]):
//! 1. empty placeholders go; the layout's placeholders the slide then lacks are added empty
//!    (`new_parts::slide::applied`), with the ids the caller drew before the empty ones went;
//!    date, footer and slide-number placeholders are never added, and an empty one takes its
//!    kind's place on the layout, or goes;
//! 2. filled placeholders match by kind, never by name: a title a title or centred title; text
//!    a content, body or subtitle placeholder, the same type first; a picture a picture or
//!    content one; a table a table or content one; a chart any but a title, text or footer one;
//! 3. within a kind both sides are sorted by idx (then tree order) and paired in that order;
//! 4. a matched placeholder takes the layout's type, orient and idx (no `type="obj"`; its `sz`
//!    goes but a footer's) and loses its own box -- a picture into a picture placeholder is
//!    cropped to fill the new box, into a content one drawn at its own size, made smaller to fit
//!    and centred; a table takes the box's place and width, its columns and cells' side insets
//!    scaled; a chart takes the box;
//! 5. a filled placeholder with no match is an orphan: idx `4294967295`, its box written on it,
//!    snapped to the slide's nearer side (a centre at the middle goes left);
//! 6. the placeholders gather where the first one was: matched and new in the layout's order,
//!    orphans last; other shapes keep their order around them.
//!
//! Must not: resolve inheritance or read images (the caller hands where each placeholder is
//! drawn and each layout box, [`Given`]), draw ids, or change a relationship but the slide's
//! layout ([`with_layout`]).

use crate::new_parts::slide::applied;
use ooxml_opc::name::{directory, normalize, rels_for};
use ooxml_opc::write::{relative_to, with_relationship};
use ooxml_opc::{OpcError, Package};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local, text};
use ooxml_xml::Element;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The idx PowerPoint gives a placeholder its new layout has no place for (A5).
pub const ORPHAN_IDX: &str = "4294967295";
/// The density a picture that states none is drawn at: PowerPoint for Mac drew a 4x4 px PNG
/// 2x2 pt (round 7, A2).
pub const DEFAULT_DPI: f64 = 144.0;
/// A table cell's side inset where its `tcPr` states none (ECMA-376, 21.1.3.17).
const CELL_MARGIN: i64 = 91_440;
const TITLES: [&str; 2] = ["title", "ctrTitle"];
const FOOTERS: [&str; 4] = ["dt", "ftr", "sldNum", "hdr"];
const TABLE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const REL_LAYOUT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";

/// A box, EMU: x, y, width, height.
pub type Emu = (i64, i64, i64, i64);

/// Where a slide placeholder is drawn on its old layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    /// Its box on the slide.
    pub bounds: Emu,
    /// Its frame's rotation (1/60000 degree) and flips, which an orphan without a frame of
    /// its own keeps from the frame it inherited.
    pub turn: (i64, bool, bool),
}

/// What an image says of its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Image {
    /// Its pixels, where its header says.
    pub pixels: Option<(u32, u32)>,
    /// Dots per inch, across and down (whole, [`DEFAULT_DPI`] where it states none).
    pub dpi: (f64, f64),
}

/// What the caller knows of the deck for [`apply`].
pub struct Given<'a> {
    /// The slide's width.
    pub slide_width: i64,
    /// The language a new placeholder's empty paragraph is in.
    pub language: &'a str,
    /// The ids of the new placeholders, [`Plan::new_ids`] of them.
    pub new_ids: &'a [u64],
    /// Where the slide's placeholder (by its shape id) is drawn now.
    pub drawn: &'a dyn Fn(&str) -> Option<Drawn>,
    /// Where the layout's placeholder (by its shape id) is drawn.
    pub layout_box: &'a dyn Fn(&str) -> Option<Emu>,
    /// The image the slide's relationship (its id) leads to; `None` where there is none.
    pub image: &'a dyn Fn(&str) -> Option<Image>,
}

/// What [`apply`] did, by shape id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    /// Each filled placeholder that found a place, and the layout placeholder's id.
    pub matched: Vec<(String, String)>,
    /// The empty placeholders the layout gave.
    pub added: Vec<String>,
    /// The empty placeholders that went.
    pub removed: Vec<String>,
    /// Content with no place on the layout, and what kind of placeholder it lacked
    /// ("title", "content or text", ...).
    pub orphans: Vec<(String, &'static str)>,
    /// Each matched placeholder whose own box was dropped for the layout's, and that box.
    pub boxes_dropped: Vec<(String, Emu)>,
}

/// A group of placeholders paired together: their class, and their type where the pairing
/// wants the same type.
type Group = (Class, Option<String>);

/// A placeholder of a shape tree.
#[derive(Debug, Clone)]
struct Item {
    /// Its place among the tree's element children.
    order: usize,
    tag: String,
    /// Its `p:ph`'s type; `None` for a content one (`obj` or none).
    kind: Option<String>,
    idx: u64,
    id: String,
    filled: bool,
    class: Class,
}

/// The class a placeholder's content matches within (A2 and the follow-up's A2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Class {
    Title,
    Text,
    Picture,
    Table,
    Frame,
    Footer,
}

impl Item {
    fn what(&self) -> &'static str {
        match (self.class, self.kind.as_deref()) {
            (Class::Title, _) => "title",
            (Class::Text, _) => "content or text",
            (Class::Picture, _) => "picture or content",
            (Class::Table, _) => "table or content",
            (Class::Frame, _) => "content, table or picture",
            (Class::Footer, Some("dt")) => "date",
            (Class::Footer, Some("ftr")) => "footer",
            (Class::Footer, Some("sldNum")) => "slide-number",
            (Class::Footer, _) => "header",
        }
    }

    /// Whether the layout placeholder `offered` takes content of this one's class.
    fn accepts(&self, offered: &Item) -> bool {
        let kind = offered.kind.as_deref();
        match self.class {
            Class::Title => kind.is_some_and(|k| TITLES.contains(&k)),
            Class::Text => matches!(kind, None | Some("body" | "subTitle")) || offered.kind == self.kind,
            Class::Picture => matches!(kind, None | Some("pic")),
            Class::Table => matches!(kind, None | Some("tbl")),
            // a chart takes any placeholder but a title, a text-only or a footer one
            Class::Frame => {
                !kind.is_some_and(|k| TITLES.contains(&k) || FOOTERS.contains(&k) || k == "body" || k == "subTitle")
            }
            Class::Footer => kind == self.kind.as_deref(),
        }
    }
}

/// Which of a slide's placeholders goes where on a layout.
#[derive(Debug, Clone)]
pub struct Plan {
    items: Vec<Item>,
    offered: Vec<Item>,
    /// Each item's layout placeholder (an index into `offered`).
    pairs: BTreeMap<usize, usize>,
}

impl Plan {
    /// The plan for the slide part's root `slide` and the layout part's root `layout`; `None`
    /// where either has no shape tree.
    #[must_use]
    pub fn new(slide: &Element, layout: &Element) -> Option<Plan> {
        let items = placeholders(shape_tree(slide)?);
        let offered = placeholders(shape_tree(layout)?);
        // a date, footer or slide number, empty or not, takes its kind's place (A2, d)
        let numbered = || items.iter().enumerate();
        let candidates: Vec<usize> = numbered()
            .filter(|(_, i)| i.filled)
            .chain(numbered().filter(|(_, i)| !i.filled && i.class == Class::Footer))
            .map(|(k, _)| k)
            .collect();
        let pairs = pair(&items, &candidates, &offered);
        Some(Plan { items, offered, pairs })
    }

    /// The layout placeholders the slide lacks once it is on the layout: how many new ids
    /// [`apply`] takes.
    #[must_use]
    pub fn new_ids(&self) -> usize {
        self.missing().len()
    }

    fn missing(&self) -> Vec<usize> {
        let taken: Vec<usize> = self.pairs.values().copied().collect();
        self.offered
            .iter()
            .enumerate()
            .filter(|(k, o)| !taken.contains(k) && o.tag == "sp" && o.class != Class::Footer)
            .map(|(k, _)| k)
            .collect()
    }

    /// Whether the slide's placeholder `k` goes (empty, with no place).
    fn gone(&self, k: usize) -> bool {
        self.items.get(k).is_some_and(|i| !i.filled) && !self.pairs.contains_key(&k)
    }
}

/// `items[candidates]` paired with `offered`: the same type first, then a compatible one, each
/// side sorted by idx and tree order and paired in that order (A2, A3).
fn pair(items: &[Item], candidates: &[usize], offered: &[Item]) -> BTreeMap<usize, usize> {
    let mut pairs = BTreeMap::new();
    for exact in [true, false] {
        // groups in the order their first member comes, each its key and its members
        let mut groups: Vec<(Group, Vec<(usize, &Item)>)> = Vec::new();
        for (k, item) in candidates
            .iter()
            .filter(|k| !pairs.contains_key(*k))
            .filter_map(|&k| Some((k, items.get(k)?)))
        {
            let key = (item.class, if exact { item.kind.clone() } else { None });
            match groups.iter_mut().find(|(g, _)| *g == key) {
                Some((_, members)) => members.push((k, item)),
                None => groups.push((key, vec![(k, item)])),
            }
        }
        for (_, mut group) in groups {
            group.sort_by_key(|(_, i)| (i.idx, i.order));
            let Some(&(_, lead)) = group.first() else { continue };
            let taken: Vec<usize> = pairs.values().copied().collect();
            let mut free: Vec<(usize, &Item)> = offered
                .iter()
                .enumerate()
                .filter(|(o, place)| !taken.contains(o) && lead.accepts(place) && (!exact || place.kind == lead.kind))
                .collect();
            free.sort_by_key(|(_, place)| (place.idx, place.order));
            for ((k, _), (o, _)) in group.into_iter().zip(free) {
                pairs.insert(k, o);
            }
        }
    }
    pairs
}

fn shape_tree(root: &Element) -> Option<&Element> {
    child(root, "cSld").and_then(|c| child(c, "spTree"))
}

/// The non-visual container of a shape kind that can be a placeholder here.
fn non_visual(tag: &str) -> Option<&'static str> {
    match tag {
        "sp" => Some("nvSpPr"),
        "pic" => Some("nvPicPr"),
        "graphicFrame" => Some("nvGraphicFramePr"),
        _ => None,
    }
}

fn ph_of(shape: &Element) -> Option<&Element> {
    let nv = child(shape, non_visual(local(shape))?)?;
    child(nv, "nvPr").and_then(|n| child(n, "ph"))
}

fn id_of(shape: &Element) -> String {
    non_visual(local(shape))
        .and_then(|nv| child(shape, nv))
        .and_then(|nv| child(nv, "cNvPr"))
        .and_then(|c| attr(c, "id"))
        .unwrap_or("?")
        .to_owned()
}

/// The tree's top-level placeholders that are shapes, pictures or frames.
fn placeholders(tree: &Element) -> Vec<Item> {
    elements(tree)
        .enumerate()
        .filter_map(|(order, shape)| {
            let ph = ph_of(shape)?;
            let tag = local(shape).to_owned();
            let kind = attr(ph, "type").filter(|k| *k != "obj").map(str::to_owned);
            let idx = attr(ph, "idx")
                .filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|i| i.parse().ok())
                .unwrap_or(0);
            let class = match (tag.as_str(), kind.as_deref()) {
                ("pic", _) => Class::Picture,
                ("graphicFrame", _) => {
                    let data = child(shape, "graphic").and_then(|g| child(g, "graphicData"));
                    if data.and_then(|d| attr(d, "uri")) == Some(TABLE_URI) {
                        Class::Table
                    } else {
                        Class::Frame
                    }
                }
                (_, Some(k)) if TITLES.contains(&k) => Class::Title,
                (_, Some(k)) if FOOTERS.contains(&k) => Class::Footer,
                _ => Class::Text,
            };
            Some(Item {
                order,
                filled: filled(shape),
                id: id_of(shape),
                tag,
                kind,
                idx,
                class,
            })
        })
        .collect()
}

/// Whether a slide placeholder holds anything: a picture, a frame, or text (a field counts).
fn filled(shape: &Element) -> bool {
    if local(shape) != "sp" {
        return true;
    }
    let Some(body) = child(shape, "txBody") else {
        return false;
    };
    fn any(element: &Element, test: &dyn Fn(&Element) -> bool) -> bool {
        test(element) || elements(element).any(|e| any(e, test))
    }
    any(body, &|e| local(e) == "fld" || (local(e) == "t" && !text(e).is_empty()))
}

/// The slide part's root `slide` moved onto the layout part's root `layout` by `plan`, and
/// what that did; `None` where either has no shape tree.
#[must_use]
pub fn apply(plan: &Plan, slide: &Element, layout: &Element, given: &Given<'_>) -> Option<(Element, Change)> {
    let layout_shapes: Vec<&Element> = elements(shape_tree(layout)?).collect();
    let mut root = Owned::open(slide);
    let tree = root.child("cSld")?.child("spTree")?;
    let places: Vec<usize> = tree.elements().into_iter().map(|(at, _)| at).collect();
    let mut change = Change::default();
    let mut block: BTreeMap<usize, Owned> = BTreeMap::new();
    let mut orphans = Vec::new();
    for (k, item) in plan.items.iter().enumerate() {
        if plan.gone(k) {
            change.removed.push(item.id.clone());
            continue;
        }
        let shape = tree.at(*places.get(item.order)?)?;
        match plan.pairs.get(&k).and_then(|&o| plan.offered.get(o)) {
            Some(place) => {
                moved(shape, item, place, layout_shapes.get(place.order)?, given, &mut change)?;
                block.insert(place.order, shape.clone());
            }
            None => {
                orphaned(shape, item, given)?;
                change.orphans.push((item.id.clone(), item.what()));
                orphans.push(shape.clone());
            }
        }
    }
    let mut fresh = given.new_ids.iter();
    for place in plan.missing().into_iter().filter_map(|o| plan.offered.get(o)) {
        let id = *fresh.next()?;
        let made = applied(layout_shapes.get(place.order)?, id, given.language);
        change.added.push(id.to_string());
        block.insert(place.order, Owned::open(&made));
    }
    gathered(tree, &places, &plan.items, block.into_values().chain(orphans))?;
    Some((root.close(), change))
}

/// A filled placeholder `item` (`shape`) put in the layout placeholder `place` (`source`):
/// its `p:ph` the layout's, its own box dropped -- a picture, table or chart fitted to the
/// layout's.
fn moved(
    shape: &mut Owned,
    item: &Item,
    place: &Item,
    source: &Element,
    given: &Given<'_>,
    change: &mut Change,
) -> Option<()> {
    let target = (given.layout_box)(&place.id);
    if let Some(own) = own_box(shape) {
        change.boxes_dropped.push((item.id.clone(), own));
    }
    rewrite_ph(shape, ph_of(source)?, item.class == Class::Footer)?;
    if item.class == Class::Table {
        into_table(shape, target);
    } else if item.tag == "graphicFrame" {
        if let Some(target) = target {
            write_xfrm(shape, target, None);
        }
    } else if let Some(at) = xfrm_holder(shape).and_then(|h| h.place("xfrm")) {
        xfrm_holder(shape)?.remove(at);
    }
    if item.tag == "pic" {
        let facts = embed(shape).and_then(|rid| (given.image)(&rid));
        if place.kind.as_deref() == Some("pic") {
            into_picture(shape, target, facts);
        } else {
            into_content(shape, target, facts);
        }
    }
    change.matched.push((item.id.clone(), place.id.clone()));
    Some(())
}

/// A filled placeholder `item` (`shape`) with no place: idx [`ORPHAN_IDX`], drawn where it
/// was, snapped to the slide's nearer side (A5); a frame of its own made from the one it
/// inherited, its turn kept.
fn orphaned(shape: &mut Owned, item: &Item, given: &Given<'_>) -> Option<()> {
    // where it is drawn, read while the slide is still on its old layout
    let drawn = (given.drawn)(&item.id);
    let had_own = own_box(shape).is_some();
    ph_owned(shape)?.set_attr("idx", ORPHAN_IDX);
    if let Some(Drawn {
        bounds: (x, y, w, h),
        turn,
    }) = drawn
    {
        #[allow(clippy::cast_precision_loss)]
        let left = (x as f64) + (w as f64) / 2.0 <= (given.slide_width as f64) / 2.0;
        let x = if left { 0 } else { given.slide_width - w };
        write_xfrm(shape, (x, y, w, h), (!had_own).then_some(turn));
    }
    Some(())
}

/// `tree` (whose element children were at `places`, the placeholders among them `items`) with
/// its placeholders gathered into one block where the first one was: `block`; the other shapes
/// before it kept before it, the rest after it.
fn gathered(tree: &mut Owned, places: &[usize], items: &[Item], block: impl Iterator<Item = Owned>) -> Option<()> {
    let skip = |name: &str| matches!(name, "nvGrpSpPr" | "grpSpPr" | "extLst");
    let held: Vec<usize> = items.iter().map(|i| i.order).collect();
    let others: Vec<usize> = tree
        .elements()
        .into_iter()
        .enumerate()
        .filter(|(order, (_, name))| !skip(name) && !held.contains(order))
        .map(|(order, _)| order)
        .collect();
    let before = items
        .first()
        .map_or(0, |first| others.iter().filter(|&&o| o < first.order).count());
    let mut moving: BTreeMap<usize, Owned> = BTreeMap::new();
    for (order, &at) in places.iter().enumerate().rev() {
        if others.contains(&order) || held.contains(&order) {
            let taken = tree.remove(at)?;
            if others.contains(&order) {
                moving.insert(order, taken);
            }
        }
    }
    let mut kept: Vec<Owned> = others.iter().filter_map(|o| moving.remove(o)).collect();
    let after = kept.split_off(before.min(kept.len()));
    let anchor = tree.place("grpSpPr").or_else(|| tree.place("nvGrpSpPr"));
    let first = anchor.map_or(0, |a| tree.after(a));
    for (k, shape) in kept.into_iter().chain(block).chain(after).enumerate() {
        tree.insert(first + k, shape);
    }
    Some(())
}

/// The shape's `p:ph`, opened.
fn ph_owned(shape: &mut Owned) -> Option<&mut Owned> {
    let nv = non_visual(shape.local())?;
    shape.child(nv)?.child("nvPr")?.child("ph")
}

/// The picture's image's relationship id.
fn embed(shape: &mut Owned) -> Option<String> {
    let blip = shape.child("blipFill")?.read_child("blip")?;
    blip.attributes()
        .iter()
        .find(|a| a.name.local() == "embed" && a.name.namespace().is_some_and(|n| n.ends_with("/relationships")))
        .map(|a| a.value.to_string())
}

/// What holds a shape's own frame: a frame itself, else its `p:spPr`.
fn xfrm_holder(shape: &mut Owned) -> Option<&mut Owned> {
    if shape.local() == "graphicFrame" {
        Some(shape)
    } else {
        shape.child("spPr")
    }
}

/// The shape's own box, where its frame states one.
fn own_box(shape: &mut Owned) -> Option<Emu> {
    let xfrm = xfrm_holder(shape)?.read_child("xfrm")?;
    let (off, ext) = (child(&xfrm, "off")?, child(&xfrm, "ext")?);
    let number = |e: &Element, name: &str| attr(e, name).and_then(|v| v.parse().ok()).unwrap_or(0);
    Some((number(off, "x"), number(off, "y"), number(ext, "cx"), number(ext, "cy")))
}

/// The shape given `bx` as its own frame: its own kept (but its offset and extent), or -- with
/// `turn` -- a new one with that rotation and those flips.
fn write_xfrm(shape: &mut Owned, (x, y, w, h): Emu, turn: Option<(i64, bool, bool)>) {
    let graphic = shape.local() == "graphicFrame";
    let named = || {
        if graphic {
            Owned::named(Some("p"), "xfrm", Some(P))
        } else {
            Owned::named(Some("a"), "xfrm", Some(A))
        }
    };
    let fill = |xfrm: &mut Owned| {
        while let Some(at) = xfrm.place("off").or_else(|| xfrm.place("ext")) {
            xfrm.remove(at);
        }
        let first = xfrm.first_after_text();
        xfrm.insert(
            first,
            Owned::named(Some("a"), "ext", Some(A))
                .with_attr("cx", &w.to_string())
                .with_attr("cy", &h.to_string()),
        );
        xfrm.insert(
            first,
            Owned::named(Some("a"), "off", Some(A))
                .with_attr("x", &x.to_string())
                .with_attr("y", &y.to_string()),
        );
    };
    if !graphic && shape.child("spPr").is_none() {
        let at = shape.elements().first().map_or(0, |(at, _)| shape.after(*at));
        shape.insert(at, Owned::named(Some("p"), "spPr", Some(P)));
    }
    let Some(holder) = xfrm_holder(shape) else { return };
    let old = holder.place("xfrm");
    let mut new = match (turn, old) {
        (None, Some(at)) => {
            if let Some(xfrm) = holder.at(at) {
                fill(xfrm);
            }
            return;
        }
        _ => named(),
    };
    if let Some((rot, flip_h, flip_v)) = turn {
        if rot != 0 {
            new.set_attr("rot", &rot.to_string());
        }
        if flip_h {
            new.set_attr("flipH", "1");
        }
        if flip_v {
            new.set_attr("flipV", "1");
        }
    }
    fill(&mut new);
    match old {
        Some(at) => {
            holder.remove(at);
            holder.insert(at, new);
        }
        None if graphic => {
            let at = holder.place("nvGraphicFramePr").map_or(0, |a| holder.after(a));
            holder.insert(at, new);
        }
        None => {
            let at = holder.first_after_text();
            holder.insert(at, new);
        }
    }
}

/// `ph` with the layout placeholder `source`'s type, orient and idx (no `type="obj"`, no `sz`
/// but where `keep_size`), its attributes in the schema's order: type, orient, sz, idx (A4).
fn rewrite_ph(shape: &mut Owned, source: &Element, keep_size: bool) -> Option<()> {
    let ph = ph_owned(shape)?;
    let kept = ph.clone().close();
    let mut wanted: Vec<(&str, String)> = Vec::new();
    for name in ["type", "orient", "sz", "idx"] {
        let value = match name {
            "sz" => attr(&kept, "sz").filter(|_| keep_size),
            _ => attr(source, name).filter(|v| !(name == "type" && *v == "obj")),
        };
        if let Some(value) = value {
            wanted.push((name, value.to_owned()));
        }
    }
    let known = ["type", "orient", "sz", "idx", "hasCustomPrompt"];
    for attribute in kept.attributes() {
        match attribute.name.namespace() {
            Some(namespace) => ph.remove_ns_attr(namespace, attribute.name.local()),
            None => ph.remove_attr(attribute.name.local()),
        }
    }
    for (name, value) in &wanted {
        ph.set_attr(name, value);
    }
    for attribute in kept.attributes() {
        let name = attribute.name.local();
        match (attribute.name.namespace(), attribute.name.prefix()) {
            (Some(namespace), Some(prefix)) => ph.set_ns_attr((prefix, namespace), name, &attribute.value),
            (None, _) if !known.contains(&name) => ph.set_attr(name, &attribute.value),
            _ => {}
        }
    }
    Some(())
}

/// A picture moved to a picture placeholder: its crop replaced by one that fills `target`
/// from the whole image, centred -- an empty `a:srcRect` when the shapes agree (B2).
fn into_picture(shape: &mut Owned, target: Option<Emu>, image: Option<Image>) {
    let (Some((_, _, w, h)), Some(image)) = (target, image) else {
        return;
    };
    let Some(fill) = shape.child("blipFill") else { return };
    let mut rect = Owned::named(Some("a"), "srcRect", Some(A));
    for (side, value) in crate::pictures::crop((w, h), image.pixels).into_iter().flatten() {
        rect.set_attr(side, &value);
    }
    match fill.place("srcRect") {
        Some(at) => {
            fill.remove(at);
            fill.insert(at, rect);
        }
        None => {
            let at = fill.place("blip").map_or(0, |b| fill.after(b));
            fill.insert(at, rect);
        }
    }
}

/// A picture moved into a content placeholder: the whole image (its crop removed) at its own
/// size, made smaller to fit keeping its shape -- never larger -- and centred in `target`; no
/// frame of its own where that fills the box (the follow-up's A2).
fn into_content(shape: &mut Owned, target: Option<Emu>, image: Option<Image>) {
    if let Some(fill) = shape.child("blipFill") {
        if let Some(at) = fill.place("srcRect") {
            fill.remove(at);
        }
    }
    let (Some((bx, by, bw, bh)), Some(image)) = (target, image) else {
        return;
    };
    let Some((px, py)) = image.pixels.filter(|(x, y)| *x > 0 && *y > 0) else {
        return;
    };
    let (width, height) = (
        f64::from(px) / image.dpi.0 * 914_400.0,
        f64::from(py) / image.dpi.1 * 914_400.0,
    );
    #[allow(clippy::cast_precision_loss)]
    let scale = 1.0_f64.min(bw as f64 / width).min(bh as f64 / height);
    #[allow(clippy::cast_possible_truncation)]
    let (w, h) = (
        (width * scale).round_ties_even() as i64,
        (height * scale).round_ties_even() as i64,
    );
    if (w - bw).abs() <= 1 && (h - bh).abs() <= 1 {
        return;
    }
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let half = |space: i64| ((space as f64) / 2.0).round_ties_even() as i64;
    write_xfrm(shape, (bx + half(bw - w), by + half(bh - h), w, h), None);
}

/// A table moved into a placeholder: at `target`'s place and width, its columns and its cells'
/// side insets scaled by the same factor, its rows kept and the frame as tall as they are (the
/// follow-up's A2, e).
fn into_table(shape: &mut Owned, target: Option<Emu>) {
    let Some((bx, by, bw, _)) = target else { return };
    let mut table = shape.clone().close();
    let mut widths = 0_i64;
    let mut heights = 0_i64;
    visit(&table, &mut |e| match local(e) {
        "gridCol" => widths += attr(e, "w").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        "tr" => heights += attr(e, "h").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
        _ => {}
    });
    if widths == 0 {
        return;
    }
    #[allow(clippy::cast_precision_loss)]
    let factor = bw as f64 / widths as f64;
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let scaled = |v: i64| ((v as f64) * factor).round_ties_even() as i64;
    table = scale_cells(&table, &scaled);
    *shape = Owned::open(&table);
    write_xfrm(shape, (bx, by, bw, heights), None);
}

fn visit(element: &Element, f: &mut dyn FnMut(&Element)) {
    f(element);
    for e in elements(element) {
        visit(e, f);
    }
}

/// `element` with each `a:gridCol@w` and each cell's `marL` and `marR` scaled.
fn scale_cells(element: &Element, scaled: &dyn Fn(i64) -> i64) -> Element {
    let mut owned = Owned::open(element);
    match local(element) {
        "gridCol" => {
            let w = attr(element, "w").and_then(|v| v.parse().ok()).unwrap_or(0);
            owned.set_attr("w", &scaled(w).to_string());
            return owned.close();
        }
        "tc" => {
            if owned.place("tcPr").is_none() {
                let at = owned.place("extLst").unwrap_or(usize::MAX);
                owned.insert(at, Owned::named(Some("a"), "tcPr", Some(A)));
            }
        }
        "tcPr" => {
            for side in ["marL", "marR"] {
                let margin = attr(element, side)
                    .filter(|v| !v.is_empty() && v.trim_start_matches('-').bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(CELL_MARGIN);
                owned.set_attr(side, &scaled(margin).to_string());
            }
            return owned.close();
        }
        _ => {}
    }
    for (at, _) in owned.elements() {
        if let Some(read) = owned.read(at) {
            let inner = scale_cells(&read, scaled);
            owned.remove(at);
            owned.insert(at, Owned::open(&inner));
        }
    }
    owned.close()
}

/// `package` with the slide part `slide`'s layout relationship pointing at `layout`, its id
/// kept (A9); one added where it has none.
///
/// # Errors
/// The package's, where the relationships part is not XML.
pub fn with_layout(package: &Package, slide: &str, layout: &str) -> Result<Package, OpcError> {
    let rels = rels_for(&normalize(slide));
    let target = relative_to(&normalize(layout), directory(&normalize(slide)));
    if let Some(tree) = package.tree(&rels)? {
        let mut root = Owned::open(tree.root());
        let found = root
            .elements()
            .into_iter()
            .find(|(at, _)| root.read(*at).is_some_and(|r| attr(&r, "Type") == Some(REL_LAYOUT)));
        if let Some((at, _)) = found {
            if let Some(relationship) = root.at(at) {
                relationship.set_attr("Target", &target);
            }
            return package.with_tree(&rels, tree.with_root(Arc::new(root.close())));
        }
    }
    with_relationship(package, slide, REL_LAYOUT, layout).map(|(package, _)| package)
}
