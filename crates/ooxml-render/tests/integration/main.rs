//! Drawing against PowerPoint's measured behaviour, one test binary.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod bevel;
mod bold_line;
mod capitals;
mod effects;
mod eighths;
mod fallback_faces;
mod glyph_positions;
mod justify_raster;
mod letter_spacing;
mod line_gradient;
mod line_join;
mod missing_face;
mod picture_fill;
mod superscript;
mod symbols;
