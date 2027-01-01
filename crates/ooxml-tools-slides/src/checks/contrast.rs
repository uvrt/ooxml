//! Owns: the text a changing call leaves hard to read, as its checks tell it (`contrast`,
//! `contrast_unknown`; the application's `deck_format(min_contrast=...)`, decision
//! contrast-told-2026-12-26): of the slides the call may have changed the look of, each text below
//! the minimum that was not so before the call -- its words, its colour, what is behind it or its
//! ratio other than in the version before, which is weighed only for a slide that has any now -- so
//! that no later call tells it again; and a chart that is not laid out or a diagram without a stored
//! drawing, where the call changed it, as not measured.
//!
//! One entry per shape or cell, lowest first, at most [`LISTED`] a reply; alike cells of one table,
//! and alike texts of slides made or drawn anew by a layout, a master or a theme, are one entry that
//! counts the others (`more`); so is one symbol in one colour on one ground, slide by slide. A chart's or a diagram's alike texts are one already (`count`).
//!
//! Must not: weigh a text ([`crate::check::contrast`] does).

use super::chart_labels::ChartLabels;
use super::Measuring;
use crate::call::SmallPictures;
use crate::check::contrast::{others_note, symbols, Contrast, Found, Scope, Shown, Weigher, CHARTED};
use crate::minimum::MinContrast;
use crate::read::outline::{related, REL};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_base::Cancel;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_xml::view::{child, elements};
use ooxml_xml::Element;
use serde_json::{Map, Value};

/// The texts listed in one reply, lowest first; `contrast_left_out` counts the rest.
const LISTED: usize = 12;
/// The texts not measured listed in one reply.
const UNKNOWN_LISTED: usize = 4;
const UNKNOWN_NOTE: &str = "contrast_unknown: not measured, not known to be low: over names what cannot be sampled, or the chart or diagram whose own text it is; look at the render";
/// The attributes a chart's or a diagram's frame names its parts by (`c:chart`, `dgm:relIds`).
const PARTS: [&str; 4] = ["id", "dm", "qs", "cs"];

/// What a changing call's checks hold its text to.
#[derive(Clone, Copy)]
pub struct ContrastAsked<'a> {
    /// The application's minimum contrast.
    pub minimum: MinContrast,
    /// The deck before the call.
    pub before: &'a Deck,
    /// The deck's pictures decoded small, as its session keeps them.
    pub pictures: Option<&'a dyn SmallPictures>,
    /// The slides whose look the call changed (its own, a layout's, a master's, a theme's).
    pub slides: &'a [u32],
    /// Whether it changed a layout, a master or a theme.
    pub wide: bool,
}

/// The checks after a call finish: its change is made.
struct Finishes;

impl Cancel for Finishes {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// What makes texts alike: their table, or nothing where each stands for its slide's kind (the
/// text's own address otherwise), and what is wrong with them.
type Alike = (String, Option<Scope>, String, String, String, String, bool);

/// The texts told, each with how many others are like it.
#[derive(Default)]
struct Texts(Vec<(Alike, Contrast, usize)>);

impl Texts {
    fn add(&mut self, contrast: Contrast, wide: bool) {
        // a symbol: one entry a slide for alike ones, which counts them itself
        if let Some((_, first, _)) = self.0.iter_mut().find(|(_, c, _)| symbols::alike(c, &contrast, wide)) {
            first.count += contrast.count;
            return;
        }
        let whose = match contrast.shape.split_once("/cell") {
            _ if wide => String::new(),
            Some((table, _)) => table.to_owned(),
            None => contrast.shape.clone(),
        };
        let alike = (
            whose,
            contrast.scope,
            contrast.colour.clone(),
            contrast.behind.clone(),
            contrast.source.clone(),
            on_its_slide(&contrast.over).to_owned(),
            contrast.large,
        );
        match self.0.iter_mut().find(|(other, ..)| *other == alike) {
            Some((_, least, more)) => {
                *more += 1;
                if contrast.ratio < least.ratio {
                    *least = contrast;
                }
            }
            None => self.0.push((alike, contrast, 0)),
        }
    }

    /// Into `out` as `name`: the first `most`, lowest first, how many texts are left out, and `note`.
    fn give(mut self, name: &str, most: usize, note: impl FnOnce() -> String, out: &mut Map<String, Value>) {
        if self.0.is_empty() {
            return;
        }
        let ratio = |of: &Contrast| of.ratio.unwrap_or(0.0);
        self.0.sort_by(|a, b| ratio(&a.1).total_cmp(&ratio(&b.1)));
        let stood = |c: &Contrast| {
            if c.symbol.is_some() && c.scope.is_none() {
                c.count
            } else {
                1
            }
        };
        let left_out: usize = self.0.iter().skip(most).map(|(_, c, more)| more + stood(c)).sum();
        let listed = self.0.iter().take(most).map(|(_, contrast, more)| {
            let mut entry = contrast.to_json();
            if *more > 0 {
                entry.insert("more".into(), Value::from(*more));
            }
            Value::Object(entry)
        });
        out.insert(name.to_owned(), Value::Array(listed.collect()));
        if left_out > 0 {
            out.insert(format!("{name}_left_out"), Value::from(left_out));
        }
        out.insert(format!("{name}_note"), Value::from(note()));
    }
}

/// `over` without its slide: `257.4` is `4`, a layout's or master's member itself.
fn on_its_slide(over: &str) -> &str {
    match over.split_once('.') {
        Some((slide, local)) if slide.bytes().all(|b| b.is_ascii_digit()) => local,
        _ => over,
    }
}

/// The shapes whose text the check of a call that leaves `deck` names in its reply.
pub(crate) fn named(deck: &Deck, measuring: Measuring<'_>, asked: ContrastAsked<'_>) -> Vec<String> {
    let mut told = Told::new(deck, measuring, asked);
    told.others(&[]);
    let mut out = Map::new();
    told.into(&mut out);
    let entries = out.get("contrast").and_then(Value::as_array).into_iter().flatten();
    let shapes = entries.filter_map(|entry| entry.get("shape")?.as_str());
    shapes.map(str::to_owned).collect()
}

/// The texts a call left hard to read, gathered slide by slide.
pub(super) struct Told<'a> {
    asked: ContrastAsked<'a>,
    deck: &'a Deck,
    now: Weigher<'a>,
    then: Weigher<'a>,
    low: Texts,
    unknown: Texts,
}

impl<'a> Told<'a> {
    pub fn new(deck: &'a Deck, measuring: Measuring<'a>, asked: ContrastAsked<'a>) -> Told<'a> {
        // each version measured with its own faces: the memos kept across versions are the newest's
        let before = Measuring {
            layouts: None,
            ..measuring
        };
        let weigher = |deck, measuring| Weigher::new(deck, measuring, asked.minimum, asked.pictures, &Finishes);
        Told {
            asked,
            deck,
            now: weigher(deck, measuring),
            then: weigher(asked.before, before),
            low: Texts::default(),
            unknown: Texts::default(),
        }
    }

    /// The texts of a slide the call touched, resolved; its charts' axes whose labels do not fit are
    /// given back, for the charts are laid out here.
    pub fn slide(&mut self, of: Shown<'_>) -> Vec<ChartLabels> {
        let mut found = self.now.resolved(of);
        let labels = std::mem::take(&mut found.labels);
        let whole = found.unknown.extract_if(.., |c| c.whole).collect::<Vec<_>>();
        self.add(of.entry, found);
        if whole.is_empty() {
            return labels;
        }
        let made = self.asked.before.slide(of.entry.id).is_none();
        for shape in of.sheet.shapes().iter().filter(|s| s.kind() == "graphicFrame") {
            let address = format!("{}.{}", of.entry.id, shape.local.as_deref().unwrap_or_default());
            let Some(own) = whole.iter().find(|c| c.shape == address) else {
                continue;
            };
            if made || self.changed(&of.entry.part, shape.element) {
                self.unknown.add(own.clone(), self.asked.wide || made);
            }
        }
        labels
    }

    /// The texts of the slides whose look the call changed beside those `measured`.
    pub fn others(&mut self, measured: &[u32]) {
        for id in self.asked.slides.iter().filter(|id| !measured.contains(id)) {
            if let Some(entry) = self.deck.slide(*id) {
                let mut found = self.now.slide(entry);
                // (none of these the call changed)
                found.unknown.retain(|c| !c.whole);
                self.add(entry, found);
            }
        }
    }

    /// `found` on the slide `entry`, but for what was so before the call.
    fn add(&mut self, entry: &SlideEntry, found: Found) {
        if found.measured.is_empty() && found.unknown.is_empty() {
            return;
        }
        let before = self.asked.before.slide(entry.id);
        let wide = self.asked.wide || before.is_none();
        if before.is_some_and(|before| !wide && self.coloured_alike(before, entry)) {
            self.then.take_charts(&self.now);
        }
        let then = before.map(|entry| self.then.slide(entry)).unwrap_or_default();
        for (texts, found, then) in [
            (&mut self.low, found.measured, &then.measured),
            (&mut self.unknown, found.unknown, &then.unknown),
        ] {
            for contrast in found {
                if !then.iter().any(|t| t.same(&contrast)) {
                    texts.add(contrast, wide);
                }
            }
        }
    }

    /// Whether the slide shows its charts in the same colours and faces `before` the call as now,
    /// a call that changed no layout, master or theme.
    fn coloured_alike(&self, before: &SlideEntry, now: &SlideEntry) -> bool {
        let map = |deck: &Deck, entry: &SlideEntry| Some(deck.slide_part(&entry.part).ok()??.colour_override.clone());
        before.layout == now.layout
            && before.master == now.master
            && map(self.asked.before, before) == map(self.deck, now)
    }

    /// Whether the call changed the chart or diagram the graphic frame `frame` of `part` shows: a
    /// part it names is not the one of the version before.
    fn changed(&self, part: &str, frame: &Element) -> bool {
        let data = child(frame, "graphic").and_then(|g| child(g, "graphicData"));
        let Some(names) = data.and_then(|d| elements(d).next()) else {
            return false;
        };
        let (now, then) = (self.deck.package(), self.asked.before.package());
        PARTS
            .iter()
            .filter_map(|name| related(now, part, names.attribute(Some(REL), name)))
            .any(|target| match (now.part(&target), then.part(&target)) {
                (Some(now), Some(then)) => !now.same(then),
                _ => true,
            })
    }

    /// `contrast` and `contrast_unknown` in `out`; nothing where there is none.
    pub fn into(self, out: &mut Map<String, Value>) {
        let MinContrast { text, large } = self.asked.minimum;
        let charted = self.low.0.iter().any(|(_, c, _)| c.scope.is_some());
        let graphics = symbols::note(self.low.0.iter().map(|(_, c, _)| c), self.asked.minimum);
        let others = others_note(self.low.0.iter().map(|(_, c, _)| c));
        let note = || {
            format!(
                "contrast: text this call left hard to read, lowest first: the ratio of its colour to what is behind it (over) is below the application's {}:1 ({}:1 for 18 pt, or 14 pt bold). Change the text's colour, or its shape's fill; more: others alike{others}{}{graphics}",
                fixed6_trimmed(text),
                fixed6_trimmed(large),
                if charted { CHARTED } else { "" }
            )
        };
        self.low.give("contrast", LISTED, note, out);
        self.unknown
            .give("contrast_unknown", UNKNOWN_LISTED, || UNKNOWN_NOTE.to_owned(), out);
    }
}
