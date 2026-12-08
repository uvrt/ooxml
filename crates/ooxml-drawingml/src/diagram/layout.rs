//! Owns: laying a SmartArt diagram out from its data model and the layout definition the file
//! carries (ppt/diagrams/layoutN.xml), as PowerPoint lays out a diagram that has no cached
//! drawing: the definition read as data ([`definition`]), the data model walked as the tree
//! the definition's axes name ([`points`]), the presentation tree made from the two
//! ([`presentation`]), checked against the tree PowerPoint saves in every data model, and its
//! geometry: constraints and rules ([`constraints`]) evaluated, the algorithms placing each
//! node ([`geometry`]), text fitted as PowerPoint fits it ([`text`]); and the drawing made
//! from it ([`made`]), shaped as the cached drawing PowerPoint writes.
//!
//! Must not: paint, or replace a cached drawing (an application's own layout keeps winning:
//! a made drawing is drawn only where the file has none).

pub mod constraints;
pub mod definition;
pub mod geometry;
pub mod made;
pub mod points;
pub mod presentation;
pub mod text;

#[cfg(test)]
mod geometry_tests;
#[cfg(test)]
mod tests;

pub use definition::{LayoutDef, NotALayout};
pub use made::{drawing, ColourOf, Looks};
pub use geometry::{geometry, lays_out, Geometry, Measuring, Placed, Rect};
pub use points::{DataModel, ModelError};
pub use presentation::{presentation, saved_tree, PresNode, PresTree, Presentation, Resolved, Style, TooDeep};
