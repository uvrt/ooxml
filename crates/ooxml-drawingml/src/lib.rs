//! DrawingML's model and resolution (docs/architecture/README.md, section 3
//! `ooxml-drawingml`; phase P3, lane P3a), equal to ooxml-common's.
//!
//! Owns:
//! - the source model: fills, outlines, effects, transforms, geometry and the format
//!   scheme ([`source`]); text bodies ([`text`]); shape trees ([`tree`]);
//! - reading them from a part's tree through `ooxml_schema::a`'s views ([`read`]);
//! - the guide-formula language ([`guides`]) and the preset geometries ([`presets`]);
//! - resolution: a theme and colour maps to a colour context, and fills, outlines and
//!   effects -- with a style reference's `phClr` -- to concrete colours ([`resolve`]);
//! - the drawable elements a chart is lowered to ([`drawable`]);
//! - a SmartArt diagram's data model as an editor shows it: its nodes and their summary
//!   ([`diagram`]); its cached drawing found and read as a shape tree for the painters
//!   ([`diagram::drawing`]); and as an editor changes it: a node's text, a node added or removed, the
//!   cached drawing patched or dropped ([`diagram_edit`]; T6d);
//! - an SVG picture as Office stores one: the blip's SVG extension, the SVG read as untrusted
//!   data and its own size, restated in pixels for a rasteriser ([`svg_picture`]), and
//!   recoloured as PowerPoint's Graphics Fill and Outline recolour it ([`svg_recolour`]);
//! - an SVG drawing read as the shapes, lines and text it draws ([`svg_design`]);
//! - a look in words, a shape's or a table style's ([`look_words`]);
//! - a raster picture's pixels and density from its header ([`picture_header`]).
//!
//! - a text body laid out in its frame, as data, measured through the text engine's port
//!   and broken by its DrawingML rule set ([`layout`]; phase 4, R2), in pixels
//!   ([`units`]).
//! - a text body's runs, paragraphs and frame formatted ([`text_format`]; T2);
//! - a shape's properties written: its transform, preset geometry and adjustments, fill and
//!   outline ([`shape_props`]; T3); its transform changed: moved, sized, turned, flipped, a
//!   group fitted to its members, a connector's routed frame put on it ([`transform`]); a
//!   table's columns and rows fitted to its frame ([`table_grid`]);
//! - a text body's text rewritten with its formatting kept character by character, for a
//!   chart title and a slide shape alike ([`text_edit`]); and marked up against an earlier
//!   version for a redline copy: deleted words struck, inserted words bold ([`redline`]).
//!
//! Must not: write SVG or paint (phase P3c: `ooxml-render`), measure a glyph, or resolve a
//! slide's or a document's own inheritance (`p:ph` shapes, list styles through a master: the
//! format crates'). Every value is immutable and `Send + Sync`; nothing here depends on an
//! interpreter lock.
#![forbid(unsafe_code)]

pub mod adjustments;
pub mod connectors;
pub mod diagram;
pub mod diagram_edit;
pub mod drawable;
pub mod freeform;
pub mod guides;
pub mod layout;
pub mod look_words;
pub mod picture_header;
pub mod presets;
mod pyfmt;
pub mod read;
pub mod redline;
pub mod resolve;
pub mod shape_effects;
pub mod shape_props;
pub mod source;
pub mod svg_design;
pub mod svg_picture;
pub mod svg_recolour;
pub mod table_grid;
pub mod table_styles;
pub mod text;
pub mod text_edit;
pub mod text_format;
pub mod transform;
pub mod tree;
pub mod units;

pub use pyfmt::coordinate;
