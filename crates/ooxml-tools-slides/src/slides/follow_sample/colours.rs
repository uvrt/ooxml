//! Owns: whose colour a copy keeps when its sample is followed ([`Compared::choose`]): a shape's
//! fill, its outline's colour and its text's, a table cell's fill and its text's, each compared
//! whole, as [`ooxml_slides::sample_colours`] reads one. The copy's own stays wherever the
//! sample's is what the copy's record says it was. Where the sample changed it, the copy takes
//! it, unless this copy or any other with a record of the sample ([`varied`]) has a colour of
//! its own there: then the colour shows a value, and each copy keeps its own, said ([`Why`]).
//! Where no record says what the sample had, a copy that states no colour takes the sample's
//! and one that states another keeps it, said. And the pieces of XML with a kept colour left
//! out, and put back ([`Kept`]).
//!
//! Main's ruling `follow-own-colours-2026-12-24`: 0.1 laid every colour of the sample over the
//! copy's, so a tile on a scale took the colour of the sample's example value.
//!
//! Must not: read a deck, or word the reply (the engine does).

use super::table::row_map;
use ooxml_slides::sample_colours::{fill_in, table_in, Look, Painted, Record, FILLS};
use ooxml_slides::ShapeIndex;
use ooxml_xml::owned::{Order as Steps, Owned};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Children, Element};
use std::collections::BTreeSet;

/// A colour of a sample's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Place {
    Fill,
    Line,
    Text,
    /// A table cell's (row and column on the sample).
    CellFill(usize, usize),
    CellText(usize, usize),
}

/// Whose colour a copy ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    /// Its own.
    Keep,
    /// The sample's, which changed since the copy was made.
    Take,
    /// What following gives without a colour to protect.
    Follow,
}

/// Why a colour unlike the sample's was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Why {
    /// The sample changed it, and the copies have their own.
    Own,
    /// Nothing records what the sample had.
    Unknown,
}

/// The colours, by the sample's shape id, that some copy has of its own.
pub(super) type Varied = BTreeSet<(String, Place)>;

/// One of a shape's colours, as a list (one, or a text's).
fn at(painted: &Painted, place: Place) -> Option<&[String]> {
    let one = std::slice::from_ref::<String>;
    let cell = |r: usize, c: usize| match painted {
        Painted::Table(rows) => rows.get(r)?.get(c),
        Painted::Shape(_) => None,
    };
    match (place, painted) {
        (Place::Fill, Painted::Shape(c)) => Some(one(&c.fill)),
        (Place::Line, Painted::Shape(c)) => Some(one(&c.line)),
        (Place::Text, Painted::Shape(c)) => Some(&c.text),
        (Place::CellFill(r, c), _) => cell(r, c).map(|c| one(&c.fill)),
        (Place::CellText(r, c), _) => cell(r, c).map(|c| c.text.as_slice()),
        _ => None,
    }
}

/// Whether two tables have as many rows and columns (two other shapes always do).
fn same_grid(a: &Painted, b: &Painted) -> bool {
    let grid = |p: &Painted| match p {
        Painted::Table(rows) => Some(rows.iter().map(Vec::len).collect::<Vec<_>>()),
        Painted::Shape(_) => None,
    };
    grid(a) == grid(b)
}

/// Whether a copy's colours are its own: any the sample did not have there.
fn is_own(mine: &[String], base: &[String]) -> bool {
    mine.iter().any(|c| !base.contains(c))
}

/// Whether the sample now looks unlike `record` says anywhere.
pub(super) fn changed(record: &Record, sample: &Look) -> bool {
    record
        .shapes()
        .any(|(id, _, was)| sample.get(id).is_some_and(|now| now != was))
}

/// The colours the slide of root `root` and look `look` has of its own, by its `record`.
pub(super) fn varied(record: &Record, root: &Element, look: &Look, out: &mut Varied) {
    let index = ShapeIndex::of_part(root);
    for (id, mine, base) in record.shapes() {
        let Some(now) = look.get(mine) else { continue };
        let mut weigh = |place: Place, now: Option<&[String]>| {
            if let (Some(now), Some(base)) = (now, at(base, place)) {
                if is_own(now, base) {
                    out.insert((id.to_owned(), place));
                }
            }
        };
        match (base, now) {
            (Painted::Shape(_), Painted::Shape(_)) => {
                for place in [Place::Fill, Place::Line, Place::Text] {
                    weigh(place, at(now, place));
                }
            }
            (Painted::Table(was), Painted::Table(rows)) => {
                let options = index
                    .shapes()
                    .iter()
                    .find(|s| s.cnv_id.as_deref() == Some(mine))
                    .and_then(|s| ooxml_slides::reshape::shape_at(root, &s.path))
                    .and_then(table_in)
                    .and_then(|t| child(t, "tblPr"));
                let on = |name| {
                    options
                        .and_then(|p| attr(p, name))
                        .is_some_and(|v| v == "1" || v == "true")
                };
                let from = row_map(was.len(), rows.len(), on("firstRow"), on("lastRow"));
                for (row, source) in rows.iter().zip(from) {
                    for (c, cell) in row.iter().enumerate() {
                        weigh(Place::CellFill(source, c), Some(std::slice::from_ref(&cell.fill)));
                        weigh(Place::CellText(source, c), Some(&cell.text));
                    }
                }
            }
            _ => {}
        }
    }
}

/// A sample's shape and its copy's, their colours compared.
pub(super) struct Compared<'a> {
    /// The sample's shape's id.
    pub id: String,
    pub sample: Painted,
    pub copy: Painted,
    /// What the copy's record says the sample's had.
    pub base: Option<&'a Painted>,
    pub varied: &'a Varied,
}

impl Compared<'_> {
    /// Whose colour the copy ends with at the sample's `place` (`mine`: the copy's), and why
    /// where it keeps one unlike the sample's.
    pub(super) fn choose(&self, place: Place, mine: Place) -> (Choice, Option<Why>) {
        let (Some(theirs), Some(own)) = (at(&self.sample, place), at(&self.copy, mine)) else {
            return (Choice::Follow, None);
        };
        if theirs == own {
            return (Choice::Follow, None);
        }
        let base = self
            .base
            .filter(|b| same_grid(b, &self.sample))
            .and_then(|b| at(b, place));
        match base {
            Some(base) if base == theirs => (Choice::Keep, None),
            Some(base) if is_own(own, base) || self.varied.contains(&(self.id.clone(), place)) => {
                (Choice::Keep, Some(Why::Own))
            }
            Some(_) => (Choice::Take, None),
            None if own.iter().all(String::is_empty) => (Choice::Follow, None),
            None => (Choice::Keep, Some(Why::Unknown)),
        }
    }
}

/// Which of a holder's colours the copy keeps: its fill, and (a shape's) its outline's.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Kept {
    pub fill: bool,
    pub line: bool,
}

/// `element` with its children `keep` says.
fn only(element: &Element, keep: impl Fn(&Element) -> bool) -> Element {
    let nodes = element.children().iter();
    let nodes = nodes.filter(|n| n.as_element().is_none_or(|e| keep(e))).cloned();
    element.with_children(Children::from_vec(nodes.collect()))
}

fn is_fill(element: &Element) -> bool {
    FILLS.contains(&local(element))
}

fn is_bare(element: &Element) -> bool {
    element.attributes().is_empty() && element.child_elements().next().is_none()
}

impl Kept {
    /// `holder` (either side's `p:spPr`, `a:tcPr`, ...) without the colours the copy keeps;
    /// an outline that says nothing else goes too, and so does one `other` (the other side's
    /// holder) has none of.
    pub(super) fn without(self, holder: &Element, other: Option<&Element>) -> Element {
        let mut out = holder.clone();
        if self.fill {
            out = only(&out, |c| !is_fill(c));
        }
        if self.line {
            if let Some(line) = child(&out, "ln").map(|l| only(l, |c| !is_fill(c))) {
                let alone = other.is_none_or(|o| child(o, "ln").is_none())
                    && child(holder, "ln").is_some_and(|l| fill_in(l).is_some());
                let bare = is_bare(&line) || alone;
                let mut owned = Owned::open(&out);
                if let Some(at) = owned.place("ln") {
                    owned.remove(at);
                    if !bare {
                        owned.insert(at, Owned::open(&line));
                    }
                }
                out = owned.close();
            }
        }
        out
    }

    /// `new` (the sample's holder as the copy takes it, [`Kept::without`]) with the colours of
    /// the copy's own `mine` put back, its children in `order`.
    pub(super) fn put_back(self, new: &Element, mine: Option<&Element>, order: Steps) -> Element {
        let mut owned = Owned::open(new);
        let Some(mine) = mine else { return owned.close() };
        if let Some(fill) = fill_in(mine).filter(|_| self.fill) {
            owned.insert_ordered(Some(order), Owned::open(fill));
        }
        if let Some((line, fill)) = child(mine, "ln")
            .filter(|_| self.line)
            .and_then(|l| Some((l, fill_in(l)?)))
        {
            match owned.child("ln") {
                Some(held) => {
                    let at = held.first_after_text();
                    held.insert(at, Owned::open(fill));
                }
                None => {
                    owned.insert_ordered(Some(order), Owned::open(line));
                }
            }
        }
        owned.close()
    }
}
