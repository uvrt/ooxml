//! Owns: the painter's units -- EMU to CSS pixels at 96 dpi (or a caller's dpi) and back, as ooxml-common's
//! `units` computes them (the same operations in the same order, so the same bits) -- and
//! Python's rounding of a channel to a byte.
//!
//! Must not: round a length.

pub use ooxml_drawingml::units::{emu_to_px, px_to_emu, DPI, EMU_PER_INCH};

/// `emu` in px at `dpi` pixels an inch: `(emu / 914400) * dpi` (ooxml-common's
/// `emu_to_px(emu, dpi)`; at 96 the same bits as [`emu_to_px`]).
pub fn emu_to_px_at(emu: f64, dpi: f64) -> f64 {
    emu / EMU_PER_INCH * dpi
}

/// Pixels a point at `dpi`: `dpi / 72` (at 96, the bits of ooxml-common's `PX_PER_PT`).
pub fn px_per_pt(dpi: f64) -> f64 {
    dpi / 72.0
}

/// `max(0, min(255, round(value)))`: Python's rounding, half to even.
pub fn byte(value: f64) -> u8 {
    let rounded = value.round_ties_even().clamp(0.0, 255.0);
    // In 0..=255 after the clamp.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let out = rounded as u8;
    out
}
