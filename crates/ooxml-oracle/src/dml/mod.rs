//! Owns: the DrawingML model as JSON (phase P3, lane P3a; its differential against
//! ooxml-common, `drawingml_diff.py`, was retired in Phase 4): the source model
//! ([`model`], [`tree`]) and resolved values ([`resolved`]) as JSON, the walk over a
//! package's parts ([`package`]), and the preset and colour-swatch checks ([`presets`]), in
//! the form `python/frozen_models.py` freezes 0.1's model in.
//!
//! Must not: be used by any library; it is a test instrument.

pub mod model;
pub mod package;
pub mod presets;
pub mod resolved;
pub mod tree;
