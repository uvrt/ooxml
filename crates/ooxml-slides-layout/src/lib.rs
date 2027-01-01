//! One master/layout/slide inheritance resolver over the deck model (design section 3,
//! layer 3; phase 4, R1): render and edit both resolve a slide here, so the rules live in one
//! place.
//!
//! Owns:
//! - a placeholder's chain: the layout and master placeholders it inherits from
//!   ([`placeholder`]);
//! - the layers a run's text properties are inherited through, by what holds the text
//!   ([`text_chain`]), and a text body resolved through them ([`text`]): styles by level,
//!   body, paragraph and run properties;
//! - a slide resolved ([`resolve`]): which master and layout shapes show under it, each
//!   shown shape's frame, geometry, fill, outline, effects and text along its chain, and
//!   the background, every colour concrete under the slide's colour map;
//! - a layout or master on its own, without a slide: its template view
//!   ([`resolve::template`]), for `render` of one and the deck tools that show one;
//! - fit and overflow (R2): each shown text body laid out in its frame with its fields
//!   evaluated ([`fields`]), and the facts read from it ([`fit`]);
//! - a slide's shapes as measured: order, drawn box, opacity, where text shows, routes
//!   ([`items`]);
//! - what a chart on a slide resolves through: its colours, the theme's faces, its title's
//!   text chain ([`chart`]);
//! - a SmartArt diagram's drawing where its file has none, laid out from its data
//!   ([`diagram`]);
//! - a slide's checks after an edit: each text body's fit, overflows, collisions, shapes off
//!   the slide and empty placeholders ([`checks`]);
//! - how much of a text fits its room, read off its lines ([`room`]);
//! - a slide's design facts over its measured shapes: palette, like shapes and legends, empty
//!   regions, alignment, vocabulary, text sizes, lines over text ([`facts`]).
//!
//! Must not: measure (a caller hands in the measure; a made diagram drawing is fitted with
//! Office's measured tables, [`diagram`]), draw or load a picture (the render
//! track's R3), or change a deck (the slide commands').
#![forbid(unsafe_code)]

pub mod chart;
pub mod checks;
pub mod diagram;
pub mod faces;
pub mod facts;
pub mod fields;
pub mod fit;
pub mod items;
pub mod laid;
pub mod layout_facts;
pub mod naming;
pub mod offsets;
pub mod opacity;
pub mod placeholder;
pub mod resolve;
pub mod room;
pub mod text;
pub mod text_chain;

pub use fit::{fit_bodies_and_tables, fit_slide, fit_slide_bodies, fit_tables, Fitting, SheetParts, TableFit, TextFit};
pub use items::{measured_items, text_inks, Item, ItemKind};
pub use resolve::table::{each_styled_cell, own_line, StyleGives};
pub use resolve::template::{resolve_template, ResolvedTemplate, TemplateKind};
pub use resolve::{
    resolve_shape, resolve_slide, resolve_table, DiagramLook, Element, FillSource, Kind, Layer, OnlyCells, Paint,
    PartLine, ResolvedSlide, ShapeLook, SheetContext, SlideContext, TableBorderLook, TableCellLook, TableLook,
    TableRowLook,
};
