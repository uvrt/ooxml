//! Owns: text bodies as the painter draws them: a laid-out body in its frame ([`body`]), a
//! line's spans ([`line`](mod@line)), a bullet (`bullet`), the symbols of both (`symbols`), a line's highlights (`highlight`),
//! where a slide's letters stand (`eighths`) and what keeps letters apart (`ligatures`).
//!
//! Must not: lay text out (`ooxml_drawingml::layout` does), or measure a glyph (the
//! [`crate::measure`] port does).

pub mod body;
mod bullet;
mod eighths;
mod highlight;
mod ligatures;
pub mod line;
mod symbols;

pub use body::{render_text_body, sp_autofit_height, text_frame, text_frame_at};
