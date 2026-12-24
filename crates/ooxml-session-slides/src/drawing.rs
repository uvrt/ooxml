//! Owns: what draws a deck's slides for `render` ([`SlideDrawing`], the session's side of
//! `ooxml_tools_slides::DeckDrawing`): each slide's SVG (`render_slide`, its pictures by
//! reference; a layout's or master's template view by `render_template`), its key in the
//! deck's store of images ([`SlideImages`]: the SVG without its `data-pptx-*` attributes, the
//! width and a digest of the pictures it names and of the deck's embedded faces it names),
//! and the PNG the deck's raster draws of it (`SlideRaster::drawn`: the host's with those
//! embedded faces ahead of its folders, [`DeckRaster`], within the document's cache budget)
//! where the store does not hold it,
//! kept with what the drawing noted of its pictures; a sheet of them tiled and drawn by the
//! same faces, kept whole (`ImageStore::sheet`).
//!
//! Must not: choose a width or what to draw (the tool does), or change the deck.

use ooxml_base::held::{Charge, DECK_FACES};
use ooxml_base::{CacheBudget, Digest, DigestKey, Digester};
use ooxml_fonts::OfficeTables;
use ooxml_raster::{rasterise, Fit, PngEncoding, RasterOptions};
use ooxml_slides::{Deck, SlideEntry, Template};
use ooxml_slides_layout::faces::{drawn_faces, FaceMemo, KeptFaces};
use ooxml_slides_render::{
    render_slide, render_template, RenderOptions, SlideFonts, SlidePictureNote, SlideRaster, SlideSvg,
};
use ooxml_tools::tiles::{Tile, Tiling};
use ooxml_tools::ImageBudget;
use ooxml_tools_shared::images::{page_key, ImageKey, ImageStore, PictureNotes};
use ooxml_tools_slides::{DeckDrawing, DrawnSlide, SlideAsk};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// What a deck keeps of its drawn slides (the shared store; its rasters are not used: a deck's
/// slides are drawn by the host's one raster).
pub(crate) type SlideImages = ImageStore<SlideRaster>;

/// What a slide's key leaves out of its SVG: the `data-pptx-*` attributes the rasteriser never
/// reads.
const DATA_ATTRIBUTES: &str = " data-pptx-";
/// What the digest of a slide's pictures is made with.
const PICTURES: DigestKey = DigestKey::new(0x6f6f_786d_6c2d_736c, 0x6964_652d_7069_6373);

/// The raster a deck's slides are drawn with: the host's with the embedded faces a drawing
/// names ([`SlideRaster::with_faces`]), kept for the last faces asked for (an edit that wrote
/// no font part, or the next slide in the same faces, draws with the same) while the
/// document's cache budget holds their bytes. Where it cannot, the raster draws that slide and
/// is not kept: the faces are decoded again for the next.
pub(crate) struct DeckRaster {
    budget: Arc<dyn CacheBudget>,
    kept: Mutex<Option<KeptRaster>>,
}

/// A deck's raster as kept: what it was made for and the bytes it reserved.
struct KeptRaster {
    faces: Digest,
    wanted: BTreeSet<String>,
    raster: Arc<SlideRaster>,
    bytes: usize,
    /// Its faces' bytes, charged while kept (`ooxml_base::held::DECK_FACES`).
    _held: Charge,
}

impl DeckRaster {
    /// Nothing kept yet; what it keeps reserved from `budget`.
    pub(crate) fn new(budget: Arc<dyn CacheBudget>) -> DeckRaster {
        DeckRaster {
            budget,
            kept: Mutex::new(None),
        }
    }

    /// The raster that draws with the families `wanted` (by family key) of the deck's faces
    /// `faces`, from the host's `raster`; `cuts` decodes those families' cuts.
    fn of(
        &self,
        raster: &Arc<SlideRaster>,
        faces: Digest,
        wanted: BTreeSet<String>,
        cuts: impl FnOnce(&BTreeSet<String>) -> Vec<Arc<[u8]>>,
    ) -> Arc<SlideRaster> {
        if wanted.is_empty() {
            return Arc::clone(raster);
        }
        if let Some(kept) = &*self.kept.lock().unwrap_or_else(PoisonError::into_inner) {
            if kept.faces == faces && kept.wanted == wanted {
                return Arc::clone(&kept.raster);
            }
        }
        // decoded outside the lock: another call's drawing is not kept waiting
        let cuts = cuts(&wanted);
        let bytes = cuts.iter().map(|c| c.len()).sum();
        let drawn = Arc::new(raster.with_faces(&cuts));
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(old) = kept.take() {
            self.budget.release(old.bytes);
        }
        if self.budget.reserve(bytes) {
            *kept = Some(KeptRaster {
                faces,
                wanted,
                raster: Arc::clone(&drawn),
                bytes,
                _held: Charge::new(&DECK_FACES, bytes),
            });
        }
        drawn
    }

    /// The bytes it holds reserved.
    #[cfg(test)]
    fn kept_bytes(&self) -> usize {
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map_or(0, |k| k.bytes)
    }
}

impl std::fmt::Debug for DeckRaster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        f.debug_struct("DeckRaster")
            .field("wanted", &kept.as_ref().map(|k| &k.wanted))
            .field("bytes", &kept.as_ref().map_or(0, |k| k.bytes))
            .finish_non_exhaustive()
    }
}

impl Drop for DeckRaster {
    fn drop(&mut self) {
        if let Some(old) = self.kept.get_mut().unwrap_or_else(PoisonError::into_inner).take() {
            self.budget.release(old.bytes);
        }
    }
}

/// What one call measures a deck's slides with, read at its first slide.
pub(crate) struct CallFonts {
    /// The measure.
    fonts: SlideFonts,
    /// Its embedded faces.
    faces: Arc<KeptFaces>,
}

/// One call's drawing of a deck's slides.
pub(crate) struct SlideDrawing<'a> {
    /// The host's raster.
    pub raster: &'a Arc<SlideRaster>,
    /// The deck's store of images.
    pub images: &'a SlideImages,
    /// The host's budgets of images, as they stand when the call starts.
    pub budgets: &'a [ImageBudget],
    /// The deck's embedded faces, kept across its versions.
    pub faces: &'a FaceMemo,
    /// The Office tables (the font bundle's).
    pub office: &'a Arc<OfficeTables>,
    /// The deck's raster, kept across its versions.
    pub drawn: &'a DeckRaster,
    /// The deck's measure and faces, read once per call at its first slide.
    pub fonts: OnceLock<CallFonts>,
}

impl SlideDrawing<'_> {
    fn call_fonts(&self, deck: &Deck) -> &CallFonts {
        self.fonts.get_or_init(|| {
            let faces = self.faces.kept(deck);
            CallFonts {
                fonts: SlideFonts::of_faces(&self.faces.resolver(deck, self.office), self.office),
                faces,
            }
        })
    }
}

impl DeckDrawing for SlideDrawing<'_> {
    fn budgets(&self) -> &[ImageBudget] {
        self.budgets
    }

    fn slide(&self, deck: &Deck, entry: &SlideEntry, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let fonts = self.call_fonts(deck);
        let svg = render_slide(deck, entry, &fonts.fonts, &options(ask)).map_err(|e| e.to_string())?;
        self.kept(deck, fonts, svg.ok_or("its part reads as nothing")?, ask)
    }

    fn template(&self, deck: &Deck, template: &Template, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let fonts = self.call_fonts(deck);
        let svg = render_template(deck, template, &fonts.fonts, &options(ask)).map_err(|e| e.to_string())?;
        self.kept(deck, fonts, svg.ok_or("its part reads as nothing")?, ask)
    }

    fn sheet(&self, key: ImageKey, tiles: &[Tile<'_>], tiling: &Tiling) -> Result<(Arc<[u8]>, bool), String> {
        // the tiles at their own pixels, the labels in the bundle's faces
        let draw = |svg: &str| {
            rasterise(svg, self.raster.fonts(), &RasterOptions::default())
                .and_then(|raster| raster.png_as(PngEncoding::Fast))
                .map_err(|e| e.to_string())
        };
        self.images
            .sheet(key, (tiles, tiling), ooxml_base::base64::encode_into, draw)
    }
}

/// How a view is drawn for `ask`: its width, language and locale, its pictures by reference.
fn options(ask: &SlideAsk<'_>) -> RenderOptions {
    RenderOptions {
        width: Some(f64::from(ask.width)),
        language: Some(ask.language.to_owned()),
        numbers: ask.numbers.clone(),
        pictures_by_reference: true,
        ..RenderOptions::at(ask.clock)
    }
}

impl SlideDrawing<'_> {
    /// The PNG of `svg`, a view of `deck` drawn as `ask` says: the store's where it holds the
    /// same drawing (its SVG content, width, pictures and the deck's embedded faces), else
    /// drawn by the deck's raster and kept.
    fn kept(&self, deck: &Deck, fonts: &CallFonts, svg: SlideSvg, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let wanted = fonts.faces.wanted(&svg.families);
        let mut pictures = Digester::new(PICTURES);
        for (mime, bytes) in &svg.pictures.pictures {
            pictures.update(mime.as_bytes());
            pictures.update(&bytes.len().to_le_bytes());
            pictures.update(bytes);
        }
        // a drawing that names no embedded face keys as before
        if !wanted.is_empty() {
            pictures.update(&fonts.faces.digest.0);
        }
        let key = page_key(&svg.svg, DATA_ATTRIBUTES, i64::from(ask.width), pictures.finish());
        if let Some((png, notes)) = self.images.get_noted(&key) {
            return Ok(DrawnSlide {
                png,
                cached: true,
                notes,
                key,
            });
        }
        let raster = self
            .drawn
            .of(self.raster, fonts.faces.digest, wanted, |w| drawn_faces(deck, w));
        let drawn = raster
            .drawn(&svg, deck.package(), Fit::Width(ask.width))
            .map_err(|e| e.to_string())?;
        let png: Arc<[u8]> = Arc::from(drawn.png);
        let notes: PictureNotes = drawn.notes.iter().map(said).collect();
        self.images.put_noted(key, Arc::clone(&png), Arc::clone(&notes));
        Ok(DrawnSlide {
            png,
            cached: false,
            notes,
            key,
        })
    }
}

/// A picture's note as the reply says it: its code (`picture-reduced`, `picture-refused`) and
/// its media parts (or "a picture") with what happened, as Word's pages say theirs.
fn said(note: &SlidePictureNote) -> (String, String) {
    let code = match note.note.outcome {
        ooxml_raster::Outcome::Reduced { .. } => "picture-reduced",
        ooxml_raster::Outcome::Refused(_) => "picture-refused",
    };
    let named = if note.parts.is_empty() {
        "a picture".to_owned()
    } else {
        note.parts.join(", ")
    };
    (code.to_owned(), format!("{named}: {}", note.note.message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A budget of `limit` bytes.
    struct Capped {
        limit: usize,
        used: AtomicUsize,
    }

    impl CacheBudget for Capped {
        fn reserve(&self, bytes: usize) -> bool {
            let now = self.used.load(Ordering::Acquire);
            let fits = now + bytes <= self.limit;
            if fits {
                self.used.store(now + bytes, Ordering::Release);
            }
            fits
        }

        fn release(&self, bytes: usize) {
            self.used.fetch_sub(bytes, Ordering::AcqRel);
        }

        fn used(&self) -> usize {
            self.used.load(Ordering::Acquire)
        }
    }

    fn bundle() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files")
    }

    #[test]
    fn a_deck_raster_is_kept_only_within_the_budget() {
        let host = Arc::new(SlideRaster::folders(&[bundle()], false));
        let cut: Arc<[u8]> = Arc::from(std::fs::read(bundle().join("Lato-Regular.ttf")).unwrap());
        let wanted = BTreeSet::from(["lato".to_owned()]);
        let decoded = Cell::new(0);
        let cuts = |_: &BTreeSet<String>| {
            decoded.set(decoded.get() + 1);
            vec![Arc::clone(&cut)]
        };
        for (limit, keeps) in [(cut.len() - 1, false), (cut.len(), true)] {
            decoded.set(0);
            let budget = Arc::new(Capped {
                limit,
                used: AtomicUsize::new(0),
            });
            let deck = DeckRaster::new(Arc::clone(&budget) as Arc<dyn CacheBudget>);
            let first = deck.of(&host, Digest::default(), wanted.clone(), cuts);
            assert_eq!(first.fonts().len(), host.fonts().len() + 1, "the deck's face drawn");
            let second = deck.of(&host, Digest::default(), wanted.clone(), cuts);
            assert_eq!(Arc::ptr_eq(&first, &second), keeps, "limit {limit}");
            let held = if keeps { cut.len() } else { 0 };
            assert_eq!((deck.kept_bytes(), budget.used()), (held, held), "limit {limit}");
            assert_eq!(decoded.get(), if keeps { 1 } else { 2 }, "limit {limit}");
            // a drawing naming none of its faces draws with the host's
            assert!(Arc::ptr_eq(
                &deck.of(&host, Digest::default(), BTreeSet::new(), cuts),
                &host
            ));
            drop(deck);
            assert_eq!(budget.used(), 0, "given back");
        }
    }
}
