//! Owns: whose format a text of the copy ends with when its sample is followed
//! ([`Weighing::pick`]), one property at a time (a size, a face, an alignment), and what is said
//! of one kept ([`KeptText`]).
//!
//! **By the value replaced**: the sample's texts a copy's may take after ([`Candidate`]) are
//! the one in its place or, where the copy's text is laid out unlike, those of its paragraph
//! or level. The copy's follows those whose recorded value it still has, to their new one; where
//! they were given different ones nothing is spread, and the change is said. A value the copy
//! set itself that is the recorded one by chance follows too. A run's size, weight, slant, line
//! and face are compared as drawn: inherited or stated alike ([`super::drawn`]).
//!
//! **Its own** is one the record does not have: kept, and said where the sample changed it too.
//! Unlike a colour's or a box's ([`super::whose`]), it does not hold back the other copies'.
//!
//! **No record** (an earlier release's): a paragraph's and a frame's follow, a value a run
//! states is kept and said; in a text laid out unlike, one most of the copy's text has follows,
//! as 0.1 had it.
//!
//! Main's ruling `follow-own-text-2026-12-25`. Must not: read or change XML.

use ooxml_slides::sample_text::Format;
use std::borrow::Cow;
use std::collections::BTreeSet;

/// How many properties and shapes an entry of kept formats lists.
const LISTED: usize = 5;

/// A text of the sample a copy's may take after.
pub(super) struct Candidate<'a> {
    /// Its format as recorded.
    pub was: Option<&'a Format>,
    pub now: &'a Format,
    /// Its paragraph, on the sample.
    pub paragraph: usize,
}

/// Why a format unlike the sample's was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Why {
    /// The copy has its own, and the sample changed too.
    Own,
    /// The sample changed it on a part of the text the copy's has no one place for.
    Unplaced,
    /// Nothing records what the sample had.
    Unknown,
}

/// A format kept: the sample's shape's id, where (the copy's address), what, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptText {
    pub(super) sample: String,
    pub(super) at: String,
    pub(super) what: String,
    pub(super) why: Why,
}

/// What a text ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Own,
    /// The candidate's.
    Take(usize),
}

/// A copy's text and what it may take after.
pub(super) struct Weighing<'a> {
    pub own: &'a Format,
    pub candidates: Vec<Candidate<'a>>,
    /// What the record has of the sample's texts there, where they were laid out unlike now.
    pub pool: Option<Vec<&'a Format>>,
    /// Without a record: what most of the copy's text there has.
    pub usual: Option<&'a Format>,
    /// Whether one nothing records follows (a paragraph's, a frame's).
    pub loose: bool,
    /// Whether the record is only the sample's earlier version as it is now.
    pub assumed: bool,
    /// Whether the call has the copy take the sample's.
    pub take: bool,
    /// What a run of the sample's paragraph that states no such property is drawn with.
    pub drawn: &'a dyn Fn(usize, &str) -> String,
}

/// A pick, why it is said, and whether the copy lost one of its own.
type Picked = (Pick, Option<Why>, bool);

impl Weighing<'_> {
    /// `stated` as drawn in the sample's `paragraph`.
    fn seen<'v>(&self, paragraph: usize, name: &str, stated: &'v str) -> Cow<'v, str> {
        match stated {
            "" => Cow::Owned((self.drawn)(paragraph, name)),
            stated => Cow::Borrowed(stated),
        }
    }

    /// Whose the property `name` is.
    pub(super) fn pick(&self, name: &str) -> Picked {
        let own = self.own.get(name);
        let mut now = self.candidates.iter().map(|c| c.now.get(name));
        if now.all(|n| n == own) {
            return (Pick::Own, None, false);
        }
        let was: Option<Vec<&str>> = self.candidates.iter().map(|c| Some(c.was?.get(name))).collect();
        if self.take {
            let there = was.iter().flatten().position(|w| *w == own);
            return (Pick::Take(there.unwrap_or(0)), None, !own.is_empty() && there.is_none());
        }
        let (pick, why) = match (was, &self.pool) {
            (Some(was), _) => self.recorded(name, own, &was),
            (None, Some(pool)) => self.pooled(name, own, pool),
            (None, None) => self.unrecorded(name, own),
        };
        (pick, why, false)
    }

    /// The candidates' values now, as drawn.
    fn now(&self, name: &str) -> Vec<Cow<'_, str>> {
        let each = self.candidates.iter();
        each.map(|c| self.seen(c.paragraph, name, c.now.get(name))).collect()
    }

    /// Each candidate's recorded value known.
    fn recorded(&self, name: &str, own: &str, was: &[&str]) -> (Pick, Option<Why>) {
        let changed = self.candidates.iter().zip(was).any(|(c, w)| c.now.get(name) != *w);
        if !changed && (own.is_empty() || !self.assumed) {
            return (Pick::Own, None);
        }
        let now = self.now(name);
        let first = self.candidates.first().map_or(0, |c| c.paragraph);
        let mine = self.seen(first, name, own);
        let had = self.candidates.iter().zip(was);
        let had: Vec<bool> = had.map(|(c, w)| self.seen(c.paragraph, name, w) == mine).collect();
        // (one that states none set none itself: it goes with all of them)
        let all = own.is_empty() && !had.contains(&true);
        let mut there = (0..now.len()).filter(|i| all || had.get(*i) == Some(&true));
        let Some(at) = there.next() else {
            let why = if self.assumed { Why::Unknown } else { Why::Own };
            return (Pick::Own, (!now.contains(&mine)).then_some(why));
        };
        if there.any(|i| now.get(i) != now.get(at)) {
            return (Pick::Own, Some(Why::Unplaced));
        }
        match now.get(at) == Some(&mine) {
            true => (Pick::Own, None),
            false => (Pick::Take(at), None),
        }
    }

    /// The recorded values known, not which is whose.
    fn pooled(&self, name: &str, own: &str, pool: &[&Format]) -> (Pick, Option<Why>) {
        let now = self.now(name);
        let first = self.candidates.first().map_or(0, |c| c.paragraph);
        let mine = self.seen(first, name, own);
        let had = |v: &str| pool.iter().any(|f| self.seen(first, name, f.get(name)) == v);
        let is_new = now.iter().any(|n| !had(n));
        let one = now.iter().all(|n| Some(n) == now.first());
        match (own.is_empty() || had(&mine), is_new) {
            _ if now.contains(&mine) => (Pick::Own, None),
            (false, true) => (Pick::Own, Some(Why::Own)),
            (false, false) => (Pick::Own, None),
            (true, true) if one => (Pick::Take(0), None),
            (true, true) => (Pick::Own, Some(Why::Unplaced)),
            (true, false) => (Pick::Own, (!own.is_empty()).then_some(Why::Unknown)),
        }
    }

    /// Nothing recorded.
    fn unrecorded(&self, name: &str, own: &str) -> (Pick, Option<Why>) {
        let follows = match self.usual {
            Some(usual) if usual.get(name) != own => return (Pick::Own, None),
            Some(_) => true,
            None => self.loose || own.is_empty(),
        };
        let now = self.now(name);
        if follows && now.iter().all(|n| Some(n) == now.first()) {
            return (Pick::Take(0), None);
        }
        let first = self.candidates.first().map_or(0, |c| c.paragraph);
        let is_there = now.contains(&self.seen(first, name, own));
        (Pick::Own, (!is_there && !own.is_empty()).then_some(Why::Unknown))
    }
}

/// The property `name` as the tools call it; `cell`: a table cell's own.
pub(super) fn called(name: &str, cell: bool) -> String {
    let called = match name {
        "sz" => "size",
        "b" => "bold",
        "i" => "italic",
        "u" => "underline",
        "latin" | "ea" | "cs" | "sym" => "font",
        "fill" => "color",
        "spc" => "letter spacing",
        "cap" => "capitals",
        "algn" => "align",
        "lvl" => "level",
        "lnSpc" => "line_spacing",
        "spcBef" => "space_before",
        "spcAft" => "space_after",
        "marL" | "marR" | "marT" | "marB" if cell => "insets",
        "bu" | "buClr" | "buSz" | "marL" | "indent" => "bullet",
        "lIns" | "rIns" | "tIns" | "bIns" => "insets",
        "fit" => "autofit",
        "anchorCtr" => "anchor",
        "list" => "list style",
        name => name,
    };
    called.to_owned()
}

/// The first of `all`, and how many more.
fn listed<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    let mut each: Vec<&str> = Vec::new();
    for one in all {
        if !each.contains(&one) {
            each.push(one);
        }
    }
    let more = each.len().saturating_sub(LISTED);
    each.truncate(LISTED);
    let named = each.join(", ");
    if more > 0 {
        format!("{named} and {more} more")
    } else {
        named
    }
}

/// How many shapes and cells of a copy keep formats, and what is said of them.
pub(super) fn said(kept: &[KeptText]) -> Option<(usize, String)> {
    let count = kept.iter().map(|k| k.at.as_str()).collect::<BTreeSet<_>>().len();
    let reasons = [
        (Why::Own, "own kept, the sample changed too"),
        (
            Why::Unplaced,
            "changed on a part of the sample's text this copy's has no one place for",
        ),
        (Why::Unknown, "own kept, nothing records what the sample had"),
    ];
    let mut out = Vec::new();
    for (why, reason) in reasons {
        let of = || kept.iter().filter(move |k| k.why == why);
        if of().next().is_some() {
            let what = listed(of().map(|k| k.what.as_str()));
            out.push(format!("{what} ({}): {reason}", listed(of().map(|k| k.at.as_str()))));
        }
    }
    (count > 0).then(|| (count, out.join("; ")))
}
