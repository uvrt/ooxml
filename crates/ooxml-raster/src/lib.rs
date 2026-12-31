//! The scene's PNG adapter (docs/architecture/README.md, sections 3 and 8; layer 2, beside
//! `ooxml-render`): an SVG the typed writer wrote, drawn by resvg in process.
//!
//! The SVG is an output in its own right (the live view shows it, the tools return it), and
//! a PNG is one more step after it, never a replacement: [`rasterise`] takes the writer's
//! document as written. usvg 0.48 builds its tree only by parsing SVG (its node constructors
//! are crate-private), so the document is parsed here, in memory -- the exception to section
//! 8's "no SVG re-parse" that ADR-010 records, until a usvg release with public
//! constructors is the one resvg-py ships too. Anything resvg needs to be different is
//! changed on the way in ([`FontSet`]'s database, [`RasterOptions`]), never in the SVG
//! handed out.
//!
//! Owns: the font database a drawing's text is drawn with ([`FontSet`], built once from the
//! files, folders and system fonts resvg-py is handed and shared by every drawing after),
//! the size a drawing is drawn at ([`Fit`]), the options resvg-py 0.5 parses with
//! ([`RasterOptions`]), and the drawing itself ([`rasterise`], [`Raster`]), pixel for pixel
//! resvg-py's `svg_to_bytes`; and the passes a drawing's SVG takes on its way in, each for a
//! caller that asks: a metafile picture written inline ([`inline`]), pictures converted to
//! sRGB through the ICC profile they carry ([`SrgbPictures`], [`icc`]), SVG pictures sized in
//! pixels ([`PixelSizedPictures`]) -- as docx2svg and pptx2svg 0.3.10 hand resvg their pages
//! and slides; and, for a caller that draws many documents opening with the same members (a
//! deck's background, master and layout shapes), those members' pixmap kept and drawn over
//! ([`Backdrops`]), the same pixels; and the pictures a document names by reference rather
//! than as `data:` URIs, held across drawings and handed to usvg as bytes ([`HeldPictures`]), those drawn much
//! smaller than their pixels halved first where a caller asks ([`PictureScaling`], [`scaling`]).
//!
//! And the font files themselves, for whoever measures with them ([`DiskFonts`]: the fonts layer's
//! store port over the file system).
//!
//! And a drawing's text as the outlines resvg draws it ([`outlines`]), from the same parse.
//!
//! Must not: write SVG beyond the outlined texts, or rewrite it beyond those passes' pictures and the held pictures' ids, choose a face itself (resvg's database does, as in
//! Python; a character that face lacks is drawn as [`fonts::Families::fallback`] says; a text docx2svg's drawing plan draws without some files is chosen for in the set
//! less those, [`Withheld`]), hold state between drawings beyond the [`FontSet`] its caller keeps, or depend
//! on an interpreter lock: every value here is `Send + Sync`.
#![forbid(unsafe_code)]

pub mod backdrop;
pub mod budget;
mod chosen;
mod data_uri;
mod disk;
mod error;
mod fallback;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod fallback_tests;
pub mod fonts;
pub mod icc;
pub mod inline;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod laid_tests;
pub mod outlines;
pub mod pictures;
pub mod pixel;
pub mod raster;
pub mod reduce;
pub mod scaling;
pub mod srgb;
pub mod withheld;

pub use backdrop::Backdrops;
pub use budget::{parts_of, picture_digest, refused_by_header, Outcome, PictureNote, Refusal, BUDGETS};
pub use disk::DiskFonts;
pub use error::RasterError;
pub use fonts::{Families, FontLoader, FontSet};
pub use pictures::{Held, HeldPictures, Prepared, PICTURE_CACHE_BYTES};
pub use pixel::PixelSizedPictures;
pub use raster::{rasterise, reading_options, Fit, PictureScaling, PngEncoding, Raster, RasterOptions, Rgba};
pub use reduce::{small, SmallPicture};
pub use srgb::SrgbPictures;
pub use withheld::Withheld;
