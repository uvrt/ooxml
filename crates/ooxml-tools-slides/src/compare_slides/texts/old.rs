//! Owns: which texts the copies of a run still have from the slides they came from ([`Run::told`]).
//! A copy's text is *old* where the first slide says the same in the same place, or, for a copy of an
//! already filled copy, that one does. What is told, each list in the order of the slide:
//!
//! - `unfilled`: a copy on which nothing was changed, or three quarters of what it says is old; the
//!   texts no copy changed are not counted, since a table of labels would make every copy unfilled.
//!   Its texts are not listed again.
//! - `left`: a text that is old on some copies while another copy has its own there: with all its
//!   places, a table's column or row, a shape or a chart as one entry where all of it is old.
//! - `maybe`: the same for a text of up to three words, which may be right and alike by chance: the
//!   rarest first, at most [`SHORT`].
//! - `on_all`: a text no copy changed. It is a label, or nobody filled it: only a reader can tell, so
//!   it is told, once.
//!
//! Must not: read a slide (`super::read` does).

use super::read::{Holder, Part, Place, SlideTexts, Text};
use crate::check::contrast::quoted;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The lists in their order, each with what a summary says of the number of its entries.
pub(super) const LISTS: [(&str, &str); 4] = [
    (UNFILLED, "not filled"),
    (LEFT, "of its texts left on some of them"),
    (MAYBE, "short ones the same, which may be right"),
    (ON_ALL, "on every one: labels, or texts nobody filled, so look at them"),
];
const UNFILLED: &str = "unfilled";
pub(super) const LEFT: &str = "left";
pub(super) const MAYBE: &str = "maybe";
/// Its entries are `[place, text]`, the place on the first slide.
pub(super) const ON_ALL: &str = "on_all";

/// The places an entry lists; `more` counts the others.
const LISTED: usize = 12;
/// The texts `maybe` lists; `maybe_more` counts the others.
const SHORT: usize = 8;
/// A text of so many words, or characters, is not alike by chance.
const WORDS: usize = 4;
const CHARS: usize = 25;
/// The least texts of its own by which a copy can be told unfilled: fewer are listed.
const FEW: usize = 4;
/// The characters a text is shown in at most, where it has no space to be shortened at.
const SHOWN: usize = 100;

/// The slides of a run: the first slide, its copies, then slides between them that are not compared.
pub(super) struct Run {
    pub slides: Vec<SlideTexts>,
    /// For each of `slides`, those it came from, the first slide first; none but for a copy.
    pub from: Vec<Vec<usize>>,
}

/// What is told of a run: each entry with its list, in the order of [`LISTS`].
#[derive(Debug, Default)]
pub(super) struct Told {
    pub entries: Vec<(&'static str, Value)>,
    pub maybe_more: usize,
}

/// The texts of the first slide no copy changed, by place.
type Labels = BTreeMap<Place, BTreeSet<Part>>;
/// What a copy says but for its labels, by place: an old text with the slide it is from.
type Own = BTreeMap<Place, BTreeMap<Part, Option<usize>>>;

/// Texts of one place told together, and where they are: a whole shape's, a table's column or row, or
/// one text, by its name where the address does not say which it is.
struct Line<'r> {
    address: String,
    name: Option<&'static str>,
    first: Part,
    texts: Vec<&'r Text>,
}

/// An old line, and where it is on each copy that has it.
struct Old<'r> {
    place: Place,
    from: usize,
    line: Line<'r>,
    at: Vec<String>,
}

impl Run {
    fn address(&self, n: usize) -> &str {
        self.slides.get(n).map_or("", |s| s.address.as_str())
    }

    fn copies(&self) -> impl Iterator<Item = usize> + '_ {
        let copies = self.from.iter().enumerate().filter(|(_, from)| !from.is_empty());
        copies.map(|(n, _)| n)
    }

    /// The first of the slides `copy` came from that says `text` at `place` too, and as which text.
    fn origin(&self, copy: usize, place: Place, part: Part, text: &Text) -> Option<(usize, Part)> {
        let mut from = self.from.get(copy)?.iter();
        from.find_map(|n| Some((*n, self.slides.get(*n)?.alike(place, part, text)?)))
    }

    /// The texts of the first slide no copy changed, of those a copy still has.
    fn labels(&self) -> Labels {
        let mut out = Labels::new();
        for (&place, holder) in self.slides.first().into_iter().flat_map(|s| &s.places) {
            for (part, text) in holder.said() {
                let copies = || self.copies().filter_map(|n| self.slides.get(n));
                let is_kept = copies().any(|copy| copy.alike(place, part, text).is_some());
                if is_kept && !copies().any(|copy| copy.is_changed(place, part, text)) {
                    out.entry(place).or_default().insert(part);
                }
            }
        }
        out
    }

    /// What `copy` says that is not among `labels`.
    fn own(&self, copy: usize, labels: &Labels) -> Own {
        let mut out = Own::new();
        for (&place, holder) in self.slides.get(copy).into_iter().flat_map(|s| &s.places) {
            for (part, text) in holder.said() {
                let from = self.origin(copy, place, part, text);
                let is_label = |theirs: Part| labels.get(&place).is_some_and(|parts| parts.contains(&theirs));
                if !matches!(from, Some((0, theirs)) if is_label(theirs)) {
                    out.entry(place).or_default().insert(part, from.map(|(n, _)| n));
                }
            }
        }
        out
    }

    /// The slide of those `copy` came from that says all it says and nothing else.
    fn untouched(&self, copy: usize) -> Option<usize> {
        let slide = self.slides.get(copy)?;
        let mut from = self.from.get(copy)?.iter().copied();
        from.find(|n| self.slides.get(*n).is_some_and(|s| slide.says_what(s)))
    }

    /// `copy`'s entry in `unfilled`, `own` what it says that is no label.
    fn unfilled(&self, copy: usize, own: &Own) -> Option<Value> {
        let slide = self.address(copy);
        match self.untouched(copy) {
            Some(0) => return Some(json!({"slide": slide, "untouched": true})),
            Some(from) => return Some(json!({"slide": slide, "untouched": true, "from": self.address(from)})),
            None => {}
        }
        let all = || own.values().flat_map(BTreeMap::values);
        let (old, of) = (all().flatten().count(), all().count());
        (of >= FEW && 4 * old >= 3 * of).then(|| json!({"slide": slide, "old": old, "of": of}))
    }

    /// The old texts of the copies in `filled`, each with what it says that is no label, in the order
    /// of the slide: one of [`is_long`] is an entry by its place, any other by what it says.
    fn old<'r>(&'r self, filled: &[(usize, Own)]) -> Vec<Old<'r>> {
        let mut out: Vec<Old<'r>> = Vec::new();
        let mut known: HashMap<(Option<Place>, String, usize), usize> = HashMap::new();
        for (copy, own) in filled {
            for (&place, texts) in own {
                let Some(holder) = self.slides.get(*copy).and_then(|s| s.places.get(&place)) else {
                    continue;
                };
                let all = texts.keys().copied().collect();
                for from in texts.values().flatten().copied().collect::<BTreeSet<usize>>() {
                    let old = texts.iter().filter(|(_, n)| **n == Some(from)).map(|(part, _)| *part);
                    for line in lines(holder, &old.collect(), &all) {
                        let says: Vec<&str> = line.texts.iter().map(|t| t.key.as_str()).collect();
                        let says = format!("{:?} {}", line.name, says.join("\n"));
                        let key = (is_long(&line.texts).then_some(place), says, from);
                        let n = *known.entry(key).or_insert(out.len());
                        let address = line.address.clone();
                        if n == out.len() {
                            let at = Vec::new();
                            out.push(Old { place, from, line, at });
                        }
                        if let Some(old) = out.get_mut(n) {
                            old.at.push(address);
                        }
                    }
                }
            }
        }
        out.sort_by_key(|old| (old.place, old.line.first));
        out
    }

    /// What is told of the run.
    pub(super) fn told(&self) -> Told {
        let labels = self.labels();
        let mut out = Told::default();
        let mut filled = Vec::new();
        for copy in self.copies() {
            let own = self.own(copy, &labels);
            match self.unfilled(copy, &own) {
                Some(entry) => out.entries.push((UNFILLED, entry)),
                None => filled.push((copy, own)),
            }
        }
        let (left, mut maybe): (Vec<_>, Vec<_>) = self.old(&filled).into_iter().partition(|o| is_long(&o.line.texts));
        maybe.sort_by_key(|old| old.at.len());
        out.maybe_more = maybe.len().saturating_sub(SHORT);
        maybe.truncate(SHORT);
        for (list, old) in [(LEFT, left), (MAYBE, maybe)] {
            out.entries.extend(old.iter().map(|old| (list, self.entry(old))));
        }
        // where nobody touched a copy, `unfilled` has said it of every text
        if self.copies().any(|copy| self.untouched(copy) != Some(0)) {
            out.entries
                .extend(self.on_all(&labels).into_iter().map(|entry| (ON_ALL, entry)));
        }
        out
    }

    fn entry(&self, old: &Old<'_>) -> Value {
        let mut out = Map::new();
        out.insert("text".into(), Value::from(shown(&old.line.texts)));
        if let Some(name) = old.line.name {
            out.insert("part".into(), Value::from(name));
        }
        let at = old.at.iter().take(LISTED).map(|a| Value::from(a.as_str()));
        out.insert("at".into(), at.collect());
        if old.at.len() > LISTED {
            out.insert("more".into(), Value::from(old.at.len() - LISTED));
        }
        if old.from > 0 {
            out.insert("from".into(), Value::from(self.address(old.from)));
        }
        Value::Object(out)
    }

    /// The entries of `labels`, the longer texts first: a label is short more often than a text nobody
    /// filled.
    fn on_all(&self, labels: &Labels) -> Vec<Value> {
        let mut out = Vec::new();
        for (place, parts) in labels {
            if let Some(holder) = self.slides.first().and_then(|s| s.places.get(place)) {
                let all = holder.said().map(|(part, _)| part).collect();
                out.extend(lines(holder, parts, &all));
            }
        }
        out.sort_by_key(|line| !is_long(&line.texts));
        let place = |line: &Line<'_>| match line.name {
            Some(name) => format!("{} {name}", line.address),
            None => line.address.clone(),
        };
        out.iter()
            .map(|line| json!([place(line), shown(&line.texts)]))
            .collect()
    }
}

/// The texts `some` of the texts `all` of `holder`, in as few lines as say them: the whole of it, else
/// a table's columns and rows of which all is among them, else one by one.
fn lines<'r>(holder: &'r Holder, some: &BTreeSet<Part>, all: &BTreeSet<Part>) -> Vec<Line<'r>> {
    let line = |end: String, parts: &BTreeSet<Part>| Line {
        address: format!("{}{end}", holder.address),
        name: None,
        first: parts.first().copied().unwrap_or(Part::AltText),
        texts: parts.iter().filter_map(|part| holder.texts.get(part)).collect(),
    };
    if some.len() > 1 && some == all {
        return vec![line(String::new(), some)];
    }
    let mut out = Vec::new();
    let mut told: BTreeSet<Part> = BTreeSet::new();
    for name in ["col", "row"] {
        let mut by_number: BTreeMap<usize, BTreeSet<Part>> = BTreeMap::new();
        for part in all {
            if let Part::Cell(row, column) = *part {
                let number = if name == "col" { column } else { row };
                by_number.entry(number).or_default().insert(*part);
            }
        }
        for (number, parts) in by_number {
            if parts.len() > 1 && parts.is_subset(some) && !parts.is_subset(&told) {
                out.push(line(format!("/{name}{number}"), &parts));
                told.extend(parts);
            }
        }
    }
    out.extend(some.difference(&told).map(|part| Line {
        address: holder.address_of(*part),
        name: part.name(),
        ..line(String::new(), &BTreeSet::from([*part]))
    }));
    out
}

/// Whether `texts` together say too much to be alike by chance.
fn is_long(texts: &[&Text]) -> bool {
    let words = texts.iter().map(|t| t.text.split_whitespace().count()).sum::<usize>();
    let chars = texts.iter().map(|t| t.text.trim().chars().count()).sum::<usize>();
    words >= WORDS || chars >= CHARS
}

/// `texts` as an entry shows them: their first words, as the deck's other reads shorten a text.
fn shown(texts: &[&Text]) -> String {
    let all: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    let first = quoted(&all.join(" | "));
    let past = first.char_indices().nth(SHOWN).map(|(at, _)| at);
    match past.and_then(|at| first.get(..at)) {
        Some(cut) => format!("{cut}…"),
        None => first,
    }
}
