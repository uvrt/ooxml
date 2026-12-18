//! Owns: drawing documents that open with the same members -- a deck's slides, which open
//! with their background picture and their master's and layout's shapes -- without drawing
//! those members again for each ([`Backdrops`]). resvg paints the root's members in order
//! onto one pixmap, so a document drawn onto the pixmap its leading members alone were drawn
//! on, without those members, is the same pixels as the document drawn whole. The pixmap a
//! run of leading members makes is kept by the members' markup (with every resource they
//! name, by id, as the document defines it), the document's root and the options' size and
//! background, for the few last asked for. The run kept is the one this document shares
//! with the one drawn before it (a document that shares none is drawn whole), drawn on from
//! the longest run already kept.
//!
//! Must not: keep a member that defines an id, or names a resource that is not in the
//! document's `defs` (a member drawn alone must draw as it does in the document, and the
//! rest without it), or change the SVG handed out.

use crate::budget::{Charges, Ledger};
use crate::fonts::FontSet;
use crate::pictures::Held;
use crate::raster::{canvas, draw, parse, prepared, rasterise_held, Fit, Raster, RasterOptions, Rgba};
use crate::RasterError;
use ooxml_base::held::{Charge, DECK_BACKDROPS};
use resvg::tiny_skia::Pixmap;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};
use usvg::roxmltree;

/// The backdrops kept at most (a slide's pixmap is a few megabytes).
const KEPT: usize = 4;

/// What a backdrop is drawn from and at: its members' signatures, in order.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    root: String,
    members: Vec<String>,
    fit: Fit,
    background: Option<Rgba>,
}

#[derive(Debug, Default)]
struct State {
    kept: Vec<(Key, Arc<Kept>)>,
    /// The signatures of the leading members the last document drawn could share.
    last: Vec<String>,
}

/// A run of leading members drawn: its pixmap, and the charges its pictures made against the
/// drawing's decode budgets ([`crate::budget`]), which the rest of a document drawn on it goes on
/// from (the notes and pixels a document drawn whole would have charged by then).
#[derive(Debug)]
struct Kept {
    pixmap: Pixmap,
    charges: Charges,
    /// Its pixels, charged while it lives (`ooxml_base::held::DECK_BACKDROPS`).
    _held: Charge,
}

/// The pixmaps a run of documents' shared leading members were drawn on, the last few kept
/// (`Send + Sync`).
#[derive(Debug, Default)]
pub struct Backdrops {
    state: Mutex<State>,
}

/// A document cut into its root's start tag, its `defs` blocks and its members.
struct Parts<'s> {
    svg: &'s str,
    /// Everything up to the root's start tag's end.
    root: &'s str,
    /// The root's `defs` children, in order.
    defs: Vec<Range<usize>>,
    /// The root's other element children, in order.
    members: Vec<Range<usize>>,
    /// Each member's markup with every resource it names, as long as it may be kept.
    signatures: Vec<String>,
}

/// The ids `text` names (`url(#id)`, `href="#id"`, `href='#id'`).
fn named(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for (open, close) in [("url(#", ')'), ("href=\"#", '"'), ("href='#", '\'')] {
        let mut rest = text;
        while let Some(at) = rest.find(open) {
            rest = rest.get(at + open.len()..).unwrap_or_default();
            if let Some(name) = rest.find(close).and_then(|end| rest.get(..end)) {
                out.push(name);
            }
        }
    }
    out
}

/// `svg` cut into its parts; `None` where it cannot be read.
fn parts(svg: &str) -> Option<Parts<'_>> {
    let document = roxmltree::Document::parse_with_options(
        svg,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..roxmltree::ParsingOptions::default()
        },
    )
    .ok()?;
    let root = document.root_element();
    let root_end = root.first_child().map_or(root.range().end, |c| c.range().start);
    let mut defs = Vec::new();
    let mut members = Vec::new();
    for child in root.children().filter(roxmltree::Node::is_element) {
        if child.tag_name().name() == "defs" {
            defs.push(child.range());
        } else {
            members.push(child);
        }
    }
    // every resource a `defs` block holds, by id
    let resources: BTreeMap<&str, &str> = root
        .children()
        .filter(|c| c.tag_name().name() == "defs")
        .flat_map(|d| d.descendants().skip(1))
        .filter_map(|n| Some((n.attribute("id")?, svg.get(n.range())?)))
        .collect();
    let mut signatures = Vec::new();
    for member in &members {
        // a member that defines what another may name, or styles others, is drawn with them
        if member.tag_name().name() == "style" || member.descendants().any(|n| n.attribute("id").is_some()) {
            break;
        }
        let Some(text) = svg.get(member.range()) else { break };
        // the resources it names, and the ones they name in turn
        let mut found: BTreeSet<&str> = BTreeSet::new();
        let mut open: Vec<&str> = named(text);
        let mut whole = true;
        while let Some(id) = open.pop() {
            if !found.insert(id) {
                continue;
            }
            match resources.get(id) {
                Some(resource) => open.extend(named(resource)),
                None => whole = false,
            }
        }
        if !whole {
            break;
        }
        let mut signature = text.to_owned();
        for id in found {
            signature.push('\n');
            signature.push_str(id);
            signature.push('=');
            signature.push_str(resources.get(id).copied().unwrap_or_default());
        }
        signatures.push(signature);
    }
    Some(Parts {
        svg,
        root: svg.get(..root_end)?,
        defs,
        members: members.iter().map(roxmltree::Node::range).collect(),
        signatures,
    })
}

impl Parts<'_> {
    /// The document with only its members `members` (its root and every `defs` kept).
    fn only(&self, members: Range<usize>) -> String {
        let mut out = String::from(self.root);
        let ranges = self.defs.iter().chain(self.members.get(members).unwrap_or_default());
        for range in ranges {
            out.push_str(self.svg.get(range.clone()).unwrap_or_default());
        }
        out.push_str("</svg>");
        out
    }

    /// The document without its first `count` members.
    fn without(&self, count: usize) -> String {
        let mut out = String::with_capacity(self.svg.len());
        let mut at = 0;
        for range in self.members.iter().take(count) {
            out.push_str(self.svg.get(at..range.start).unwrap_or_default());
            at = range.end;
        }
        out.push_str(self.svg.get(at..).unwrap_or_default());
        out
    }
}

impl Backdrops {
    /// `svg` drawn as [`crate::rasterise`] draws it, its leading members' pixmap kept or taken
    /// from what is kept.
    ///
    /// # Errors
    /// As [`crate::rasterise`].
    pub fn rasterise(&self, svg: &str, fonts: &FontSet, options: &RasterOptions) -> Result<Raster, RasterError> {
        self.rasterise_inner(svg, None, fonts, options)
    }

    /// [`Backdrops::rasterise`] for a document naming its pictures by held id: `held`'s
    /// (the ids name the same picture in every drawing, so a member's markup is its
    /// pictures' signature too), halved first where `options` ask for that
    /// ([`crate::PictureScaling::Halved`]; a level's name is its signature too).
    ///
    /// # Errors
    /// As [`crate::rasterise`].
    pub fn rasterise_held(&self, held: &Held, fonts: &FontSet, options: &RasterOptions) -> Result<Raster, RasterError> {
        let held = prepared(held, options);
        self.rasterise_inner(&held.svg, Some(&held), fonts, options)
    }

    fn rasterise_inner(
        &self,
        svg: &str,
        pictures: Option<&Held>,
        fonts: &FontSet,
        options: &RasterOptions,
    ) -> Result<Raster, RasterError> {
        let Some(parts) = parts(svg).filter(|p| !p.signatures.is_empty()) else {
            return rasterise_held(svg, pictures, fonts, options);
        };
        let key = |count: usize| Key {
            root: parts.root.to_owned(),
            members: parts.signatures.get(..count).unwrap_or_default().to_vec(),
            fit: options.fit,
            background: options.background,
        };
        let (held, shared) = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let held = state
                .kept
                .iter()
                .filter(|(k, _)| {
                    k.root == parts.root
                        && k.fit == options.fit
                        && k.background == options.background
                        && parts.signatures.starts_with(&k.members)
                })
                .max_by_key(|(k, _)| k.members.len())
                .map(|(k, p)| (k.members.len(), Arc::clone(p)));
            let shared = state
                .last
                .iter()
                .zip(&parts.signatures)
                .take_while(|(a, b)| a == b)
                .count();
            state.last = parts.signatures.clone();
            (held, shared)
        };
        let from = held.as_ref().map_or(0, |(count, _)| *count);
        let count = shared.max(from).min(parts.signatures.len());
        if count == 0 {
            // nothing shared yet: drawn whole, its members kept in mind for the next
            return rasterise_held(svg, pictures, fonts, options);
        }
        let backdrop = if count > from {
            // its pictures charged after those of the backdrop it is drawn on, as drawn whole
            let ledger = Ledger::from(held.as_ref().map(|(_, kept)| kept.charges.clone()).unwrap_or_default());
            let tree = parse(&parts.only(from..count), pictures, &ledger, fonts, options)?;
            let mut pixmap = match &held {
                Some((_, kept)) => kept.pixmap.clone(),
                None => canvas(&tree, options)?,
            };
            draw(&tree, options, &mut pixmap);
            let held = Charge::new(&DECK_BACKDROPS, pixmap.data().len());
            self.keep(
                key(count),
                Kept {
                    pixmap,
                    charges: ledger.charges(),
                    _held: held,
                },
            )
        } else {
            held.map(|(_, kept)| kept).ok_or(RasterError::Size("no backdrop"))?
        };
        let ledger = Ledger::from(backdrop.charges.clone());
        let tree = parse(&parts.without(count), pictures, &ledger, fonts, options)?;
        let size = options.fit.size(tree.size().to_int_size());
        if size.map(|s| (s.width(), s.height())) != Some((backdrop.pixmap.width(), backdrop.pixmap.height())) {
            return rasterise_held(svg, pictures, fonts, options);
        }
        let mut pixmap = backdrop.pixmap.clone();
        draw(&tree, options, &mut pixmap);
        Ok(Raster::of(pixmap, ledger.charges()))
    }

    fn keep(&self, key: Key, kept: Kept) -> Arc<Kept> {
        let pixmap = Arc::new(kept);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.kept.len() >= KEPT {
            state.kept.remove(0);
        }
        state.kept.push((key, Arc::clone(&pixmap)));
        pixmap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4 x 4 red PNG, made with tiny-skia.
    fn red_png() -> String {
        let mut pixmap = Pixmap::new(4, 4).unwrap_or_else(|| panic!("a pixmap"));
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(200, 30, 30, 255));
        let png = pixmap.encode_png().unwrap_or_else(|e| panic!("{e}"));
        ooxml_base::base64::encode(&png)
    }

    /// A slide: a background picture, a shadowed shape (a filter and a gradient from `defs`)
    /// and its own member.
    fn slide(own: &str) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"30\" height=\"20\">\
             <defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#00f\"/></linearGradient>\
             <filter id=\"s\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\">\
             <feGaussianBlur in=\"SourceAlpha\" stdDeviation=\"1.5\"/></filter></defs>\
             <image href=\"data:image/png;base64,{}\" width=\"30\" height=\"20\" preserveAspectRatio=\"none\"/>\
             <g filter=\"url(#s)\"><rect x=\"2\" y=\"2\" width=\"12\" height=\"9\" fill=\"url(#g)\"/></g>\
             {own}</svg>",
            red_png()
        )
    }

    fn drawn(backdrops: &Backdrops, svg: &str, options: &RasterOptions) -> Vec<u8> {
        backdrops
            .rasterise(svg, &FontSet::empty(), options)
            .unwrap_or_else(|e| panic!("{e}"))
            .premultiplied()
            .to_vec()
    }

    fn whole(svg: &str, options: &RasterOptions) -> Vec<u8> {
        crate::rasterise(svg, &FontSet::empty(), options)
            .unwrap_or_else(|e| panic!("{e}"))
            .premultiplied()
            .to_vec()
    }

    fn kept(backdrops: &Backdrops) -> Vec<usize> {
        let state = backdrops.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.kept.iter().map(|(k, _)| k.members.len()).collect()
    }

    /// Slides drawn over the members they share are the same pixels as drawn whole: the first
    /// is drawn whole, the second keeps the picture and the shadowed shape it shares with the
    /// first, the third is drawn over those; one that shares the picture alone keeps that
    /// apart, and the next is drawn on from it.
    #[test]
    fn slides_over_their_shared_members_are_drawn_whole() {
        let options = RasterOptions {
            fit: Fit::Width(45),
            ..RasterOptions::default()
        };
        let backdrops = Backdrops::default();
        let slides = [
            slide("<rect x=\"15\" y=\"8\" width=\"6\" height=\"6\" fill=\"#0f0\" opacity=\"0.5\"/>"),
            slide("<circle cx=\"20\" cy=\"10\" r=\"5\" fill=\"url(#g)\"/>"),
            slide("<rect x=\"1\" y=\"12\" width=\"20\" height=\"4\" fill=\"#fff\" filter=\"url(#s)\"/>"),
        ];
        for svg in &slides {
            assert_eq!(drawn(&backdrops, svg, &options), whole(svg, &options));
        }
        assert_eq!(kept(&backdrops), vec![2]);
        let apart = slides[0].replace("<g filter", "<g opacity=\"0.5\" filter");
        for svg in [&apart, &slides[1]] {
            assert_eq!(drawn(&backdrops, svg, &options), whole(svg, &options));
        }
        assert_eq!(kept(&backdrops), vec![2, 1]);
    }

    /// A member that defines an id, styles the others or names what `defs` does not hold ends
    /// the run that may be kept.
    #[test]
    fn a_member_drawn_with_the_others_ends_the_run() {
        let own = "<rect width=\"3\" height=\"3\"/>";
        let defines = slide(own).replace("<g filter", "<g id=\"named\" filter");
        assert_eq!(parts(&defines).map(|p| p.signatures.len()), Some(1));
        let elsewhere = slide(own).replace("url(#s)", "url(#t)");
        assert_eq!(parts(&elsewhere).map(|p| p.signatures.len()), Some(1));
        let styled = slide(own).replace("<image ", "<style>rect{fill:red}</style><image ");
        assert_eq!(parts(&styled).map(|p| p.signatures.len()), Some(0));
        assert_eq!(parts(&slide(own)).map(|p| p.signatures.len()), Some(3));
    }
}
