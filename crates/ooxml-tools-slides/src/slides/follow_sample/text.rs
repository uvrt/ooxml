//! Owns: a sample's text body formatting brought to a copy's, the copy's text kept (pptx-agent
//! 0.1.27's `_follow_body`): the frame (`a:bodyPr`, its autofit's scale the copy's own), the
//! list style, each paragraph's properties and each run's, property by property as
//! [`super::formats`] decides. What a text of the copy may take after: the one in its place
//! where the copy's text is laid out as the sample's (as many paragraphs, each with the same
//! runs, breaks and fields); else those of the sample's paragraph in its place, where the
//! paragraphs are as many and at the same levels; else those at its level (a level the sample
//! lacks left as it is and reported). A run's language and hyperlinks are always the copy's,
//! the sample's hyperlinks never brought (main's ruling `follow-no-stray-rels-2026-12-09`).
//! The text's colour is as chosen for the whole body ([`super::colours`]), and in a text laid
//! out unlike by the same rule as a size.
//!
//! Must not: read a deck, or decide which shapes follow, or whose a format is.

use super::bring::{Sides, Unbrought};
use super::canon::{canon, Canon, Targets};
use super::formats::{called, Candidate, Pick, Weighing, Why};
use super::pair::{Pair, STRUCTURE};
use super::whose::Choice;
use ooxml_schema::orders::local::{BODY_PROPERTIES, PARAGRAPH, PARAGRAPH_PROPERTIES, RUN_PROPERTIES, TEXT_BODY};
use ooxml_slides::sample_text::{slot, Body, Format, OWN_ATTRIBUTES, OWN_CHILDREN, TEXT_ITEMS};
use ooxml_xml::owned::{Order as Steps, Owned};
use ooxml_xml::view::{child, children, local};
use ooxml_xml::{Attribute, Element};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Where a text is: its cell on the sample and on the copy (none: the shape's own), and the
/// cell's address.
#[derive(Clone, Copy, Default)]
pub(super) struct Spot<'a> {
    pub sample: Option<(usize, usize)>,
    pub copy: Option<(usize, usize)>,
    pub address: &'a str,
}

impl Spot<'_> {
    fn place(&self) -> &'static str {
        if self.sample.is_some() {
            "cell "
        } else {
            ""
        }
    }
}

/// A part of a text body with a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Cell,
    Frame,
    Paragraph(usize),
    Run(usize, usize),
    End(usize),
}

impl Part {
    fn of(self, body: &Body) -> Option<&Format> {
        let paragraph = |at: usize| body.paragraphs.get(at);
        match self {
            Part::Cell => Some(&body.cell),
            Part::Frame => Some(&body.frame),
            Part::Paragraph(p) => paragraph(p).map(|p| &p.format),
            Part::Run(p, r) => paragraph(p)?.runs.get(r),
            Part::End(p) => paragraph(p).map(|p| &p.end),
        }
    }

    fn paragraph(self) -> usize {
        match self {
            Part::Cell | Part::Frame => 0,
            Part::Paragraph(p) | Part::Run(p, _) | Part::End(p) => p,
        }
    }

    /// The parts of its kind in `body`, at `level`.
    fn like(self, body: &Body, level: &str) -> Vec<Part> {
        let there = body.paragraphs.iter().enumerate().filter(|(_, p)| p.level() == level);
        match self {
            Part::Cell | Part::Frame => vec![self],
            Part::Paragraph(_) => there.map(|(p, _)| Part::Paragraph(p)).collect(),
            Part::End(_) => there.map(|(p, _)| Part::End(p)).collect(),
            Part::Run(..) => there
                .flat_map(|(p, held)| (0..held.runs.len()).map(move |r| Part::Run(p, r)))
                .collect(),
        }
    }

    /// Its properties' element in a body's `paragraphs`.
    fn element<'e>(self, paragraphs: &[&'e Element]) -> Option<&'e Element> {
        match self {
            Part::Cell | Part::Frame => None,
            Part::Paragraph(p) => child(paragraphs.get(p)?, "pPr"),
            Part::Run(p, r) => child(items(paragraphs.get(p)?).get(r)?, "rPr"),
            Part::End(p) => child(paragraphs.get(p)?, "endParaRPr"),
        }
    }
}

/// How a text's colour is settled.
#[derive(Debug, Clone, Copy)]
enum Colour {
    /// As chosen for the body: in a text laid out alike, each run's from the one in its place.
    Whole(Choice),
    /// As another property, unless the body keeps its own.
    Weighed(Choice),
}

/// The two sides of a text and what is recorded, as its formats are weighed; what is kept.
pub(super) struct WeighedText<'a> {
    pub sample: &'a Body,
    pub copy: &'a Body,
    pub was: Option<&'a Body>,
    pub assumed: bool,
    pub take: bool,
    pub drawn: &'a dyn Fn(usize, &str) -> String,
    pub kept: BTreeSet<(Why, String)>,
    pub lost: bool,
}

impl<'a> WeighedText<'a> {
    /// Whose each property of the copy's `mine` is: those it takes, with the part of the
    /// sample they are from; `usual`: without a record, the copy's part most of its text is
    /// like; what is kept noted where `noted`. A text's colour is as `colour` chose.
    fn picks(
        &mut self,
        mine: Part,
        from: &[Part],
        (usual, noted): (Option<Part>, bool),
        colour: Colour,
    ) -> Vec<(String, Part)> {
        let Some(own) = mine.of(self.copy) else {
            return Vec::new();
        };
        let level = self.copy.paragraphs.get(mine.paragraph()).map_or("0", |p| p.level());
        let in_place = self.was.is_some_and(|w| w.is_laid_out_as(self.sample));
        let candidates = from.iter().filter_map(|part| {
            Some(Candidate {
                was: self.was.filter(|_| in_place).and_then(|w| part.of(w)),
                now: part.of(self.sample)?,
                paragraph: part.paragraph(),
            })
        });
        let pool = |was: &'a Body| mine.like(was, level).into_iter().filter_map(|p| p.of(was)).collect();
        let weighing = Weighing {
            own,
            candidates: candidates.collect(),
            pool: self.was.filter(|_| !in_place).map(pool),
            usual: usual.filter(|_| self.was.is_none()).and_then(|u| u.of(self.copy)),
            loose: !matches!(mine, Part::Run(..) | Part::End(_)),
            assumed: self.assumed,
            take: self.take,
            drawn: self.drawn,
        };
        let mut names: BTreeSet<&str> = own.names().collect();
        names.extend(weighing.candidates.iter().flat_map(|c| c.now.names()));
        let mut out = Vec::new();
        for name in names {
            let (pick, why, lost) = match colour {
                Colour::Whole(whose) if name == "fill" => {
                    let takes = whose == Choice::Take || (whose == Choice::Follow && own.get(name).is_empty());
                    let theirs = weighing.candidates.first().map(|c| c.now.get(name));
                    let takes = takes && theirs != Some(own.get(name));
                    (if takes { Pick::Take(0) } else { Pick::Own }, None, false)
                }
                Colour::Weighed(Choice::Keep) if name == "fill" => (Pick::Own, None, false),
                _ => weighing.pick(name),
            };
            if let Some(why) = why.filter(|_| noted) {
                self.kept.insert((why, called(name, mine == Part::Cell)));
            }
            self.lost |= lost;
            if let Pick::Take(at) = pick {
                out.extend(from.get(at).map(|part| (name.to_owned(), *part)));
            }
        }
        out
    }
}

/// The property `name` of `held` made that of `from` (none where it has none).
fn put(sides: &Sides<'_>, held: &mut Owned, name: &str, from: Option<&Element>, order: Steps) -> Result<(), Unbrought> {
    let there = held.elements();
    held.remove_attr(name);
    for (at, _) in there.iter().rev().filter(|(_, n)| slot(n) == name) {
        held.remove(*at);
    }
    let Some(from) = from else { return Ok(()) };
    if let Some(value) = from.attribute(None, name) {
        held.set_attr(name, value);
    }
    for item in from.child_elements().filter(|c| slot(local(c)) == name) {
        if !OWN_CHILDREN.contains(&local(item)) {
            held.insert_ordered(Some(order), Owned::open(&sides.bring(item)?));
        }
    }
    Ok(())
}

/// `parent`'s child `tag` with `picks` taken from the sample (`source`: a part's properties
/// there); one left saying nothing goes, unless it was there so.
fn take<'e>(
    sides: &Sides<'_>,
    parent: &mut Owned,
    (tag, order, inner): (&str, Option<Steps>, Steps),
    picks: &[(String, Part)],
    source: impl Fn(Part) -> Option<&'e Element>,
) -> Result<(), Unbrought> {
    if picks.is_empty() {
        return Ok(());
    }
    let a = Element::new(
        Arc::new(ooxml_xml::QName::new(Some("a"), tag, Some(A))),
        vec![],
        vec![],
        vec![],
    );
    let mut held = parent
        .read_child(tag)
        .map_or_else(|| Owned::open(&a), |e| Owned::open(&e));
    for (name, part) in picks {
        put(sides, &mut held, name, source(*part), inner)?;
    }
    let new = in_order_of(&held.close(), picks.first().and_then(|(_, part)| source(*part)));
    let at = parent.place(tag);
    if let Some(at) = at {
        parent.remove(at);
    }
    if new.attributes().is_empty() && new.children().is_empty() && tag != "bodyPr" {
        return Ok(());
    }
    match (at, order) {
        (Some(at), _) => parent.insert(at, Owned::open(&new)),
        (None, Some(order)) => {
            parent.insert_ordered(Some(order), Owned::open(&new));
        }
        // (a run's come before its text)
        (None, None) => parent.insert(parent.first_after_text(), Owned::open(&new)),
    }
    Ok(())
}

/// `element` with its attributes in the order the sample's `like` has them, a text's own after
/// them, then the others.
fn in_order_of(element: &Element, like: Option<&Element>) -> Element {
    let mut attributes = element.attributes().to_vec();
    let place = |a: &Attribute| {
        let there = like.and_then(|l| l.attributes().iter().position(|b| b.name == a.name));
        match OWN_ATTRIBUTES.contains(&a.name.local()) {
            true => (1, 0),
            false => there.map_or((2, 0), |at| (0, at)),
        }
    };
    attributes.sort_by_key(place);
    let (name, namespaces) = (Arc::clone(element.name()), element.namespaces().to_vec());
    Element::new(name, namespaces, attributes, element.children().to_vec())
}

/// A part without a text's colour.
const NO_TEXT: Colour = Colour::Whole(Choice::Keep);
/// DrawingML's namespace.
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The sample's text body `theirs` on the copy's `mine`, at `spot`; `colour`: whose text
/// colour the copy ends with.
///
/// # Errors
/// [`Unbrought`] where the sample's formatting uses a relationship that cannot be carried.
pub(super) fn follow_body(
    pair: &mut Pair<'_, '_>,
    theirs: &Element,
    mine: &mut Owned,
    spot: Spot<'_>,
    colour: Choice,
) -> Result<(), Unbrought> {
    let place = spot.place();
    let sides = pair.sides;
    pair.weighed(spot, |pair, weighed| {
        let before = canon(&mine.clone().close(), &sides.copy());
        frame(sides, weighed, theirs, mine)?;
        if frame_of(&before) != frame_of(&canon(&mine.clone().close(), &sides.copy())) {
            pair.changed(&format!("{place}text frame"));
        }
        let texts = Texts::read(theirs, mine);
        let changes = |mine: &Owned| rest_changed(&before, &canon(&mine.clone().close(), &sides.copy()));
        texts.follow(pair, weighed, mine, (place, colour))?;
        if changes(mine) {
            if !texts.aligned {
                pair.note(None, texts.note(place));
            }
            pair.changed(&format!("{place}text format"));
        }
        Ok(())
    })
}

/// The settings of the cell at `spot` that lay out its text, where it keeps its own, on the
/// sample's cell properties `theirs`.
pub(super) fn cell_settings(
    pair: &mut Pair<'_, '_>,
    theirs: Option<&Element>,
    mine: Option<&Element>,
    spot: Spot<'_>,
) -> Result<Option<Element>, Unbrought> {
    let sides = pair.sides;
    let mut out = theirs.cloned();
    pair.weighed(spot, |_, weighed| {
        let taken = weighed.picks(Part::Cell, &[Part::Cell], (None, true), NO_TEXT);
        let (theirs, own) = (&weighed.sample.cell, &weighed.copy.cell);
        let names: BTreeSet<&str> = theirs.names().chain(own.names()).collect();
        for name in names {
            if theirs.get(name) == own.get(name) || taken.iter().any(|(n, _)| n == name) {
                continue;
            }
            let like = theirs_or_new(out.as_ref(), mine);
            let mut held = Owned::open(&like);
            put(sides, &mut held, name, mine, BODY_PROPERTIES)?;
            out = Some(held.close());
        }
        Ok(())
    })?;
    Ok(out)
}

/// `theirs`, or an element named as `mine` that says nothing.
fn theirs_or_new(theirs: Option<&Element>, mine: Option<&Element>) -> Element {
    let name = || {
        mine.map_or_else(
            || Arc::new(ooxml_xml::QName::new(Some("a"), "tcPr", Some(A))),
            |m| Arc::clone(m.name()),
        )
    };
    theirs
        .cloned()
        .unwrap_or_else(|| Element::new(name(), vec![], vec![], vec![]))
}

/// The frame, its autofit's scale the copy's own (its text's), and the list style.
fn frame(
    sides: &Sides<'_>,
    weighed: &mut WeighedText<'_>,
    theirs: &Element,
    mine: &mut Owned,
) -> Result<(), Unbrought> {
    let mut picks = weighed.picks(Part::Frame, &[Part::Frame], (None, true), NO_TEXT);
    let list = picks
        .iter()
        .position(|(name, _)| name == "list")
        .map(|at| picks.remove(at));
    let fits = picks.iter().any(|(name, _)| name == "fit");
    let slots = ("bodyPr", Some(TEXT_BODY), BODY_PROPERTIES);
    take(sides, mine, slots, &picks, |_| child(theirs, "bodyPr"))?;
    if let Some(fit) = mine
        .child("bodyPr")
        .filter(|_| fits)
        .and_then(|f| f.child("normAutofit"))
    {
        for name in ["fontScale", "lnSpcReduction"] {
            fit.remove_attr(name);
        }
    }
    if list.is_some() {
        super::pair::replace(sides, mine, "lstStyle", child(theirs, "lstStyle"), TEXT_BODY)?;
    }
    Ok(())
}

/// The paragraphs of the two sides.
struct Texts<'e> {
    sample: Vec<&'e Element>,
    copy: Vec<Arc<Element>>,
    /// The copy's places in its body.
    places: Vec<usize>,
    /// Whether they are as many, each with the same runs, breaks and fields.
    aligned: bool,
    /// Whether they are as many, at the same levels.
    by_place: bool,
}

impl<'e> Texts<'e> {
    fn read(theirs: &'e Element, mine: &Owned) -> Texts<'e> {
        let sample: Vec<&Element> = children(theirs, "p").collect();
        let places = mine.places("p");
        let copy: Vec<Arc<Element>> = places.iter().filter_map(|at| mine.read(*at)).collect();
        let shape = |p: &Element| -> Vec<String> { items(p).iter().map(|i| local(i).to_owned()).collect() };
        let aligned = sample.iter().map(|p| shape(p)).eq(copy.iter().map(|p| shape(p)));
        let by_place = aligned || sample.iter().map(|p| level(p)).eq(copy.iter().map(|p| level(p)));
        Texts {
            sample,
            copy,
            places,
            aligned,
            by_place,
        }
    }

    fn note(&self, place: &str) -> String {
        format!(
            "{place}text laid out unlike the sample's ({} paragraph(s), the sample {}): formatting followed by {}",
            self.copy.len(),
            self.sample.len(),
            if self.by_place { "paragraph" } else { "level" }
        )
    }

    /// The sample's paragraphs the copy's `at` may take after: those with text, where any has.
    fn after(&self, at: usize, own: i64) -> Vec<usize> {
        if self.by_place {
            return vec![at];
        }
        let there = self.sample.iter().enumerate().filter(|(_, p)| level(p) == own);
        let there: Vec<(usize, bool)> = there.map(|(n, p)| (n, !items(p).is_empty())).collect();
        let any = there.iter().any(|(_, text)| *text);
        there
            .into_iter()
            .filter(|(_, text)| *text || !any)
            .map(|(n, _)| n)
            .collect()
    }

    /// What a run of the copy's paragraph `at` may take after, in the sample's paragraphs
    /// `after`: the run in its place `run`; else each run there, or (`usual`: nothing
    /// recorded) what most of each paragraph's text is.
    fn runs(&self, after: &[usize], run: usize, usual: bool) -> Vec<Part> {
        if self.aligned {
            return after.iter().map(|p| Part::Run(*p, run)).collect();
        }
        let mut out = Vec::new();
        for p in after {
            let held = self.sample.get(*p).map(|p| items(p)).unwrap_or_default();
            if usual {
                out.extend(dominant(&held).map(|r| Part::Run(*p, r)));
            } else {
                let texts = held.iter().enumerate().filter(|(_, i)| local(i) != "br");
                out.extend(texts.map(|(r, _)| Part::Run(*p, r)));
            }
        }
        if out.is_empty() {
            out.extend(after.iter().map(|p| Part::End(*p)));
        }
        out
    }

    /// The copy's run most of its text at `own` is like.
    fn usual(&self, own: i64) -> Option<Part> {
        let there = self.copy.iter().enumerate().filter(|(_, p)| level(p) == own);
        let at: Vec<Part> = there
            .clone()
            .flat_map(|(p, held)| (0..items(held).len()).map(move |r| Part::Run(p, r)))
            .collect();
        let all: Vec<&Element> = there.flat_map(|(_, p)| items(p)).collect();
        dominant(&all).and_then(|i| at.get(i).copied())
    }

    fn follow(
        &self,
        pair: &mut Pair<'_, '_>,
        weighed: &mut WeighedText<'_>,
        mine: &mut Owned,
        (place, colour): (&str, Choice),
    ) -> Result<(), Unbrought> {
        let sides = pair.sides;
        let source = |part: Part| part.element(&self.sample);
        let colour = match self.aligned {
            true => Colour::Whole(colour),
            false => Colour::Weighed(colour),
        };
        let unrecorded = weighed.was.is_none();
        let mut missing = BTreeSet::new();
        for (at, (held, there)) in self.copy.iter().zip(&self.places).enumerate() {
            let own = level(held);
            let after = self.after(at, own);
            if after.is_empty() {
                if !items(held).is_empty() {
                    missing.insert(own);
                }
                continue;
            }
            let Some(paragraph) = mine.at(*there) else { continue };
            let of = |part: fn(usize) -> Part| -> Vec<Part> { after.iter().map(|p| part(*p)).collect() };
            let picks = weighed.picks(Part::Paragraph(at), &of(Part::Paragraph), (None, true), NO_TEXT);
            // (an opened paragraph's properties come first, as a run's do)
            take(sides, paragraph, ("pPr", None, PARAGRAPH_PROPERTIES), &picks, source)?;
            let usual = if self.aligned { None } else { self.usual(own) };
            let runs = item_places(paragraph);
            for (n, item) in runs.iter().enumerate() {
                let from = self.runs(&after, n, unrecorded);
                let picks = weighed.picks(Part::Run(at, n), &from, (usual, true), colour);
                if let Some(item) = paragraph.at(*item) {
                    take(sides, item, ("rPr", None, RUN_PROPERTIES), &picks, source)?;
                }
            }
            // (an end is seen only where the paragraph has no text)
            let from = of(Part::End);
            let picks = weighed.picks(Part::End(at), &from, (None, runs.is_empty()), colour);
            take(
                sides,
                paragraph,
                ("endParaRPr", Some(PARAGRAPH), RUN_PROPERTIES),
                &picks,
                source,
            )?;
        }
        for level in missing {
            pair.not_followed(
                STRUCTURE,
                format!(
                    "{place}paragraphs at level {}: the sample has none at that level; their formatting is the copy's",
                    level + 1
                ),
            );
        }
        Ok(())
    }
}

/// A paragraph's runs, breaks and fields.
fn items(paragraph: &Element) -> Vec<&Element> {
    paragraph
        .child_elements()
        .map(|c| &**c)
        .filter(|c| TEXT_ITEMS.contains(&local(c)))
        .collect()
}

/// The places of an opened paragraph's runs, breaks and fields.
fn item_places(paragraph: &Owned) -> Vec<usize> {
    paragraph
        .elements()
        .into_iter()
        .filter(|(_, name)| TEXT_ITEMS.contains(&name.as_str()))
        .map(|(at, _)| at)
        .collect()
}

/// A paragraph's level, from 0.
fn level(paragraph: &Element) -> i64 {
    child(paragraph, "pPr")
        .and_then(|p| p.attribute(None, "lvl"))
        .map_or(0, |l| l.trim().parse().unwrap_or(0))
}

/// The first of `items` formatted as most of their text is (the first of those weighing most);
/// `None` where there is no text item but breaks.
fn dominant(items: &[&Element]) -> Option<usize> {
    let empty = Targets::default();
    let mut weights: Vec<(Option<Canon>, f64, usize)> = Vec::new();
    for (at, item) in items.iter().enumerate().filter(|(_, i)| local(i) != "br") {
        let key = child(item, "rPr").map(|p| canon(p, &empty));
        #[allow(clippy::cast_precision_loss, reason = "a run's characters are far below 2^52")]
        let weight = match item.text_content().trim().chars().count() {
            0 => 0.5,
            n => n as f64,
        };
        match weights.iter_mut().find(|(k, _, _)| *k == key) {
            Some(slot) => slot.1 += weight,
            None => weights.push((key, weight, at)),
        }
    }
    let mut best: Option<&(Option<Canon>, f64, usize)> = None;
    for entry in &weights {
        if best.is_none_or(|b| entry.1 > b.1) {
            best = Some(entry);
        }
    }
    best.map(|(_, _, at)| *at)
}

/// A text body's frame as compared.
fn frame_of(body: &Canon) -> Vec<&Canon> {
    body.children.iter().filter(|c| c.is("bodyPr")).collect()
}

/// Whether two text bodies as compared differ apart from their frame.
fn rest_changed(before: &Canon, after: &Canon) -> bool {
    let rest = |c: &Canon| -> Vec<Canon> { c.children.iter().filter(|c| !c.is("bodyPr")).cloned().collect() };
    rest(before) != rest(after)
}
