//! Owns: how a run looks ([`Look`]: its properties by name, but its language and what the
//! proofing tools noted), for telling the formats of an old text apart when a new one takes its
//! place: which of them is the plain one ([`plain`]: the fewest marks another lacks -- bold, a
//! colour, a link --, then the most letters), and what a reader calls the marks one has and
//! another has not ([`Look::beside`]).
//!
//! Must not: write a property, or know where in a text a run is.

use crate::text_format::FILLS;
use ooxml_xml::view::local;
use ooxml_xml::{Atom, Element};
use std::cmp::Reverse;
use std::sync::Arc;

/// A run's click hyperlink.
pub(super) const LINK: &str = "hlinkClick";
/// A run's fill, whichever of [`FILLS`] it is.
const FILL: &str = "fill";
/// What a reader calls a mark, in the order they are named.
const WORDS: [(&str, &str); 9] = [
    ("b", "bold"),
    ("i", "italic"),
    ("u", "underlined"),
    ("strike", "struck through"),
    (LINK, "a link"),
    (FILL, "coloured"),
    ("highlight", "highlighted"),
    ("cap", "in capitals"),
    ("latin", "in its font"),
];

/// A property's value: an attribute's, or a child element.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Attribute(Atom),
    Child(Arc<Element>),
}

impl Value {
    /// Whether it says that `name` is off (`b="0"`): a run of its own, but no mark.
    fn is_off(&self, name: &str) -> bool {
        let Value::Attribute(value) = self else { return false };
        matches!(
            (name, &**value),
            ("b" | "i", "0" | "false") | ("u" | "cap", "none") | ("strike", "noStrike") | ("baseline" | "spc", "0")
        )
    }
}

/// The name `local_name` goes by in a [`Look`]: any fill is the fill.
fn key(local_name: &str) -> &str {
    if FILLS.contains(&local_name) {
        FILL
    } else {
        local_name
    }
}

/// Whether nobody sees the property `name`: a run's language, what the proofing tools noted on it.
pub(super) fn is_unseen(name: &str) -> bool {
    let noted = matches!(name, "dirty" | "err" | "noProof" | "smtClean" | "smtId" | "bmk");
    noted || matches!(name, "lang" | "altLang" | "kumimoji" | "normalizeH")
}

/// Whether text with `name` stands out beside text without it; a size or a face does not.
fn is_mark(name: &str) -> bool {
    !matches!(name, "sz" | "latin" | "ea" | "cs" | "sym" | "kern")
}

/// A run's properties as they show, by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Look(Vec<(String, Value)>);

impl Look {
    /// How a run with these `properties` (`a:rPr`, `a:endParaRPr`) looks.
    pub(super) fn of(properties: Option<&Element>) -> Look {
        let mut all = Vec::new();
        for attribute in properties.map(Element::attributes).unwrap_or_default() {
            let name = attribute.name.local();
            if !is_unseen(name) {
                all.push((name.to_owned(), Value::Attribute(Arc::clone(&attribute.value))));
            }
        }
        for child in properties.iter().flat_map(|p| p.child_elements()) {
            if local(child) != "extLst" {
                all.push((key(local(child)).to_owned(), Value::Child(Arc::clone(child))));
            }
        }
        all.sort_by(|a, b| a.0.cmp(&b.0));
        Look(all)
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|(n, _)| n == key(name)).map(|(_, value)| value)
    }

    /// What it has of `name`, where that shows.
    fn shown(&self, name: &str) -> Option<&Value> {
        self.get(name).filter(|value| !value.is_off(name))
    }

    /// Whether it states `name` itself, on or off.
    pub(super) fn states(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Whether it has of `name` what `other` has.
    pub(super) fn alike_in(&self, name: &str, other: &Look) -> bool {
        self.get(name) == other.get(name)
    }

    /// How many of its marks one of `among` lacks.
    fn marks(&self, among: &[&Look]) -> usize {
        let lacked = |name: &str| among.iter().any(|other| other.shown(name).is_none());
        self.0
            .iter()
            .filter(|(name, value)| is_mark(name) && !value.is_off(name) && lacked(name))
            .count()
    }

    /// Its size, hundredths of a point.
    fn size(&self) -> Option<u32> {
        match self.get("sz") {
            Some(Value::Attribute(size)) => size.parse().ok(),
            _ => None,
        }
    }

    /// What a reader calls what it has and `plain` has not: `bold`, `coloured`, `larger`.
    pub(super) fn beside(&self, plain: &Look) -> Vec<&'static str> {
        let has = |name: &str| self.shown(name).is_some() && !self.alike_in(name, plain);
        let mut out: Vec<&'static str> = WORDS.iter().filter(|(name, _)| has(name)).map(|(_, w)| *w).collect();
        if let (Some(own), Some(other)) = (self.size(), plain.size()) {
            if own != other {
                out.push(if own > other { "larger" } else { "smaller" });
            }
        }
        out
    }
}

/// Which of `looks`, each with how many letters it has, is the plain one: the fewest marks
/// another lacks, then the most letters, then the first; `None` of none.
pub(super) fn plain(looks: &[(&Look, usize)]) -> Option<usize> {
    let all: Vec<&Look> = looks.iter().map(|(look, _)| *look).collect();
    (0..looks.len()).min_by_key(|at| {
        looks
            .get(*at)
            .map(|(look, letters)| (look.marks(&all), Reverse(*letters)))
    })
}
