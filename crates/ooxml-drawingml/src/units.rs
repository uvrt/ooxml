//! Owns: DrawingML's lengths in CSS pixels at 96 dpi, as ooxml-common's `units` computes
//! them (the same operations in the same order, so the same bits): EMU to pixels and back,
//! and pixels a point.
//!
//! Must not: round a length.

/// EMU an inch.
pub const EMU_PER_INCH: f64 = 914_400.0;
/// Pixels an inch.
pub const DPI: f64 = 96.0;
/// Pixels a point.
pub const PX_PER_PT: f64 = 96.0 / 72.0;

/// `emu` in px at 96 dpi: `(emu / 914400) * 96`.
pub fn emu_to_px(emu: f64) -> f64 {
    emu / EMU_PER_INCH * DPI
}

/// `px` in EMU at 96 dpi: `(px / 96) * 914400`.
pub fn px_to_emu(px: f64) -> f64 {
    px / DPI * EMU_PER_INCH
}
