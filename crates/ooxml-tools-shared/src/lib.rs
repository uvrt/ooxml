//! The shared tools' definitions (design section 9; phase 4, S1): one schema for every
//! format, as ooxml-edit's shared specs give them, byte for byte. Each format's tool crate
//! registers its handlers over these types (`ooxml-tools-word`'s for documents,
//! `ooxml-tools-slides`' for decks); `edit_chart`'s are `ooxml-tools-chart`'s.
//!
//! Owns: the arguments' types, their descriptions (Markdown beside each), and which calls
//! of a tool only read ([`ooxml_tools::ReadsWhen`]).
//!
//! Also owns the store of drawn images every format's `render` keeps ([`images`]).
//!
//! Must not: hold a handler, or know any format's model.
#![forbid(unsafe_code)]

mod check;
mod describe;
mod edit_smartart;
mod find_text;
pub mod images;
mod render;
mod replace_text;
mod save_document;
mod set_properties;
mod style_by_value;

pub use check::{Check, CheckCopy, CheckInclude, CheckScale, CopyLists, CopyReference, ScaleShow, ScaleStep, StepText};
pub use describe::Describe;
pub use edit_smartart::{EditSmartArt, SmartArtAction};
pub use find_text::{FindStories, FindText};
pub use render::{Render, RenderSheet};
pub use replace_text::{Expect, ReplaceStories, ReplaceText};
pub use save_document::{SaveDocument, SaveFormat};
pub use set_properties::{SetProperties, SetPropertiesCustom};
pub use style_by_value::{StyleByValue, StyleScale, StyleStep};
