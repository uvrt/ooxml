//! Owns: text bodies as the painter draws them: a laid-out body in its frame ([`body`]), a
//! line's spans ([`line`](mod@line)) and a bullet (`bullet`).
//!
//! Must not: lay text out (`ooxml_drawingml::layout` does), or measure a glyph (the
//! [`crate::measure`] port does).

pub mod body;
mod bullet;
pub mod line;

pub use body::{render_text_body, sp_autofit_height, text_frame, text_frame_at};
