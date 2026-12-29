//! The DrawingML painter (docs/architecture/README.md, sections 3 and 8; layer 2): drawable
//! elements -- a chart's, a slide's, a document's -- lowered onto the scene's display list
//! ([`ooxml_scene::markup`]) under one application's drawing rules, equal to ooxml-common's
//! `drawingml.elements.render_element` element for element.
//!
//! Owns: the painting pass ([`context`]), the alignment engine over boxes ([`align`]), the rules as data ([`rules`]), the table measure
//! text is laid out with ([`measure`]), geometry ([`geometry`]) and as path data
//! ([`paths`]), a path's shape ([`curves`]), fills and outlines ([`fill`]), arrowheads ([`arrowhead`]),
//! effects ([`effect`]), a shape's 3-D from the front ([`bevel`]), text bodies ([`text`]),
//! shapes, connectors, pictures and tables
//! ([`shape`]), elements and groups ([`element`]), and how wide a page or slide is drawn
//! ([`width`]).
//!
//! Must not: parse SVG, read a part, resolve a colour or a style (the model crates do), or
//! hold state between passes. Every value is `Send + Sync`; nothing depends on an
//! interpreter lock.
#![forbid(unsafe_code)]

pub mod align;
pub mod arrowhead;
pub mod bevel;
pub mod context;
pub mod curves;
pub mod effect;
pub mod element;
pub mod fill;
pub mod geometry;
pub mod image;
pub mod measure;
pub mod paths;
pub mod rules;
pub mod shape;
pub mod table;
pub mod text;
pub mod units;
pub mod width;

pub use context::{table_measurer, Painter};
pub use element::{render_element, render_group};
pub use measure::TableMeasurer;
pub use rules::{BoldWithoutCut, DrawingRules, FaceNames, GlyphPositions, POWERPOINT, WORD};
