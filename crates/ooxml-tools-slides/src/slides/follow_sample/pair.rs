//! Owns: one sample shape and its copy's, the copy made to follow, as pptx-agent 0.1.27
//! follows a pair (`_follow_pair`): the name, the shape properties (box, geometry, fill,
//! outline, effects, named part by part), the shape style and the text body of a shape or a
//! connector; a picture's crop where it shows the sample's own image (`_picture`); a group's
//! box and its members in turn where they line up; a table ([`super::table`]); a chart's, a
//! diagram's or another frame's box; a placeholder the copy filled with another kind of
//! shape, its box only; what changed, and what could not follow and why. A colour the copy keeps
//! ([`super::colours`]) is left as it is, whatever else of its element follows, and so is a
//! number it is drawn by ([`super::boxes`]); a group with a member that keeps one is fitted
//! around its members.
//!
//! Departure from 0.1 (main's ruling `follow-frame-box-xfrm-2026-12-09`): a placeholder the
//! copy filled with a graphic frame compares the sample's box with the frame's own as a
//! `p:xfrm` against a `p:xfrm`, so an unmoved frame reports no `box` (0.1 compared the
//! sample's `a:xfrm` with it and always did).
//!
//! Must not: read a deck, or decide which shapes are paired.

use super::boxes::{Said, Settled, Weighed};
use super::bring::{Sides, Unbrought};
use super::colours::{header_and_total, Compared, Kept, Place, Varied};
use super::drawn::Drawn;
use super::formats::KeptText;
use super::kept::KeptBox;
use super::own_numbers::Own;
use super::table::{follow_table, frame_box};
use super::text::{follow_body, Spot, WeighedText};
use super::whose::{Choice, Why};
use crate::looks::wear::corner_of;
use crate::shapes::frames::transform_of;
use crate::shapes::glued::{drawingml_like, own_box};
use ooxml_drawingml::transform::refit_group;
use ooxml_schema::orders::local::{SHAPE, SHAPE_PROPERTIES};
use ooxml_slides::looks::{with_worn, Worn};
use ooxml_slides::matching::{kind_of, SlideShape};
use ooxml_slides::sample_boxes::{transform, Placed};
use ooxml_slides::sample_colours::Record;
use ooxml_slides::sample_text::{Body, Texts};
use ooxml_xml::owned::Order as Steps;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, QName};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A `not_followed` kind: the copy's own content, kept.
pub(super) const OWN: &str = "own";
/// A `not_followed` kind: the copy changed away from the sample on purpose.
pub(super) const CHANGED_BY_COPY: &str = "changed_by_copy";
/// A `not_followed` kind: the copy's structure differs.
pub(super) const STRUCTURE: &str = "structure";

/// A `not_followed` kind: colours of the copy's kept, unlike the sample's.
pub(super) const COLOURS: &str = "colours";

/// `p:cxnSp`'s children.
pub(super) const CONNECTOR: Steps = &[&["nvCxnSpPr"], &["spPr"], &["style"], &["extLst"]];
/// `p:pic`'s children.
pub(super) const PICTURE: Steps = &[&["nvPicPr"], &["blipFill"], &["spPr"], &["style"], &["extLst"]];
/// `p:grpSp`'s children.
pub(super) const GROUP: Steps = &[
    &["nvGrpSpPr"],
    &["grpSpPr"],
    &["sp", "grpSp", "graphicFrame", "cxnSp", "pic", "contentPart"],
    &["extLst"],
];
/// `p:graphicFrame`'s children.
pub(super) const GRAPHIC_FRAME: Steps = &[&["nvGraphicFramePr"], &["xfrm"], &["graphic"], &["extLst"]];
/// The elements a group holds as its members.
pub(super) const MEMBERS: [&str; 5] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame"];

/// What could not follow: the shape (`None`: the pair's own; else a group member's address
/// and name), its kind and why.
pub(super) type NotFollowed = (Option<(String, Option<String>)>, &'static str, String);

/// One pair being followed: what changed, the notes on how, what could not follow.
pub(super) struct Pair<'a, 's> {
    pub sides: &'a Sides<'s>,
    /// A group member's address on the copy, from its `cNvPr@id` (the copy's own index).
    pub address: &'a dyn Fn(&Element) -> String,
    /// What changed (`box`, `fill`, `text format`, ...), each once, in order.
    pub what: Vec<String>,
    /// Notes with their kind (reported under `not_followed` when nothing changed), or none
    /// (only saying how the pair followed).
    pub notes: Vec<(Option<&'static str>, String)>,
    /// What could not follow.
    pub not_followed: Vec<NotFollowed>,
    /// The copy's address of the shape in hand.
    pub at: String,
    /// What the copy's record says of the sample, and the colours some copy has of its own.
    pub known: Known<'a>,
    /// The colours of the shape in hand, on both sides.
    compared: Option<Compared<'a>>,
    /// The numbers it is drawn by: the sample's, the copy's, and the sample's as recorded.
    placed: Option<(Placed, Placed, Option<&'a Placed>)>,
    /// How its text is formatted: the sample's, and the copy's.
    texts: Option<(Texts, Texts)>,
    /// Whether the sample's table has a header row and a total row.
    pub rows: (bool, bool),
    /// Whether it, or a member of it, keeps a number unlike the sample's.
    pub keeps: bool,
    /// What the colours came to.
    pub colours: Colouring,
}

/// What is known of the sample's colours when the copy was made or last followed.
#[derive(Clone, Copy)]
pub(super) struct Known<'a> {
    pub record: Option<&'a Record>,
    pub varied: &'a Varied,
    pub own: &'a Own,
    /// What the sample's texts inherit.
    pub drawn: &'a Drawn<'a>,
    /// The sample's shapes whose look every copy takes.
    pub take: &'a BTreeSet<String>,
}

/// What following did with a copy's colours and the numbers it is drawn by.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Colouring {
    /// The shapes and cells whose colours were kept unlike the sample's, and why.
    pub(super) kept: Vec<(String, Why)>,
    /// How many colours the sample changed were taken.
    pub(super) taken: usize,
    /// The shapes paired: the sample's id and the copy's.
    pub(super) pairs: Vec<(String, String)>,
    /// The numbers kept unlike the sample's.
    pub(super) boxes: Vec<KeptBox>,
    /// Whether it lost a look of its own to the sample's (`take`).
    pub(super) lost: bool,
    /// The texts' formats kept unlike the sample's.
    pub(super) texts: Vec<KeptText>,
}

impl Colouring {
    /// `other`'s taken in.
    pub(super) fn add(&mut self, other: Colouring) {
        self.kept.extend(other.kept);
        self.taken += other.taken;
        self.pairs.extend(other.pairs);
        self.boxes.extend(other.boxes);
        self.lost |= other.lost;
        self.texts.extend(other.texts);
    }
}

impl<'a, 's> Pair<'a, 's> {
    pub(super) fn new(
        sides: &'a Sides<'s>,
        address: &'a dyn Fn(&Element) -> String,
        known: Known<'a>,
        at: String,
    ) -> Self {
        Pair {
            sides,
            address,
            what: Vec::new(),
            notes: Vec::new(),
            not_followed: Vec::new(),
            at,
            known,
            compared: None,
            placed: None,
            texts: None,
            rows: (false, false),
            keeps: false,
            colours: Colouring::default(),
        }
    }

    /// The shape in hand: its colours on both sides compared, its pair noted.
    fn compare(&mut self, sample: &Element, copy: &Element) {
        let id = |shape: &Element| cnv_pr(shape).and_then(|p| attr(p, "id")).unwrap_or_default().to_owned();
        let (theirs, mine) = (id(sample), id(copy));
        self.compared = Some(Compared {
            sample: self.sides.sample_painted(sample),
            copy: self.sides.copy_painted(copy),
            base: self.known.record.and_then(|r| r.base(&theirs, &mine)),
            varied: self.known.varied,
            take: self.known.take.contains(&theirs),
            id: theirs.clone(),
        });
        let base = self.known.record.and_then(|r| r.placed(&theirs, &mine));
        self.placed = Some((Placed::of(sample), Placed::of(copy), base));
        self.texts = self.sides.sample_texts(sample).zip(self.sides.copy_texts(copy));
        self.rows = header_and_total(Some(sample));
        self.colours.pairs.push((theirs, mine));
    }

    /// `follow` run on the text at `spot` with what its formats are weighed by; those kept
    /// noted.
    pub(super) fn weighed<T: Default>(
        &mut self,
        spot: Spot<'_>,
        follow: impl FnOnce(&mut Self, &mut WeighedText<'_>) -> Result<T, Unbrought>,
    ) -> Result<T, Unbrought> {
        let known = self.known;
        let (Some(compared), Some((_, mine))) = (&self.compared, self.colours.pairs.last()) else {
            return Ok(T::default());
        };
        let (id, take) = (compared.id.clone(), compared.take);
        let was = known.record.and_then(|r| r.text(&id, mine));
        let Some(texts) = self.texts.take() else {
            return Ok(T::default());
        };
        let was = was.filter(|was| was.has_grid_of(&texts.0));
        let none = Body::default();
        let at = (id.clone(), spot.sample);
        let mut weighed = WeighedText {
            sample: texts.0.body(spot.sample).unwrap_or(&none),
            copy: texts.1.body(spot.copy).unwrap_or(&none),
            was: was.and_then(|w| w.body(spot.sample)),
            assumed: known.record.is_some_and(Record::is_assumed),
            take,
            drawn: &|paragraph, name| known.drawn.get(&at, paragraph, name),
            kept: BTreeSet::new(),
            lost: false,
        };
        let done = follow(self, &mut weighed);
        let (kept, lost) = (std::mem::take(&mut weighed.kept), weighed.lost);
        self.colours.lost |= lost;
        let at = format!("{}{}", self.at, spot.address);
        self.colours.texts.extend(kept.into_iter().map(|(why, what)| KeptText {
            sample: id.clone(),
            at: at.clone(),
            what,
            why,
        }));
        self.texts = Some(texts);
        done
    }

    /// Whose numbers the copy ends with, by `settle`; those kept noted (`shown`: as they are
    /// said).
    pub(super) fn settle(
        &mut self,
        settle: impl FnOnce(&Weighed<'_>) -> Settled,
        shown: impl Fn(Said) -> Said,
    ) -> Settled {
        let (Some((sample, copy, base)), Some(compared)) = (&self.placed, &self.compared) else {
            return Settled::default();
        };
        let mut settled = settle(&Weighed {
            id: &compared.id,
            sample,
            copy,
            base: *base,
            own: self.known.own,
            take: compared.take,
        });
        let kept = std::mem::take(&mut settled.said).into_iter().map(|said| KeptBox {
            sample: compared.id.clone(),
            at: self.at.clone(),
            said: shown(said),
        });
        self.colours.boxes.extend(kept);
        self.colours.lost |= settled.lost;
        self.keeps |= settled.keeps();
        settled
    }

    /// Whether the box changed from `was` to `now`, said once whatever was said on the way.
    pub(super) fn box_changed(&mut self, was: Option<&Element>, now: Option<&Element>) {
        let copy = self.sides.copy();
        if super::canon::same(was, &copy, now, &copy) {
            self.what.retain(|w| w != "box");
        } else if !self.what.iter().any(|w| w == "box") {
            self.what.insert(0, "box".to_owned());
        }
    }

    /// Whose colour the copy ends with at the sample's `place` (`mine`: the copy's; `cell` its
    /// address within the shape), noted.
    pub(super) fn choose(&mut self, place: Place, mine: Place, cell: &str) -> Choice {
        let Some(compared) = &self.compared else {
            return Choice::Follow;
        };
        let Some(whose) = compared.choose(place, mine) else {
            return Choice::Follow;
        };
        if let Some(why) = whose.why {
            let kept = (format!("{}{cell}", self.at), why);
            if !self.colours.kept.contains(&kept) {
                self.colours.kept.push(kept);
            }
        }
        self.colours.taken += usize::from(whose.choice == Choice::Take && !compared.take);
        self.colours.lost |= whose.lost;
        whose.choice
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
        self.not_followed.push((None, kind, why));
    }
}

/// `parent`'s child `name` made the sample's `theirs` (none where it has none), put where
/// `order` wants it; whether it changed.
///
/// # Errors
/// [`Unbrought`] where `theirs` uses a relationship that cannot be carried.
pub(super) fn replace(
    sides: &Sides<'_>,
    parent: &mut Owned,
    name: &str,
    theirs: Option<&Element>,
    order: Steps,
) -> Result<bool, Unbrought> {
    let mine = parent.read_child(name);
    if sides.same(theirs, mine.as_deref()) {
        return Ok(false);
    }
    let new = theirs.map(|t| sides.bring(t)).transpose()?;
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
/// [`Unbrought`] where a piece of the sample uses a relationship that cannot be carried.
pub(super) fn follow_pair(
    pair: &mut Pair<'_, '_>,
    sample: &Element,
    theirs: &SlideShape,
    target: &mut Owned,
    mine: &SlideShape,
) -> Result<(), Unbrought> {
    pair.compare(sample, &target.clone().close());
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
    name(pair, sample, target);
    match s_tag {
        "sp" | "cxnSp" | "pic" => {
            let order = match s_tag {
                "sp" => SHAPE,
                "cxnSp" => CONNECTOR,
                _ => PICTURE,
            };
            shape_properties(pair, sample, target, ("spPr", order))?;
            if replace(pair.sides, target, "style", child(sample, "style"), order)? {
                pair.changed("style");
            }
            if s_tag == "sp" {
                text(pair, sample, target)?;
            } else if s_tag == "pic" {
                picture(pair, sample, target)?;
            }
            worn(pair, sample, target);
        }
        "graphicFrame" => {
            let was = target.read_child("xfrm");
            frame_box(pair, sample, target)?;
            if kind_of(sample) == "table" {
                follow_table(pair, sample, target)?;
                if pair.keeps {
                    pair.box_changed(was.as_deref(), target.read_child("xfrm").as_deref());
                }
            }
        }
        "grpSp" => group(pair, sample, target)?,
        _ => {}
    }
    Ok(())
}

/// The record of the look the sample's shape has (`ooxml_slides::looks`) on the copy's, which followed
/// it, where that has the same look or none: what it gave is what the copy has now. What was the copy's
/// own, and a corner it keeps, stay its own.
fn worn(pair: &Pair<'_, '_>, sample: &Element, target: &mut Owned) {
    let Some(theirs) = Worn::of(sample).filter(|_| !pair.what.is_empty()) else {
        return;
    };
    let shape = target.clone().close();
    let mine = Worn::of(&shape);
    if mine
        .as_ref()
        .is_some_and(|mine| mine.look.to_lowercase() != theirs.look.to_lowercase())
    {
        return;
    }
    let mut record = theirs;
    if let Some(mine) = mine {
        for own in mine.own.split_whitespace() {
            if !record.own.split_whitespace().any(|there| there == own) {
                record.own = format!("{} {own}", record.own).trim_start().to_owned();
            }
        }
        if corner_of(&shape) == mine.corner {
            record.corner = mine.corner;
        }
    }
    if let Some(shape) = with_worn(&shape, Some(&record)) {
        *target = Owned::open(&shape);
    }
}

/// A group: its box and the rest of its properties, then its members in turn where they line
/// up with the sample's, each change named as the members' (`members' fill`).
fn group(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) -> Result<(), Unbrought> {
    let was = target.clone().close();
    shape_properties(pair, sample, target, ("grpSpPr", GROUP))?;
    let theirs: Vec<&Element> = sample
        .child_elements()
        .filter(|c| MEMBERS.contains(&local(c)))
        .map(|c| &**c)
        .collect();
    let mine: Vec<(usize, String)> = target
        .elements()
        .into_iter()
        .filter(|(_, name)| MEMBERS.contains(&name.as_str()))
        .collect();
    if theirs
        .iter()
        .map(|m| local(m))
        .ne(mine.iter().map(|(_, name)| name.as_str()))
    {
        pair.not_followed(
            STRUCTURE,
            format!(
                "the group holds {} shape(s) unlike the sample's {}: only the group's box followed",
                mine.len(),
                theirs.len()
            ),
        );
        return Ok(());
    }
    for (s_member, (at, _)) in theirs.into_iter().zip(mine) {
        let Some(member) = target.at(at) else { continue };
        let element = member.clone().close();
        let whom = (pair.address)(&element);
        let mut inner = Pair::new(pair.sides, pair.address, pair.known, whom.clone());
        let (s_read, c_read) = (
            SlideShape::read(s_member, None, None),
            SlideShape::read(&element, None, None),
        );
        follow_pair(&mut inner, s_member, &s_read, member, &c_read)?;
        for what in &inner.what {
            if what.starts_with("members") {
                pair.changed(what);
            } else {
                pair.changed(&format!("members' {what}"));
            }
        }
        pair.keeps |= inner.keeps;
        pair.notes.extend(inner.notes);
        pair.colours.add(inner.colours);
        let whom = (whom, c_read.name);
        pair.not_followed.extend(
            inner
                .not_followed
                .into_iter()
                .map(|(at, kind, why)| (at.or_else(|| Some(whom.clone())), kind, why)),
        );
    }
    if pair.keeps {
        // the sample's box is around the sample's members
        let now = target.clone().close();
        let members = now.child_elements().filter(|c| MEMBERS.contains(&local(c)));
        let boxes: Option<Vec<_>> = members.map(|m| own_box(m)).collect();
        let a = drawingml_like(&now);
        if let (Some(boxes), Some(held)) = (boxes, transform_of(target, &a)) {
            refit_group(held, &a, &boxes);
        }
        pair.box_changed(transform(&was), transform(&target.clone().close()));
    }
    Ok(())
}

/// A picture: its crop (`p:blipFill`) the sample's where it shows the sample's own image.
fn picture(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) -> Result<(), Unbrought> {
    let own = pair.sides.copy_image(&target.clone().close());
    if own.is_some() && own == pair.sides.sample_image(sample) {
        let mine = target.read_child("blipFill");
        let settled = pair.settle(|w| w.crop(), |said| said);
        let theirs = child(sample, "blipFill").map(|t| settled.cropped(t, mine.as_deref()));
        if replace(pair.sides, target, "blipFill", theirs.as_ref(), PICTURE)? {
            pair.changed("picture crop");
        }
    }
    Ok(())
}

/// The non-visual properties' `cNvPr` of a shape.
pub(super) fn cnv_pr(shape: &Element) -> Option<&Element> {
    child(child(shape, container(local(shape))?)?, "cNvPr")
}

/// The element holding a shape's non-visual properties.
fn container(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "sp" => "nvSpPr",
        "pic" => "nvPicPr",
        "cxnSp" => "nvCxnSpPr",
        "grpSp" => "nvGrpSpPr",
        "graphicFrame" => "nvGraphicFramePr",
        _ => return None,
    })
}

/// The sample's name on the copy's shape.
fn name(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) {
    let theirs = cnv_pr(sample).map(|c| attr(c, "name"));
    let closed = target.clone().close();
    let mine = cnv_pr(&closed).map(|c| attr(c, "name"));
    let (Some(theirs), Some(mine)) = (theirs, mine) else {
        return;
    };
    if theirs == mine {
        return;
    }
    let Some(container) = container(target.local()) else {
        return;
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

/// The sample's shape properties (`tag`: `spPr`, a group's `grpSpPr`) on the copy's shape,
/// what changed named part by part.
fn shape_properties(
    pair: &mut Pair<'_, '_>,
    sample: &Element,
    target: &mut Owned,
    (tag, order): (&str, Steps),
) -> Result<(), Unbrought> {
    let own = target.read_child(tag);
    let sides = pair.sides;
    if sides.same(child(sample, tag), own.as_deref()) {
        return Ok(());
    }
    // the numbers the copy keeps, put in the sample's
    let offsets = [
        transform(sample).cloned(),
        own.as_deref().and_then(|o| child(o, "xfrm")).cloned(),
    ];
    let settled = pair.settle(|w| w.settle(), |said| group_place(said, &offsets));
    let theirs = match (child(sample, tag), own.as_deref()) {
        (Some(theirs), Some(own)) => Some(settled.written(theirs, own)),
        (theirs, _) => theirs.cloned(),
    };
    let theirs = theirs.as_ref();
    // the colours the copy keeps are left out on both sides, and put back on what it takes
    let kept = Kept {
        fill: pair.choose(Place::Fill, Place::Fill, "") == Choice::Keep,
        line: pair.choose(Place::Line, Place::Line, "") == Choice::Keep,
    };
    let mine = own.as_deref().map(|m| kept.without(m, theirs));
    let theirs = theirs.map(|t| kept.without(t, own.as_deref()));
    let (theirs, mine) = (theirs.as_ref(), mine.as_ref());
    if sides.same(theirs, mine) {
        return Ok(());
    }
    let of = |side: Option<&Element>, name: &str| -> Vec<Element> {
        side.into_iter()
            .flat_map(|s| s.child_elements())
            .filter(|c| local(c) == name)
            .map(|c| (**c).clone())
            .collect()
    };
    let mut names: Vec<String> = [theirs, mine]
        .into_iter()
        .flatten()
        .flat_map(|s| s.child_elements().map(|c| local(c).to_owned()))
        .collect();
    names.sort();
    names.dedup();
    let before = pair.what.len();
    for name in &names {
        let (a, b) = (of(theirs, name), of(mine, name));
        if a.len() != b.len() || a.iter().zip(&b).any(|(x, y)| !sides.same(Some(x), Some(y))) {
            pair.changed(part(name));
        }
    }
    if pair.what.len() == before {
        pair.changed("shape");
    }
    let new = match theirs {
        Some(theirs) => sides.bring(theirs)?,
        None => Element::new(
            Arc::new(QName::new(target.name().prefix(), tag, target.name().namespace())),
            vec![],
            vec![],
            vec![],
        ),
    };
    let new = kept.put_back(&new, own.as_deref(), SHAPE_PROPERTIES);
    put_in_place(target, tag, new, order);
    Ok(())
}

/// A group's place kept, said as where the group is (not how its members' space lies on its
/// own); `transforms`: the sample's and the copy's.
fn group_place(said: Said, transforms: &[Option<Element>; 2]) -> Said {
    if !said.own.contains(':') {
        return said;
    }
    let of = |t: &Option<Element>| {
        let offset = t.as_ref().and_then(|t| child(t, "off"));
        offset.and_then(|o| attr(o, &said.name)).unwrap_or_default().to_owned()
    };
    let [sample, own] = transforms;
    Said {
        sample: of(sample),
        own: of(own),
        ..said
    }
}

/// `parent`'s child `name` replaced by `new` where it is, else put where `order` wants it.
pub(super) fn put_in_place(parent: &mut Owned, name: &str, new: Element, order: Steps) {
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
fn text(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) -> Result<(), Unbrought> {
    let Some(theirs) = child(sample, "txBody") else {
        return Ok(());
    };
    let Some(mine) = target.child("txBody") else {
        if !theirs.text_content().trim().is_empty() {
            // (drawn for a value of its own, it is not given the sample's)
            if pair.keeps {
                let why = "the copy has no text here and a size or place of its own: the sample's text not put in";
                pair.not_followed(OWN, why.to_owned());
                return Ok(());
            }
            let new = pair.sides.bring(theirs)?;
            target.insert_ordered(Some(SHAPE), Owned::open(&new));
            pair.changed("text");
        }
        return Ok(());
    };
    let colour = pair.choose(Place::Text, Place::Text, "");
    follow_body(pair, theirs, mine, Spot::default(), colour)
}

/// Only the box: the sample's `a:xfrm` on the copy's shape properties, or a graphic frame's
/// own transform (compared as a `p:xfrm`: `follow-frame-box-xfrm-2026-12-09`).
fn box_only(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) -> Result<(), Unbrought> {
    let sides = pair.sides;
    let theirs = child(sample, "spPr").and_then(|s| child(s, "xfrm"));
    if target.local() == "graphicFrame" {
        let Some(theirs) = theirs else { return Ok(()) };
        let settled = pair.settle(|w| w.place(false), |said| said);
        let brought = sides.bring(&settled.boxed(theirs))?;
        let name = Arc::new(QName::new(target.name().prefix(), "xfrm", target.name().namespace()));
        let new = Element::new(
            name,
            brought.namespaces().to_vec(),
            brought.attributes().to_vec(),
            brought.children().to_vec(),
        );
        let mine = target.read_child("xfrm");
        if sides.same(Some(&new), mine.as_deref()) {
            return Ok(());
        }
        if let Some(at) = target.place("xfrm") {
            target.remove(at);
        }
        target.insert_ordered(Some(GRAPHIC_FRAME), Owned::open(&new));
        pair.changed("box");
        return Ok(());
    }
    let settled = pair.settle(|w| w.place(false), |said| said);
    let theirs = theirs.map(|t| settled.boxed(t));
    let theirs = theirs.as_ref();
    let order = if target.local() == "pic" { PICTURE } else { SHAPE };
    let like = target.name().clone();
    let properties = target.sub(&like, "spPr", Some(order));
    let mine = properties.read_child("xfrm");
    if sides.same(theirs, mine.as_deref()) {
        return Ok(());
    }
    let new = theirs.map(|t| sides.bring(t)).transpose()?;
    if let Some(at) = properties.place("xfrm") {
        properties.remove(at);
    }
    if let Some(new) = new {
        properties.insert_ordered(Some(SHAPE_PROPERTIES), Owned::open(&new));
    }
    pair.changed("box");
    Ok(())
}
