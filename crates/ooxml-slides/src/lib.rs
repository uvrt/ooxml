//! The deck model (design section 3, layer 3; phase 4, S1).
//!
//! Owns: one version of a PowerPoint package read as a deck ([`Deck`]): its presentation part,
//! its parts by kind ([`PartKind`]: slides, layouts, masters, notes, the notes master,
//! themes), its slides in presentation order, each with its durable id (`p:sldId/@id`), its
//! layout and its master ([`SlideEntry`]), the slide size and the title property.
//!
//! Also owns each part read into the deck model ([`model`]: masters with their colour maps
//! and text styles, layouts, slides, notes, themes through `ooxml-drawingml`'s readers),
//! kept by content and shared by a deck's versions ([`PartModels`]).
//!
//! Saving is the package's: parts nothing touched keep their stored bytes, touched parts are
//! written in the write contract's form (`ooxml-opc`); `app.xml` is brought up to date with
//! the slides an edit changed as the deck is saved ([`app`]).
//!
//! Also owns a deck's identity as pptx-agent 0.1 gives it (main's ruling 2026-12-02): its
//! shapes' addresses ([`ids`]: `<sldId>.<local>`, `L<n>.<local>`, `M<n>.<local>`), its
//! layouts and masters by key ([`Template`]), and the ids it has seen since it was opened
//! ([`SeenIds`]), from which new shape and slide ids are drawn; and the stamp that freezes a
//! shape's local id on its first mutation ([`stamp`]), which only a deck edit writes, and the
//! shape ids where another editor's version of a part lands ([`arrived_ids`]); and a
//! part's tree with one shape replaced ([`reshape`]), what a deck edit rebuilds a part with; and what a change
//! did to a deck in its own addresses ([`touched`]); and the parts a deck gains as PowerPoint
//! (and pptx-agent 0.1) writes them ([`new_parts`]: a notes page, with the notes master and its
//! theme where the deck has none), the one home for new deck parts; and the shapes a deck gains as 0.1 writes them
//! ([`new_shapes`]: an autoshape, a text box; the look a theme defines for them, [`new_look`]), its pictures ([`pictures`]: an image stored
//! once under `ppt/media`, an SVG beside its PNG, a picture's image replaced, an empty picture
//! placeholder filled), and a shape copied within its deck ([`copies`]:
//! fresh ids, the parts it uses carried), and a slide of another deck copied in ([`importing`]);
//! and what ties an icon to a cell of a table ([`cell_bond`]);
//! and the scales a shape was coloured by ([`kept_scales`]);
//! and the named looks a deck keeps for its shapes ([`looks`]);
//! and which shapes of like slides correspond ([`matching`]) and which slides are copies of a
//! sample ([`copies_of`]);
//! and the records it keeps of
//! where its values came from, in its shapes' tags parts ([`provenance`]: text facts, a
//! table's source record), and in a copied slide's the colours its sample had
//! ([`sample_colours`]), the numbers it was drawn by ([`sample_boxes`]), how its texts were
//! formatted ([`sample_text`]) and the slides that
//! sample came from ([`sample_origins`]); and the hidden
//! redline copies a deck is saved with and opened without ([`redline`]).
//!
//! Must not: resolve inheritance (`ooxml-slides-layout`), lay out or draw (the render
//! track) or decide an edit; a read never stamps: reading a deck leaves it byte for byte as it was.
#![forbid(unsafe_code)]

pub mod app;
pub mod arrived_ids;
pub mod background_change;
pub mod cell_bond;
pub mod comments;
pub mod compare;
pub mod copies;
pub mod copies_of;
mod deck;
pub mod default_shape;
pub mod default_text;
mod design;
pub mod given;
#[cfg(test)]
mod identity_tests;
pub mod ids;
pub mod importing;
pub mod kept_scales;
pub mod layout_change;
pub mod layout_list;
mod ledger;
pub mod looks;
pub mod matching;
pub mod model;
mod models;
pub mod new_deck;
pub mod new_look;
pub mod new_parts;
pub mod new_shapes;
pub mod pictures;
pub mod properties;
pub mod provenance;
pub mod redline;
pub mod reshape;
pub mod sample_boxes;
pub mod sample_colours;
pub mod sample_origins;
pub mod sample_text;
pub mod saving;
pub mod slide_list;
pub mod slide_size;
pub mod stamp;
pub mod table;
pub mod table_style_change;
pub mod table_style_import;
pub mod table_styles;
mod templates;
pub mod theme_change;
pub mod timing;
pub mod touched;
pub mod validate;

pub use deck::{is_deck, Deck, PartKind, SlideEntry, SlidesError, EMU_PER_POINT};
pub use design::{Design, SlideTheme, COLOUR_NAMES};
pub use ids::{tree_members, ShapeId, ShapeIndex, Sheet, TreeMember};
pub use ledger::{slide_ids_in, LedgerKey, Seen, SeenIds, MAX_SLIDE_ID, MIN_SLIDE_ID};
pub use models::PartModels;
pub use templates::Template;
