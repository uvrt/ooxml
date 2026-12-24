//! Owns: whose numbers a copy is drawn by when its sample is followed ([`Weighed::settle`]), each
//! by the one rule ([`super::whose`]): which are weighed alone, which together, and what the
//! copy's number is where only part of it stays.
//!
//! **Numbers, not boxes**: a bar's own width stays while the bar moves with the sample's. On an
//! axis a size is weighed with the edge (or the middle) the copy left where it was
//! ([`Edge`]): a column of its own height stands on the base the sample moved. An axis one
//! side flipped is weighed whole, so are a box only some of the slides state and another
//! preset with its adjustments.
//!
//! Main's ruling `follow-own-boxes-2026-12-24`: 0.1 laid every box of the sample over the
//! copy's, so a bar drawn for a value took the length of the sample's example.
//!
//! Must not: read a deck, change XML ([`super::put_in`]), or word the reply ([`super::kept`]).

use super::own_numbers::{axis, count, geometry, has_box, near, Edge, Own, BOX, EDGES};
use super::whose::{decide, Case, Choice, Recorded, Why};
use ooxml_slides::sample_boxes::Placed;
use std::collections::{BTreeMap, BTreeSet};

/// A number kept unlike the sample's: its name on the sample, the copy's value and the
/// sample's, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Said {
    pub name: String,
    pub own: String,
    pub sample: String,
    pub why: Why,
}

/// What a copy's shape is drawn by when it has followed.
#[derive(Debug, Default)]
pub(super) struct Settled {
    /// The values unlike the sample's, by name (a row's and column's by the copy's place);
    /// empty: the copy states none.
    pub kept: BTreeMap<String, String>,
    pub said: Vec<Said>,
    /// Whether it had a number of its own the sample's took the place of (`take`).
    pub lost: bool,
    /// Whether its box, or preset, is the copy's whole.
    pub whole_box: bool,
    pub whole_shape: bool,
}

/// A sample's shape and its copy's, weighed.
pub(super) struct Weighed<'a> {
    pub id: &'a str,
    pub sample: &'a Placed,
    pub copy: &'a Placed,
    /// What the copy's record says the sample's was.
    pub base: Option<&'a Placed>,
    pub own: &'a Own,
    /// Whether the call has the copies take the sample's, their own included.
    pub take: bool,
}

impl Weighed<'_> {
    /// Whether a recorded copy has its own there.
    fn owned(&self, name: &str) -> bool {
        self.own.contains_key(&(self.id.to_owned(), name.to_owned()))
    }

    /// Whether the copy keeps its own, and why it is said. `alike`: the sample's and the
    /// copy's; the sample's and the record's; the copy's and the record's.
    fn keeps(&self, name: &str, alike: [bool; 3], stated: bool, lost: &mut bool) -> (bool, Option<Why>) {
        let whose = decide(&Case {
            alike: alike[0],
            recorded: self.base.map(|_| Recorded {
                unchanged: alike[1],
                own: !alike[2],
                others: self.owned(name),
            }),
            stated,
            take: self.take,
        });
        *lost |= whose.lost;
        (whose.choice == Choice::Keep, whose.why)
    }

    /// The one value `name` weighed (the copy's under `mine`).
    fn one(&self, name: &str, mine: &str, out: &mut Settled) {
        let (sample, copy) = (self.sample.get(name), self.copy.get(mine));
        let base = self.base.map_or("", |b| b.get(name));
        // (not stated, these are 0, off or the preset's default: values too)
        let whole = matches!(name, "rot" | "fh" | "fv") || name.starts_with("a:");
        let alike = [near(name, sample, copy), sample == base, near(name, copy, base)];
        let stated = whole || !copy.is_empty();
        let (keeps, why) = self.keeps(name, alike, stated, &mut out.lost);
        // (alike but for a rounding: the copy's, so it does not read as changed)
        if keeps || (alike[0] && sample != copy) {
            out.kept.insert(mine.to_owned(), copy.to_owned());
        }
        out.said.extend(why.map(|why| self.said(name, mine, why)));
    }

    /// The values under `names` weighed as one, held under `name`: whether the copy keeps
    /// its own, then all of them; those said that are among `said` and unlike.
    fn whole(&self, name: &str, names: &[&str], said: &[&str], stated: bool, out: &mut Settled) -> bool {
        let same = |a: &Placed, b: &Placed| names.iter().all(|n| near(n, a.get(n), b.get(n)));
        let alike = [
            same(self.sample, self.copy),
            self.base.is_some_and(|b| same(self.sample, b)),
            self.base.is_some_and(|b| same(self.copy, b)),
        ];
        let (keeps, why) = self.keeps(name, alike, stated, &mut out.lost);
        if let Some(why) = why {
            let unlike = said.iter().filter(|n| !near(n, self.sample.get(n), self.copy.get(n)));
            out.said.extend(unlike.map(|n| self.said(n, n, why)));
        }
        for name in names.iter().filter(|_| keeps) {
            out.kept.insert((*name).to_owned(), self.copy.get(name).to_owned());
        }
        keeps
    }

    fn said(&self, name: &str, mine: &str, why: Why) -> Said {
        Said {
            name: name.to_owned(),
            own: self.copy.get(mine).to_owned(),
            sample: self.sample.get(name).to_owned(),
            why,
        }
    }

    /// Whose numbers the copy ends with: its box, turn and flips, preset and outline.
    pub(super) fn settle(&self) -> Settled {
        let mut out = self.place(false);
        self.shape(&mut out);
        for name in ["lw", "lh", "lt"] {
            self.one(name, name, &mut out);
        }
        out
    }

    /// Whose box, turn and flips (`table`: whose size is its columns' and rows').
    pub(super) fn place(&self, table: bool) -> Settled {
        let mut out = Settled::default();
        let stated = |p: Option<&Placed>| p.is_none_or(has_box);
        if stated(Some(self.sample)) && stated(Some(self.copy)) && stated(self.base) {
            for names in [("x", "w", "fh"), ("y", "h", "fv")] {
                self.axis(names, table, &mut out);
            }
            self.one("rot", "rot", &mut out);
        } else {
            out.whole_box = self.whole("box", &BOX, &BOX[..4], has_box(self.copy), &mut out);
        }
        out
    }

    /// The preset and its adjustments: each alone where the preset is one, else together.
    fn shape(&self, out: &mut Settled) {
        let mut names: BTreeSet<&str> = geometry(self.sample);
        names.extend(geometry(self.copy));
        let g = self.copy.get("g");
        if self.sample.get("g") == g && self.base.is_none_or(|b| b.get("g") == g) {
            for name in names {
                self.one(name, name, out);
            }
            return;
        }
        names.extend(self.base.into_iter().flat_map(geometry));
        let names: Vec<&str> = names.into_iter().collect();
        out.whole_shape = self.whole("g", &names, &["g"], !g.is_empty(), out);
    }

    /// An axis: the size, and the edge the copy (or, where it left both, the copies with a
    /// size of their own) left where it was. A table's size is its rows' or columns'.
    fn axis(&self, (start, size, flip): (&str, &str, &str), table: bool, out: &mut Settled) {
        let names = (start, size);
        let mut others = [Some(self.sample), self.base].into_iter().flatten();
        let one_way = others.all(|p| p.get(flip) == self.copy.get(flip));
        let (Some(theirs), Some(mine)) = (axis(self.sample, names), axis(self.copy, names)) else {
            // a group's offset and scale
            self.one(start, start, out);
            self.one(flip, flip, out);
            return;
        };
        let base = self.base.and_then(|b| axis(b, names));
        if !one_way {
            let anyone = [start.to_owned(), flip.to_owned()].into_iter();
            let anyone = anyone.chain(EDGES.map(|e| e.size(size))).find(|n| self.owned(n));
            let names = [start, size, flip];
            self.whole(anyone.as_deref().unwrap_or(flip), &names, &names, true, out);
            return;
        }
        let edge = match base {
            Some(b) if !Edge::Start.same(mine.1, b.1) => Edge::held(mine, b),
            Some(_) => EDGES.into_iter().find(|e| self.owned(&e.size(size))),
            None => None,
        };
        let edge = edge.filter(|_| !table).unwrap_or(Edge::Start);
        let weigh = |name: &str, of: &dyn Fn((i64, i64)) -> i64, by: Edge, lost: &mut bool| {
            let alike = [
                by.same(of(theirs), of(mine)),
                base.is_some_and(|b| of(theirs) == of(b)),
                base.is_some_and(|b| by.same(of(mine), of(b))),
            ];
            let (keeps, why) = self.keeps(name, alike, true, lost);
            (keeps || alike[0], why)
        };
        let (own_size, why_size) = if table {
            (false, None)
        } else {
            weigh(&edge.size(size), &|p| p.1, Edge::Start, &mut out.lost)
        };
        let (own_edge, why_edge) = weigh(start, &|p| edge.at(p.0, p.1), edge, &mut out.lost);
        let of = |own: bool| if own { mine } else { theirs };
        let new_size = of(own_size).1;
        let place = of(own_edge);
        // (the copy's own numbers, both kept, are written as they are, not worked out again)
        let new_start = match own_edge && own_size {
            true => mine.0,
            false => edge.start(edge.at(place.0, place.1), new_size),
        };
        for (name, new, sample) in [(start, new_start, theirs.0), (size, new_size, theirs.1)] {
            if new != sample {
                out.kept.insert(name.to_owned(), new.to_string());
            }
        }
        out.said.extend(why_edge.map(|why| self.said(start, start, why)));
        out.said.extend(why_size.map(|why| self.said(size, size, why)));
    }

    /// The crop.
    pub(super) fn crop(&self) -> Settled {
        let mut out = Settled::default();
        self.one("crop", "crop", &mut out);
        out
    }

    /// The table's columns (as many as the sample's), and its rows, each by the sample's it
    /// takes its design from.
    pub(super) fn table(&self, from: &[usize]) -> Settled {
        let mut out = Settled::default();
        // (a record of another grid tells nothing)
        let base = self
            .base
            .filter(|b| ['c', 'r'].iter().all(|of| count(b, *of) == count(self.sample, *of)));
        let grid = Weighed { base, ..*self };
        for n in 0..count(self.sample, 'c') {
            let name = format!("c{n}");
            grid.one(&name, &name, &mut out);
        }
        for (n, source) in from.iter().enumerate() {
            grid.one(&format!("r{source}"), &format!("r{n}"), &mut out);
        }
        out
    }
}
