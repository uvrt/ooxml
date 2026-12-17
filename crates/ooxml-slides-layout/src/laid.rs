//! Owns: a deck's text bodies laid out, kept across its versions ([`LayoutMemo`], an open
//! deck's, which its session holds): each body's layout by where it is (the sheet, its layer
//! and its shape's index path), kept with everything the layout is made from -- the body as
//! the layout reads it (its text, its fields evaluated, its inherited style resolved), its
//! frame and what it is measured with ([`MeasureKey`]). A body is laid out again only where
//! one of these changed: a text edit lays out the shape it wrote, a layout's or a master's
//! edit every body it changed on the slides that show it, and every other body is read from
//! the memo, the same layout as laying it out again (the layout is a function of these alone,
//! under PowerPoint's rules).
//!
//! Must not: lay out (the caller hands the layout in), or keep anything but a body's layout.

use crate::faces::MeasureKey;
use crate::resolve::Layer;
use ooxml_derive::{CacheBudget, Memo, Weigh};
use ooxml_drawingml::drawable::{Paragraph, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{LaidLine, TextLayout};
use std::sync::{Arc, Mutex, PoisonError};

/// Where a body is laid out: the sheet's own part (a slide's, or a template view's), the layer its shape is on and the shape's
/// index path in that layer's tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BodyAt {
    sheet: String,
    layer: Layer,
    path: Vec<usize>,
}

/// A body's layout, with what it was laid out from.
#[derive(Debug)]
struct Laid {
    text: TextBody,
    frame: Transform,
    measure: Arc<MeasureKey>,
    layout: TextLayout<'static>,
}

/// A kept layout, weighed by an estimate of what it holds: its body twice (as read and as
/// laid out) and its lines.
#[derive(Debug, Clone)]
struct Kept(Arc<Laid>);

impl Weigh for Kept {
    fn weight(&self) -> usize {
        let body = |body: &TextBody| -> usize {
            body.paragraphs
                .iter()
                .map(|p| {
                    size_of::<Paragraph>()
                        + p.runs
                            .iter()
                            .map(|r| size_of::<TextRun>() + r.text.len())
                            .sum::<usize>()
                })
                .sum()
        };
        let lines: usize = self.0.layout.columns.iter().map(|c| c.lines.len()).sum();
        size_of::<Laid>() + body(&self.0.text) * 2 + lines * size_of::<LaidLine>()
    }
}

/// A deck's text bodies laid out, kept across its versions within a cache budget.
pub struct LayoutMemo(Mutex<Memo<BodyAt, Kept>>);

impl std::fmt::Debug for LayoutMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stats = self.0.lock().unwrap_or_else(PoisonError::into_inner).stats();
        f.debug_struct("LayoutMemo").field("entries", &stats.entries).finish()
    }
}

/// How a fitting keeps the bodies it lays out: the deck's memo, and what the slide's text is
/// measured with.
#[derive(Debug, Clone, Copy)]
pub struct KeptLayouts<'a> {
    /// The deck's memo.
    pub memo: &'a LayoutMemo,
    /// What the slide's measure is made from.
    pub measure: &'a Arc<MeasureKey>,
}

impl LayoutMemo {
    /// An empty memo reserving from `budget`.
    #[must_use]
    pub fn new(budget: Arc<dyn CacheBudget>) -> LayoutMemo {
        LayoutMemo(Mutex::new(Memo::new(budget)))
    }

    /// The layout of `text` in `frame` measured as `measure` says, of the body on `layer` at
    /// `path` of the sheet `sheet`: the one kept where it was laid out from the same body,
    /// frame and measure, else `lay_out`'s (laid out outside the lock, and kept).
    pub(crate) fn laid(
        &self,
        (sheet, layer, path): (&str, Layer, &[usize]),
        text: TextBody,
        frame: &Transform,
        measure: &Arc<MeasureKey>,
        lay_out: impl FnOnce(&TextBody) -> TextLayout<'static>,
    ) -> TextLayout<'static> {
        let at = BodyAt {
            sheet: sheet.to_owned(),
            layer,
            path: path.to_vec(),
        };
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&at);
        if let Some(Kept(laid)) = held {
            if laid.frame == *frame
                && (Arc::ptr_eq(&laid.measure, measure) || *laid.measure == **measure)
                && laid.text == text
            {
                return laid.layout.clone();
            }
        }
        let layout = lay_out(&text);
        let laid = Laid {
            text,
            frame: *frame,
            measure: Arc::clone(measure),
            layout: layout.clone(),
        };
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(at, Kept(Arc::new(laid)));
        layout
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::faces::{deck_measure_keyed, FaceMemo};
    use crate::fields::Clock;
    use crate::fit::{fit_slide_bodies, Fitting, TextFit};
    use crate::resolve::resolve_slide;
    use ooxml_derive::Limit;
    use ooxml_opc::{Limits, Package};
    use ooxml_slides::Deck;
    use std::cell::Cell;

    /// pptx2svg's frozen sample: slide 1 a title and a subtitle.
    const SAMPLE: &[u8] = include_bytes!("../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
    const SLIDE: &str = "ppt/slides/slide1.xml";

    fn memo() -> LayoutMemo {
        LayoutMemo::new(Arc::new(Limit::new(1 << 20)))
    }

    /// Slide 1's bodies, laid out with `kept` or each laid out again.
    fn bodies(package: &Package, faces: &FaceMemo, kept: Option<&LayoutMemo>) -> Vec<TextFit> {
        let deck = Deck::read(package.clone()).unwrap();
        let entry = &deck.slides()[0];
        let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry)
            .unwrap()
            .unwrap();
        let (measure, key) = deck_measure_keyed(&deck, faces, ooxml_fonts::testing::repo_office(), None);
        let key = Arc::new(key);
        let fitting = Fitting::new(
            &deck,
            entry,
            Clock::from_unix(0),
            &measure,
            ooxml_fonts::testing::repo_office(),
        );
        let fitting = match kept {
            Some(memo) => fitting.keeping(KeptLayouts { memo, measure: &key }),
            None => fitting,
        };
        fit_slide_bodies(&fitting, &slide)
    }

    /// A slide's bodies kept across its versions are laid out as they are laid out afresh: the
    /// version a text edit made too, its edited body laid out again.
    #[test]
    fn kept_bodies_are_the_bodies_laid_out_again() {
        let opened = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        let xml = String::from_utf8(opened.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
        let edited = xml.replace(
            "md-pptx サンプル",
            "A much longer title that wraps onto a second line or more",
        );
        assert_ne!(xml, edited);
        let edited = opened.with_bytes(SLIDE, edited.into_bytes().into());
        let (faces, memo) = (FaceMemo::default(), memo());
        for package in [&opened, &opened, &edited, &edited, &opened] {
            let fresh = bodies(package, &faces, None);
            assert_eq!(bodies(package, &faces, Some(&memo)), fresh);
            assert_eq!(fresh.len(), 2);
        }
        assert_ne!(bodies(&opened, &faces, None), bodies(&edited, &faces, None));
    }

    /// A body is laid out again only where it, its frame or its measure changed.
    #[test]
    fn a_body_is_laid_out_again_only_where_what_it_is_laid_out_from_changed() {
        let opened = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        let fresh = bodies(&opened, &FaceMemo::default(), None);
        let fit = &fresh[0];
        let text = fit.layout.body.clone().into_owned();
        // a deck with faces of its own: each memo decodes its own tables, another measure
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ooxml-oracle/frozen/pptx2svg/decks/vrt/real-basic-theme.pptx"
        );
        let faced = Package::open(Arc::from(std::fs::read(path).unwrap()), &Limits::default()).unwrap();
        let deck = Deck::read(faced).unwrap();
        let measure =
            Arc::new(deck_measure_keyed(&deck, &FaceMemo::default(), ooxml_fonts::testing::repo_office(), None).1);
        let other_measure =
            Arc::new(deck_measure_keyed(&deck, &FaceMemo::default(), ooxml_fonts::testing::repo_office(), None).1);
        assert_ne!(*measure, *other_measure);
        let memo = memo();
        let calls = Cell::new(0);
        let lay = |_: &TextBody| {
            calls.set(calls.get() + 1);
            fit.layout.clone()
        };
        let at = ("ppt/slides/slide1.xml", Layer::Slide, fit.path.as_slice());
        let moved = Transform {
            offset_x: fit.frame.offset_x + 1.0,
            ..fit.frame
        };
        let mut other_text = text.clone();
        other_text.paragraphs.pop();
        for (text, frame, measure, laid_out) in [
            (&text, &fit.frame, &measure, 1),
            (&text, &fit.frame, &measure, 1),
            (&text, &moved, &measure, 2),
            (&text, &moved, &measure, 2),
            (&other_text, &moved, &measure, 3),
            (&other_text, &moved, &other_measure, 4),
            (&other_text, &moved, &other_measure, 4),
        ] {
            assert_eq!(memo.laid(at, text.clone(), frame, measure, lay), fit.layout);
            assert_eq!(calls.get(), laid_out);
        }
    }
}
