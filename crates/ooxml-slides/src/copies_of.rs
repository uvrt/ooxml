//! Owns: which slides are copies of a sample slide (pptx-agent 0.1.27's `find_copies`), from
//! what a copy keeps of its sample. Measured by 0.1 (PowerPoint 16 for Mac, a slide copied
//! and pasted, 2026-11-04, made-up deck): every shape's `cNvPr` id and name and the id
//! stamp are kept, every `a16:creationId` is renewed; a duplicate or an import here keeps
//! them all.
//!
//! So a shape *answers* a sample's shape ([`telling`]) when both carry the same GUID-based
//! local id (a creation id, or a stamp made from one) or, outside placeholders, the same
//! kind, `cNvPr` id and name -- with the same place, or the same preset and size, too when
//! the name is a default one ([`default_name`]: `Rectangle 3` for id 4), which any slide
//! built in the same order gets. A placeholder's id and name are what every slide of its
//! layout gets, so they say nothing. A slide is a copy when it is on the sample's layout
//! and at least half of the sample's telling shapes, at least one, answer on it
//! ([`find_copies`]); slides that come near are listed with why ([`NearWhy`]).
//!
//! Must not: read a deck (the caller hands each slide's top-level shapes,
//! `crate::matching::SlideShape`, and whether it is on the sample's layout) or word a reply.

use crate::matching::{Frame, SlideShape};
use std::collections::HashSet;

/// What identifies a shape as the copy of another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Telling {
    /// Its GUID-based local id, without a group member's suffix.
    Guid(String),
    /// A default name: its kind, `cNvPr` id and name, and its frame.
    Placed(&'static str, String, Option<String>, Option<Frame>),
    /// A default name: its kind, `cNvPr` id and name, preset and size.
    Sized(&'static str, String, Option<String>, Option<String>, i64, i64),
    /// Its kind, `cNvPr` id and name.
    Id(&'static str, String, Option<String>),
}

/// Whether `name` is the kind PowerPoint (and pptx-agent) gives a new shape: words and the
/// shape's `cNvPr` id less one (`Rectangle 3` for id 4, in any interface language).
#[must_use]
pub fn default_name(name: Option<&str>, raw_id: Option<&str>) -> bool {
    let (Some(name), Some(raw)) = (name.filter(|n| !n.is_empty()), raw_id.filter(|r| !r.is_empty())) else {
        return false;
    };
    let Some((head, number)) = name.rsplit_once(' ') else {
        return false;
    };
    let whole = |text: &str| -> Option<u128> {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    };
    match (whole(raw), whole(number)) {
        (Some(id), Some(number)) => !head.is_empty() && number.checked_add(1) == Some(id),
        _ => false,
    }
}

/// What identifies `shape` as the copy of another (the module's rule); `loose`, without the
/// frame: which shape of a copy came from which of the sample, whatever the copy did to it
/// since.
#[must_use]
pub fn telling(shape: &SlideShape, loose: bool) -> Vec<Telling> {
    let mut keys = Vec::new();
    if let Some(local) = shape.local.as_deref().filter(|l| l.starts_with('c') && l.contains('-')) {
        keys.push(Telling::Guid(local.split('#').next().unwrap_or(local).to_owned()));
    }
    if shape.placeholder.is_some() {
        return keys;
    }
    let Some(raw) = shape.cnv_id.clone().filter(|r| !r.is_empty()) else {
        return keys;
    };
    let name = shape.name.clone();
    if default_name(name.as_deref(), Some(&raw)) && !loose {
        keys.push(Telling::Placed(shape.kind, raw.clone(), name.clone(), shape.bounds));
        if let Some((_, _, width, height)) = shape.bounds {
            keys.push(Telling::Sized(
                shape.kind,
                raw,
                name,
                shape.preset.clone(),
                width,
                height,
            ));
        }
    } else {
        keys.push(Telling::Id(shape.kind, raw, name));
    }
    keys
}

/// Every telling key of a slide's shapes.
#[must_use]
pub fn identities(shapes: &[SlideShape], loose: bool) -> HashSet<Telling> {
    shapes.iter().flat_map(|s| telling(s, loose)).collect()
}

/// A slide that may be a copy: its id, whether it is on the sample's layout (the same one,
/// or one of the same name when the sample is in another deck), and its top-level shapes.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    /// Its `sldId`.
    pub slide: u32,
    /// Whether it is on the sample's layout.
    pub same_layout: bool,
    /// Its top-level shapes, back to front.
    pub shapes: &'a [SlideShape],
}

/// A slide whose shapes answered: how many of the sample's telling shapes, of how many.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    /// Its `sldId`.
    pub slide: u32,
    /// The sample's telling shapes that answer on it.
    pub answered: usize,
    /// The sample's telling shapes.
    pub of: usize,
}

/// Why a slide came near but is not a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NearWhy {
    /// It is on another layout.
    OtherLayout,
    /// Fewer than half of the sample's telling shapes answer on it.
    FewerThanHalf,
    /// None answers, but so many have the sample's default names and ids (none in its
    /// places or sizes).
    DefaultNames(usize),
}

/// A slide near being a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Near {
    /// The slide and its answering shapes.
    pub slide: Answered,
    /// Why it is not a copy.
    pub why: NearWhy,
}

/// The copies found, and the slides that came near, in slide order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The copies.
    pub copies: Vec<Answered>,
    /// The slides near.
    pub near: Vec<Near>,
}

/// The sample holds only placeholders, which every slide of its layout has too: nothing
/// tells its copies from the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NothingTells;

/// The copies of the sample, whose top-level shapes are `sample`, among `slides` (the
/// sample left out by the caller), by the module's rule.
///
/// # Errors
/// [`NothingTells`] for a sample without a telling shape.
pub fn find_copies<'a>(
    sample: &[SlideShape],
    slides: impl IntoIterator<Item = Candidate<'a>>,
) -> Result<Found, NothingTells> {
    let wanted: Vec<Vec<Telling>> = sample
        .iter()
        .map(|s| telling(s, false))
        .filter(|k| !k.is_empty())
        .collect();
    if wanted.is_empty() {
        return Err(NothingTells);
    }
    let loosely: Vec<Vec<Telling>> = sample
        .iter()
        .map(|s| telling(s, true))
        .filter(|k| !k.is_empty())
        .collect();
    let of = wanted.len();
    let mut found = Found::default();
    for candidate in slides {
        let have = identities(candidate.shapes, false);
        let answered = wanted
            .iter()
            .filter(|keys| keys.iter().any(|k| have.contains(k)))
            .count();
        let slide = Answered {
            slide: candidate.slide,
            answered,
            of,
        };
        if answered == 0 {
            let loose = identities(candidate.shapes, true);
            let named = loosely
                .iter()
                .filter(|keys| keys.iter().any(|k| loose.contains(k)))
                .count();
            if named > 0 {
                found.near.push(Near {
                    slide,
                    why: NearWhy::DefaultNames(named),
                });
            }
        } else if !candidate.same_layout {
            found.near.push(Near {
                slide,
                why: NearWhy::OtherLayout,
            });
        } else if 2 * answered >= of {
            found.copies.push(slide);
        } else {
            found.near.push(Near {
                slide,
                why: NearWhy::FewerThanHalf,
            });
        }
    }
    Ok(found)
}
