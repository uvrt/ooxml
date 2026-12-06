//! Owns: laying a SmartArt diagram out from its data model and the layout definition the file
//! carries (ppt/diagrams/layoutN.xml), as PowerPoint lays out a diagram that has no cached
//! drawing: the definition read as data ([`definition`]), the data model walked as the tree
//! the definition's axes name ([`points`]), and the presentation tree made from the two
//! ([`presentation`]), checked against the tree PowerPoint saves in every data model.
//!
//! Must not: paint, or replace a cached drawing (an application's own layout keeps winning).

pub mod definition;
pub mod points;
pub mod presentation;

#[cfg(test)]
mod tests;

pub use definition::{LayoutDef, NotALayout};
pub use points::{DataModel, ModelError};
pub use presentation::{presentation, saved_tree, PresNode, PresTree, Presentation, Resolved, Style, TooDeep};
