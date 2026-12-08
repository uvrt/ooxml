//! Owns: `contrast` on a document (W-facts WF1, decision `word-check-contrast-2026-12-06`):
//! each paragraph's text drawn below a WCAG 2 contrast ratio with what is behind it, at its
//! worst, lowest first -- the colour each span is drawn in and the topmost fill behind it as
//! the page's read keeps them ([`crate::ink`]), the ratio ([`ooxml_colour::wcag::ratio`])
//! held to the threshold, two thirds of it for large text ([`ooxml_colour::wcag::held_to`]).
//! Text over a drawing behind the text is listed after the measured, behind it `unknown`.
//!
//! Must not: paint, or decide what text is drawn in or over (the paint and the read have).

use super::sizes::{owner, Owner};
use super::Facts;
use crate::ink::{Behind, Ink};
use ooxml_base::pyfmt::round2;
use ooxml_colour::wcag::{held_to, is_large, ratio};
use std::collections::HashMap;

/// Words of the paragraph's text an entry quotes.
const WORDS: usize = 8;

/// One paragraph's text at its least contrast.
#[derive(Debug, Clone, PartialEq)]
pub struct Contrast {
    /// The paragraph's id.
    pub para: String,
    /// The first words of its text.
    pub text: String,
    /// The text's colour as drawn, `#RRGGBB`.
    pub colour: String,
    /// What is behind it, `#RRGGBB`, or `unknown`.
    pub behind: String,
    /// The ratio, two decimals (`None`: behind unknown).
    pub ratio: Option<f64>,
    /// Where its colour comes from: `automatic` (Word chose it) or `run` (stated).
    pub source: &'static str,
    /// What is behind it: `highlight`, `run shading`, `paragraph shading`, `cell shading`,
    /// `text box`, `page` or `drawing`.
    pub over: &'static str,
    /// Large text (18 pt, or 14 pt bold), held to two thirds of the threshold.
    pub large: bool,
    /// The 1-based pages it is drawn on there.
    pub pages: Vec<usize>,
}

/// What a paragraph's worst text so far is, and how it ranks (its ratio over its threshold;
/// unknown after every measured).
struct Worst {
    rank: (u8, f64),
    found: Contrast,
}

/// The text of the pages asked for drawn below `minimum`:1, one entry per paragraph at its
/// worst, lowest first (behind unknown last), in page order among equals.
#[must_use]
pub fn contrasts(facts: &Facts<'_>, minimum: f64) -> Vec<Contrast> {
    let mut owners: HashMap<(Option<String>, crate::line_text::ItemPlace), Option<Owner<'_>>> = HashMap::new();
    let mut worst: Vec<Worst> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for number in 1..=facts.page_count() {
        if !facts.shown([number]) {
            continue;
        }
        let Some(entry) = facts.entry(number - 1) else { continue };
        let read = entry.read();
        for line in read.texts.iter().chain(&read.box_texts) {
            let low: Vec<(&Ink, (u8, f64))> = line.inks.iter().filter_map(|i| Some((i, rank(i, minimum)?))).collect();
            if low.is_empty() {
                continue;
            }
            let part = line.story.as_ref().map(|(_, p)| p.clone());
            let Some(owner) = owners
                .entry((part, line.place.clone()))
                .or_insert_with_key(|(part, place)| owner(facts, part.as_deref(), place))
                .clone()
            else {
                continue;
            };
            if facts.scope().is_some_and(|s| !s.paragraphs.contains(&owner.id)) {
                continue;
            }
            for (ink, rank) in low {
                match at.get(&owner.id).and_then(|k| worst.get_mut(*k)) {
                    Some(seen) => {
                        if !seen.found.pages.contains(&number) {
                            seen.found.pages.push(number);
                        }
                        if rank < seen.rank {
                            let pages = std::mem::take(&mut seen.found.pages);
                            seen.found = found(&owner, ink, pages);
                            seen.rank = rank;
                        }
                    }
                    None => {
                        at.insert(owner.id.clone(), worst.len());
                        worst.push(Worst {
                            rank,
                            found: found(&owner, ink, vec![number]),
                        });
                    }
                }
            }
        }
    }
    worst.sort_by(|a, b| a.rank.0.cmp(&b.rank.0).then(a.rank.1.total_cmp(&b.rank.1)));
    worst.into_iter().map(|w| w.found).collect()
}

/// Where `ink` ranks below `minimum`: its ratio over its threshold (`(0, …)`), or unknown
/// behind (`(1, 0)`); `None` at or above the threshold.
fn rank(ink: &Ink, minimum: f64) -> Option<(u8, f64)> {
    match &ink.behind {
        Behind::Unknown => Some((1, 0.0)),
        Behind::Fill(_, under) => {
            let threshold = held_to(minimum, points(ink), ink.bold);
            let value = ratio(&ink.colour, under);
            (value < threshold).then_some((0, value / threshold))
        }
    }
}

fn found(owner: &Owner<'_>, ink: &Ink, pages: Vec<usize>) -> Contrast {
    let text = super::tree::stripped_text(owner.element);
    let words: Vec<&str> = text.split_whitespace().collect();
    let quoted =
        words.iter().take(WORDS).copied().collect::<Vec<_>>().join(" ") + if words.len() > WORDS { "…" } else { "" };
    let (behind, value, over) = match &ink.behind {
        Behind::Unknown => ("unknown".to_owned(), None, "drawing"),
        Behind::Fill(over, under) => (format!("#{under}"), Some(round2(ratio(&ink.colour, under))), *over),
    };
    Contrast {
        para: owner.id.clone(),
        text: quoted,
        colour: format!("#{}", ink.colour),
        behind,
        ratio: value,
        source: if ink.automatic { "automatic" } else { "run" },
        over,
        large: is_large(points(ink), ink.bold),
        pages,
    }
}

/// An ink's size, points.
fn points(ink: &Ink) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let points = ink.half_points as f64 / 2.0;
    points
}
