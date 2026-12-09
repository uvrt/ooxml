//! Owns: what draws a deck's slides for `render` ([`SlideDrawing`], the session's side of
//! `ooxml_tools_slides::DeckDrawing`): each slide's SVG (`render_slide`, its pictures by
//! reference; a layout's or master's template view by `render_template`), its key in the
//! deck's store of images ([`SlideImages`]: the SVG without its `data-pptx-*` attributes, the
//! width and a digest of the pictures it names and of the deck's embedded faces), and the PNG
//! the deck's raster draws of it (`SlideRaster::drawn`: the host's with the deck's embedded
//! faces ahead of its folders, [`DeckRaster`]) where the store does not hold it,
//! kept with what the drawing noted of its pictures; a sheet of them tiled and drawn by the
//! same faces, kept whole (`ImageStore::sheet`).
//!
//! Must not: choose a width or what to draw (the tool does), or change the deck.

use ooxml_base::{Digest, DigestKey, Digester};
use ooxml_raster::{rasterise, Fit, PngEncoding, RasterOptions};
use ooxml_slides::{Deck, SlideEntry, Template};
use ooxml_slides_layout::faces::{FaceMemo, KeptFaces};
use ooxml_slides_render::{
    render_slide, render_template, RenderOptions, SlideFonts, SlidePictureNote, SlideRaster, SlideSvg,
};
use ooxml_tools::tiles::{Tile, Tiling};
use ooxml_tools::ImageBudget;
use ooxml_tools_shared::images::{page_key, ImageKey, ImageStore, PictureNotes};
use ooxml_tools_slides::{DeckDrawing, DrawnSlide, SlideAsk};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// What a deck keeps of its drawn slides (the shared store; its rasters are not used: a deck's
/// slides are drawn by the host's one raster).
pub(crate) type SlideImages = ImageStore<SlideRaster>;

/// What a slide's key leaves out of its SVG: the `data-pptx-*` attributes the rasteriser never
/// reads.
const DATA_ATTRIBUTES: &str = " data-pptx-";
/// What the digest of a slide's pictures is made with.
const PICTURES: DigestKey = DigestKey::new(0x6f6f_786d_6c2d_736c, 0x6964_652d_7069_6373);

/// The raster a deck's slides are drawn with: the host's with the deck's embedded faces
/// ([`SlideRaster::with_faces`]), kept for the faces of the last version drawn (an edit that
/// wrote no font part draws with the same), its cuts shared with the deck's [`FaceMemo`].
#[derive(Debug, Default)]
pub(crate) struct DeckRaster(Mutex<Option<(Digest, Arc<SlideRaster>)>>);

impl DeckRaster {
    /// The raster `faces` draw with, from the host's `raster`.
    fn of(&self, raster: &Arc<SlideRaster>, faces: &KeptFaces) -> Arc<SlideRaster> {
        if faces.drawn.is_empty() {
            return Arc::clone(raster);
        }
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match &*kept {
            Some((digest, drawn)) if *digest == faces.digest => Arc::clone(drawn),
            _ => {
                let drawn = Arc::new(raster.with_faces(&faces.drawn));
                *kept = Some((faces.digest, Arc::clone(&drawn)));
                drawn
            }
        }
    }
}

/// What one call draws a deck's slides with, read at its first slide.
pub(crate) struct DeckFonts {
    /// The measure.
    fonts: SlideFonts,
    /// The raster.
    raster: Arc<SlideRaster>,
    /// The digest of its embedded faces (`None`: it draws with none).
    faces: Option<Digest>,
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
    /// The deck's raster, kept across its versions.
    pub drawn: &'a DeckRaster,
    /// The deck's faces and raster, read once per call at its first slide.
    pub fonts: OnceLock<DeckFonts>,
}

impl SlideDrawing<'_> {
    fn deck_fonts(&self, deck: &Deck) -> &DeckFonts {
        self.fonts.get_or_init(|| {
            let faces = self.faces.kept(deck);
            DeckFonts {
                fonts: SlideFonts::of_tables(faces.tables.clone()),
                raster: self.drawn.of(self.raster, &faces),
                faces: (!faces.drawn.is_empty()).then_some(faces.digest),
            }
        })
    }
}

impl DeckDrawing for SlideDrawing<'_> {
    fn budgets(&self) -> &[ImageBudget] {
        self.budgets
    }

    fn slide(&self, deck: &Deck, entry: &SlideEntry, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let fonts = self.deck_fonts(deck);
        let svg = render_slide(deck, entry, &fonts.fonts, &options(ask)).map_err(|e| e.to_string())?;
        self.kept(deck, fonts, svg.ok_or("its part reads as nothing")?, ask)
    }

    fn template(&self, deck: &Deck, template: &Template, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let fonts = self.deck_fonts(deck);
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
            .sheet(key, (tiles, tiling), ooxml_scene::base64::encode_into, draw)
    }
}

/// How a view is drawn for `ask`: its width and language, its pictures by reference.
fn options(ask: &SlideAsk<'_>) -> RenderOptions {
    RenderOptions {
        width: Some(f64::from(ask.width)),
        language: Some(ask.language.to_owned()),
        pictures_by_reference: true,
        ..RenderOptions::at(ask.clock)
    }
}

impl SlideDrawing<'_> {
    /// The PNG of `svg`, a view of `deck` drawn as `ask` says: the store's where it holds the
    /// same drawing (its SVG content, width, pictures and the deck's embedded faces), else
    /// drawn by the deck's raster and kept.
    fn kept(&self, deck: &Deck, fonts: &DeckFonts, svg: SlideSvg, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let DeckFonts { raster, faces, .. } = fonts;
        let mut pictures = Digester::new(PICTURES);
        for (mime, bytes) in &svg.pictures.pictures {
            pictures.update(mime.as_bytes());
            pictures.update(&bytes.len().to_le_bytes());
            pictures.update(bytes);
        }
        // a deck with no embedded face keys as before
        if let Some(faces) = faces {
            pictures.update(&faces.0);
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
