//! Owns: the pictures a slide's drawables carry, loaded from the package, as pptx2svg 0.3.10's
//! `resolve/view.py` loads them (`_load_media_bytes`, `_preferring_vector`,
//! `_metafile_preview`):
//! - a picture's or a picture fill's media: the part its relationship names, its media type
//!   the package's content type, else its extension's, else `image/png`; the SVG original
//!   (`asvg:svgBlip`) where it reads back as `image/svg+xml`, else the blip;
//! - a metafile (EMF, WMF) made drawable: its records drawn as SVG where they draw anything
//!   (Windows PowerPoint plays the records and never looks at a preview, the
//!   `emf-follow-windows` rule), else the bitmap preview it carries; a PDF preview is not
//!   drawn (no PDF rasteriser, as 0.3.10 without pypdfium2), and a metafile with nothing
//!   drawable is `None` (the caller's grey box);
//! - a picture bullet's image (`a:buBlip`), which `ooxml_slides_layout::Fitting::drawable`
//!   leaves as its media type with no data, read in the part that states it, else the
//!   layer's.
//!
//! Must not: decide whether a picture bullet is drawable (the fitting does), resolve a colour,
//! or draw a picture (the painter does).

use ooxml_drawingml::drawable::{Bullet, TextBody};
use ooxml_fonts::OfficeTables;
use ooxml_opc::ContentTypes;
use ooxml_slides::Deck;
use ooxml_slides_layout::text::ResolvedBody;
use std::sync::Arc;

/// The media type of a part with no content type, by extension (0.3.10's
/// `MIME_BY_EXTENSION`); any other is `image/png`.
const BY_EXTENSION: [(&str, &str); 11] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("tiff", "image/tiff"),
    ("tif", "image/tiff"),
    ("svg", "image/svg+xml"),
    ("webp", "image/webp"),
    ("emf", "image/emf"),
    ("wmf", "image/wmf"),
];

/// The media types a picture fill is drawn in (0.3.10's `SUPPORTED_IMAGE_MIME_TYPES`).
const SUPPORTED: [&str; 8] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/bmp",
    "image/tiff",
    "image/svg+xml",
    "image/webp",
    "image/x-icon",
];

/// A metafile's media types.
const METAFILES: [&str; 4] = ["image/emf", "image/wmf", "image/x-emf", "image/x-wmf"];

/// Whether `mime` is drawn as a picture fill or an object's preview.
#[must_use]
pub fn supported(mime: &str) -> bool {
    SUPPORTED.contains(&mime)
}

/// A picture read from the package.
#[derive(Debug, Clone)]
pub struct Media {
    /// Its bytes.
    pub data: Arc<[u8]>,
    /// Its media type.
    pub mime: String,
}

impl Media {
    /// Whether it is a metafile.
    #[must_use]
    pub fn is_metafile(&self) -> bool {
        METAFILES.contains(&self.mime.as_str())
    }

    /// A metafile made drawable (the module's notes; its text measured with `office`), `None`
    /// where nothing is; any other picture as it is.
    #[must_use]
    pub fn drawable(self, office: &Arc<OfficeTables>) -> Option<Media> {
        if !self.is_metafile() {
            return Some(self);
        }
        let drawing =
            ooxml_metafile::draw(&self.data, &ooxml_metafile::Options::new(Arc::clone(office))).filter(|d| d.drawn > 0);
        if let Some(drawing) = drawing {
            return Some(Media {
                data: Arc::from(drawing.svg()),
                mime: "image/svg+xml".into(),
            });
        }
        ooxml_metafile::preview::preview(&self.data)
            .filter(|p| p.mime != "application/pdf")
            .map(|p| Media {
                data: Arc::from(p.data),
                mime: p.mime.into(),
            })
    }
}

/// What reads a slide's pictures: its deck, and the package's content types, read once.
pub struct Pictures<'d> {
    deck: &'d Deck,
    types: ContentTypes,
}

impl<'d> Pictures<'d> {
    /// The pictures of `deck`.
    #[must_use]
    pub fn new(deck: &'d Deck) -> Pictures<'d> {
        Pictures {
            deck,
            types: deck.package().content_types().unwrap_or_default(),
        }
    }

    /// The picture relationship `rel` of `part` names, where it reads.
    #[must_use]
    pub fn media(&self, part: &str, rel: &str) -> Option<Media> {
        let package = self.deck.package();
        let target = package.relationships(part).ok()?.get(rel)?.target_part.clone()?;
        let data = package.read(&target).ok()??;
        let mime = self.types.of(&target).map_or_else(
            || {
                let extension = target.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
                BY_EXTENSION
                    .iter()
                    .find(|(e, _)| *e == extension)
                    .map_or("image/png", |(_, m)| m)
                    .to_owned()
            },
            str::to_owned,
        );
        let data = ooxml_raster::inline::from_outside(&mime, data);
        Some(Media { data, mime })
    }

    /// The SVG original `svg` names where it reads back as SVG, else the picture `blip`
    /// names, both in `part`.
    #[must_use]
    pub fn preferring_vector(&self, part: &str, svg: Option<&str>, blip: Option<&str>) -> Option<Media> {
        svg.and_then(|rel| self.media(part, rel))
            .filter(|m| m.mime == "image/svg+xml")
            .or_else(|| self.media(part, blip?))
    }

    /// Each picture bullet of `body` (drawn from `resolved`, its paragraphs one for one)
    /// given its image, read in `part` where its paragraph's style does not name its own.
    pub fn picture_bullets(&self, resolved: &ResolvedBody, part: Option<&str>, body: &mut TextBody) {
        for (source, paragraph) in resolved.paragraphs.iter().zip(&mut body.paragraphs) {
            let (Some((rel, owner)), Some(Bullet::Picture { data, .. })) =
                (&source.picture_bullet, paragraph.properties.bullet.as_mut())
            else {
                continue;
            };
            if let Some(media) = owner.as_deref().or(part).and_then(|at| self.media(at, rel)) {
                *data = media.data;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use ooxml_opc::{Limits, Package};
    use ooxml_raster::inline::Metafile;

    /// An SVG part that carries the marker of a drawing of ours is not taken for one, and only the
    /// copy drawn differs: the part, read and saved, is as it was.
    #[test]
    fn an_svg_part_is_not_taken_for_a_metafiles_drawing() {
        let marked = br#"<svg xmlns="http://www.w3.org/2000/svg" data-ooxml-metafile="gdi"><rect/></svg>"#;
        assert!(Metafile::of(marked).is_some());
        let package = crate::document::tests::sample_package("", "", marked);
        let deck = Deck::read(package).unwrap();
        let master = "ppt/slideMasters/slideMaster1.xml";
        let media = Pictures::new(&deck).media(master, "rIdDrawn").unwrap();
        assert_eq!(media.mime, "image/svg+xml");
        assert!(Metafile::of(&media.data).is_none());
        let saved = Package::open(Arc::from(deck.package().save().unwrap()), &Limits::default()).unwrap();
        for package in [deck.package(), &saved] {
            let part = package.read("ppt/media/drawn.svg").unwrap().unwrap();
            assert_eq!(&part[..], &marked[..]);
        }
    }
}
