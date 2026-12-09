//! Owns: one sample shape and its copy's, the copy made to follow, as pptx-agent 0.1.27
//! follows a pair (`_follow_pair`): the name, the shape properties (box, geometry, fill,
//! outline, effects, named part by part), the shape style and the text body of a shape or a
//! connector; a chart's, a diagram's or another frame's box; a placeholder the copy filled
//! with another kind of shape, its box only; what changed, and what could not follow and why.
//!
//! Tables, pictures, groups and the relationships a sample's piece would bring along are
//! T5e-3b's: such a pair is [`Unserved`], and the whole call waits.
//!
//! Must not: read a deck, or decide which shapes are paired.

use super::canon::{refers, same, Targets};
use super::text::follow_body;
use ooxml_schema::orders::local::{SHAPE, SHAPE_PROPERTIES};
use ooxml_slides::matching::{kind_of, SlideShape};
use ooxml_xml::owned::Order as Steps;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, local};
use ooxml_xml::{Element, QName};
use std::sync::Arc;

/// A `not_followed` kind: the copy's own content, kept.
pub(super) const OWN: &str = "own";
/// A `not_followed` kind: the copy changed away from the sample on purpose.
pub(super) const CHANGED_BY_COPY: &str = "changed_by_copy";
/// A `not_followed` kind: the copy's structure differs.
pub(super) const STRUCTURE: &str = "structure";

/// `p:cxnSp`'s children.
const CONNECTOR: Steps = &[&["nvCxnSpPr"], &["spPr"], &["style"], &["extLst"]];
/// `p:pic`'s children.
const PICTURE: Steps = &[&["nvPicPr"], &["blipFill"], &["spPr"], &["style"], &["extLst"]];
/// `p:graphicFrame`'s children.
const GRAPHIC_FRAME: Steps = &[&["nvGraphicFramePr"], &["xfrm"], &["graphic"], &["extLst"]];

/// What following needs that T5e-3b brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unserved {
    /// A piece of the sample referring to a relationship (a picture fill, a hyperlink).
    Relationships,
    /// A table, a picture or a group paired.
    Kind,
    /// A sample's shape the copy lacks, to add.
    Adds,
    /// A copy's shape the sample lacks, to remove.
    Removes,
    /// The matched shapes stacked unlike the sample's.
    Restack,
}

/// The two slides' relationship targets: the sample's and the copy's.
pub(super) struct Sides {
    pub sample: Targets,
    pub copy: Targets,
}

/// One pair being followed: what changed, the notes on how, what could not follow.
pub(super) struct Pair<'a> {
    pub targets: &'a Sides,
    /// What changed (`box`, `fill`, `text format`, ...), each once, in order.
    pub what: Vec<String>,
    /// Notes with their kind (reported under `not_followed` when nothing changed), or none
    /// (only saying how the pair followed).
    pub notes: Vec<(Option<&'static str>, String)>,
    /// What could not follow: its kind and why.
    pub not_followed: Vec<(&'static str, String)>,
}

impl<'a> Pair<'a> {
    pub(super) fn new(targets: &'a Sides) -> Self {
        Pair {
            targets,
            what: Vec::new(),
            notes: Vec::new(),
            not_followed: Vec::new(),
        }
    }

    pub(super) fn changed(&mut self, what: &str) {
        if !self.what.iter().any(|w| w == what) {
            self.what.push(what.to_owned());
        }
    }

    pub(super) fn note(&mut self, kind: Option<&'static str>, note: String) {
        self.notes.push((kind, note));
    }

    pub(super) fn not_followed(&mut self, kind: &'static str, why: String) {
        self.not_followed.push((kind, why));
    }
}

/// The sample's `element` brought to the copy.
///
/// # Errors
/// [`Unserved::Relationships`] where it refers to a relationship.
pub(super) fn bring(element: &Element) -> Result<Element, Unserved> {
    if refers(element) {
        return Err(Unserved::Relationships);
    }
    Ok(element.clone())
}

/// `parent`'s child `name` made the sample's `theirs` (none where it has none), put where
/// `order` wants it; whether it changed.
pub(super) fn replace(
    sides: &Sides,
    parent: &mut Owned,
    name: &str,
    theirs: Option<&Element>,
    order: Steps,
) -> Result<bool, Unserved> {
    let mine = parent.read_child(name);
    if same(theirs, &sides.sample, mine.as_deref(), &sides.copy) {
        return Ok(false);
    }
    let new = theirs.map(bring).transpose()?;
    if let Some(at) = parent.place(name) {
        parent.remove(at);
    }
    if let Some(new) = new {
        parent.insert_ordered(Some(order), Owned::open(&new));
    }
    Ok(true)
}

/// The kind word 0.1 names a shape's element by.
fn word(tag: &str) -> &str {
    match tag {
        "sp" => "shape",
        "pic" => "picture",
        "cxnSp" => "connector",
        "grpSp" => "group",
        "graphicFrame" => "frame",
        other => other,
    }
}

/// The copy's shape `target` made to follow the sample's `sample` (`theirs` and `mine` as
/// matching read them).
///
/// # Errors
/// [`Unserved`] for a pair T5e-3b follows.
pub(super) fn follow_pair(
    pair: &mut Pair<'_>,
    sample: &Element,
    theirs: &SlideShape,
    target: &mut Owned,
    mine: &SlideShape,
) -> Result<(), Unserved> {
    let (s_tag, c_tag) = (local(sample), target.local().to_owned());
    let filled = theirs.placeholder.is_some() && mine.placeholder.is_some();
    if s_tag != c_tag {
        if filled {
            box_only(pair, sample, target)?;
            pair.note(
                Some(OWN),
                format!(
                    "the copy filled the placeholder with a {} where the sample's holds a {}: only the box followed",
                    word(&c_tag),
                    word(s_tag)
                ),
            );
        } else {
            pair.not_followed(
                CHANGED_BY_COPY,
                format!("the copy has a {} where the sample has a {}", word(&c_tag), word(s_tag)),
            );
        }
        return Ok(());
    }
    if s_tag == "graphicFrame" && theirs.kind != mine.kind {
        frame_box(pair, sample, target)?;
        pair.not_followed(
            if filled { OWN } else { CHANGED_BY_COPY },
            format!(
                "the copy has a {} where the sample has a {}: only the box followed",
                mine.kind, theirs.kind
            ),
        );
        return Ok(());
    }
    if matches!(s_tag, "pic" | "grpSp") || kind_of(sample) == "table" {
        return Err(Unserved::Kind);
    }
    name(pair, sample, target);
    match s_tag {
        "sp" | "cxnSp" => {
            let order = if s_tag == "sp" { SHAPE } else { CONNECTOR };
            shape_properties(pair, sample, target, order)?;
            if replace(pair.targets, target, "style", child(sample, "style"), order)? {
                pair.changed("style");
            }
            if s_tag == "sp" {
                text(pair, sample, target)?;
            }
        }
        "graphicFrame" => frame_box(pair, sample, target)?,
        _ => {}
    }
    Ok(())
}

/// The non-visual properties' `cNvPr` of a shape.
fn cnv_pr(shape: &Element) -> Option<&Element> {
    let container = match local(shape) {
        "sp" => "nvSpPr",
        "pic" => "nvPicPr",
        "cxnSp" => "nvCxnSpPr",
        "grpSp" => "nvGrpSpPr",
        "graphicFrame" => "nvGraphicFramePr",
        _ => return None,
    };
    child(child(shape, container)?, "cNvPr")
}

/// The sample's name on the copy's shape.
fn name(pair: &mut Pair<'_>, sample: &Element, target: &mut Owned) {
    let theirs = cnv_pr(sample).map(|c| c.attribute(None, "name"));
    let closed = target.clone().close();
    let mine = cnv_pr(&closed).map(|c| c.attribute(None, "name"));
    let (Some(theirs), Some(mine)) = (theirs, mine) else {
        return;
    };
    if theirs == mine {
        return;
    }
    let container = match target.local() {
        "sp" => "nvSpPr",
        "cxnSp" => "nvCxnSpPr",
        _ => "nvGraphicFramePr",
    };
    if let Some(properties) = target.child(container).and_then(|c| c.child("cNvPr")) {
        properties.set_attr("name", theirs.unwrap_or_default());
        pair.changed("name");
    }
}

/// What a shape-properties child is, as a change is reported.
fn part(name: &str) -> &'static str {
    match name {
        "xfrm" => "box",
        "prstGeom" | "custGeom" => "geometry",
        "ln" => "line",
        "effectLst" | "effectDag" | "scene3d" | "sp3d" => "effects",
        "noFill" | "solidFill" | "gradFill" | "blipFill" | "pattFill" | "grpFill" => "fill",
        _ => "shape",
    }
}

/// The sample's shape properties on the copy's shape, what changed named part by part.
fn shape_properties(pair: &mut Pair<'_>, sample: &Element, target: &mut Owned, order: Steps) -> Result<(), Unserved> {
    let theirs = child(sample, "spPr");
    let mine = target.read_child("spPr");
    let sides = pair.targets;
    if same(theirs, &sides.sample, mine.as_deref(), &sides.copy) {
        return Ok(());
    }
    let of = |side: Option<&Element>, name: &str| -> Vec<Element> {
        side.into_iter()
            .flat_map(|s| s.child_elements())
            .filter(|c| local(c) == name)
            .map(|c| (**c).clone())
            .collect()
    };
    let mut names: Vec<String> = [theirs, mine.as_deref()]
        .into_iter()
        .flatten()
        .flat_map(|s| s.child_elements().map(|c| local(c).to_owned()))
        .collect();
    names.sort();
    names.dedup();
    let before = pair.what.len();
    for name in &names {
        let (a, b) = (of(theirs, name), of(mine.as_deref(), name));
        if a.len() != b.len()
            || a.iter()
                .zip(&b)
                .any(|(x, y)| !same(Some(x), &sides.sample, Some(y), &sides.copy))
        {
            pair.changed(part(name));
        }
    }
    if pair.what.len() == before {
        pair.changed("shape");
    }
    let new = match theirs {
        Some(theirs) => bring(theirs)?,
        None => Element::new(
            Arc::new(QName::new(target.name().prefix(), "spPr", target.name().namespace())),
            vec![],
            vec![],
            vec![],
        ),
    };
    put_in_place(target, "spPr", new, order);
    Ok(())
}

/// `parent`'s child `name` replaced by `new` where it is, else put where `order` wants it.
fn put_in_place(parent: &mut Owned, name: &str, new: Element, order: Steps) {
    match parent.place(name) {
        Some(at) => {
            parent.remove(at);
            parent.insert(at, Owned::open(&new));
        }
        None => {
            parent.insert_ordered(Some(order), Owned::open(&new));
        }
    }
}

/// The sample's text body on the copy's shape: put in where the copy has none and the
/// sample's holds text, else followed.
fn text(pair: &mut Pair<'_>, sample: &Element, target: &mut Owned) -> Result<(), Unserved> {
    let Some(theirs) = child(sample, "txBody") else {
        return Ok(());
    };
    let Some(mine) = target.child("txBody") else {
        if !theirs.text_content().trim().is_empty() {
            let new = bring(theirs)?;
            target.insert_ordered(Some(SHAPE), Owned::open(&new));
            pair.changed("text");
        }
        return Ok(());
    };
    follow_body(pair, theirs, mine, "")
}

/// A graphic frame's box from the sample.
fn frame_box(pair: &mut Pair<'_>, sample: &Element, target: &mut Owned) -> Result<(), Unserved> {
    let Some(theirs) = child(sample, "xfrm") else {
        return Ok(());
    };
    let mine = target.read_child("xfrm");
    if same(Some(theirs), &pair.targets.sample, mine.as_deref(), &pair.targets.copy) {
        return Ok(());
    }
    let new = bring(theirs)?;
    put_in_place(target, "xfrm", new, GRAPHIC_FRAME);
    pair.changed("box");
    Ok(())
}

/// Only the box: the sample's `a:xfrm` on the copy's shape properties (a graphic frame's
/// own transform).
fn box_only(pair: &mut Pair<'_>, sample: &Element, target: &mut Owned) -> Result<(), Unserved> {
    let sides = pair.targets;
    let theirs = child(sample, "spPr").and_then(|s| child(s, "xfrm"));
    if target.local() == "graphicFrame" {
        let mine = target.read_child("xfrm");
        let Some(theirs) = theirs else { return Ok(()) };
        if same(Some(theirs), &sides.sample, mine.as_deref(), &sides.copy) {
            return Ok(());
        }
        let brought = bring(theirs)?;
        let name = Arc::new(QName::new(target.name().prefix(), "xfrm", target.name().namespace()));
        let new = Element::new(
            name,
            brought.namespaces().to_vec(),
            brought.attributes().to_vec(),
            brought.children().to_vec(),
        );
        if let Some(at) = target.place("xfrm") {
            target.remove(at);
        }
        target.insert_ordered(Some(GRAPHIC_FRAME), Owned::open(&new));
        pair.changed("box");
        return Ok(());
    }
    let order = if target.local() == "pic" { PICTURE } else { SHAPE };
    let like = target.name().clone();
    let properties = target.sub(&like, "spPr", Some(order));
    let mine = properties.read_child("xfrm");
    if same(theirs, &sides.sample, mine.as_deref(), &sides.copy) {
        return Ok(());
    }
    let new = theirs.map(bring).transpose()?;
    if let Some(at) = properties.place("xfrm") {
        properties.remove(at);
    }
    if let Some(new) = new {
        properties.insert_ordered(Some(SHAPE_PROPERTIES), Owned::open(&new));
    }
    pair.changed("box");
    Ok(())
}
