//! A deck's slides painted (docs/architecture/README.md, section 3, layer 3; phase 4, R3), as
//! pptx2svg 0.3.10 paints them -- or as PowerPoint does, where it was measured to differ.
//!
//! Owns:
//! - the lowering of a resolved slide (`ooxml_slides_layout::resolve_slide`) to the drawable
//!   elements the DrawingML painter draws ([`lower`]): shapes, connectors and groups from the
//!   slide, its layout and its master, each with its frame, geometry, fills, outline, effects,
//!   text (fields evaluated, `ooxml_slides_layout::Fitting::drawable`) and what addresses it
//!   (`data-pptx-id`, `data-pptx-path`, alternative text, hyperlink); pictures, picture fills
//!   and objects' previews loaded from the package (a metafile drawn, else its preview);
//! - the faces a render measures and draws with ([`fonts`]);
//! - one slide's SVG document ([`document`]): its background, its elements painted by
//!   `ooxml-render` under PowerPoint's rules, its resources, its size; marked for an editor
//!   where asked, and by part (each member's markup and resources) for a caller that keeps
//!   them apart;
//! - one slide's PNG ([`png`]): the font bundle's faces, the way-in passes (pictures converted
//!   to sRGB, metafile pictures written inline, SVG pictures sized in pixels), drawn by
//!   `ooxml-raster`;
//! - a layout's or master's template view ([`template`]): drawn as a slide is, with 0.3.10's
//!   wireframe over its placeholders;
//! - one slide's agent view ([`agent`]): 0.3.10's compact SVG for a model to read, written
//!   from the resolved slide.
//!
//! Must not: resolve inheritance (`ooxml-slides-layout` does), lay text out
//! (`ooxml_drawingml::layout`, through the painter), paint (`ooxml-render`), or keep anything
//! between renders but the faces and converted pictures a caller holds ([`SlideRaster`]). Every value is `Send + Sync`; nothing depends on an interpreter lock.
//!
//! Charts are laid out by `ooxml-chart` under PowerPoint's rules ([`lower::chart`]).
#![forbid(unsafe_code)]

pub mod agent;
pub mod document;
pub mod fonts;
pub mod lower;
pub mod png;
pub mod template;

pub use agent::{agent_slide, laid_charts, pptx2svg_address, AgentView};
pub use document::{page_px, render_slide, Drawn, RenderOptions, SlideParts, SlideSvg};
pub use fonts::SlideFonts;
pub use lower::chart::LaidChart;
pub use ooxml_raster::PICTURE_CACHE_BYTES;
pub use png::{RasterFonts, SlidePictureNote, SlidePng, SlideRaster};
pub use template::render_template;
