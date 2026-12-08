//! Owns: how many pixels wide a page or slide is drawn ([`render_width`]): wide enough that the
//! smallest text drawn on it has capitals at least [`MIN_CAP_PX`] tall, between a floor and a
//! ceiling of pixels per point -- one rule for a deck's slides and a document's pages
//! (decision render-width-smallest-text-2026-12-06; the evidence is the render-width study,
//! agent-work `render-width-study/full/analysis.txt`: below 7 px capitals a model misreads the
//! text, above 1.333 px/pt it pays tokens for nothing).
//!
//! Must not: find the smallest text or its face (the format's caller measures them, after
//! autofit, leaving out hidden, empty, raised and lowered runs), or draw.

/// The height the smallest text's capitals are drawn at least, in pixels.
pub const MIN_CAP_PX: f64 = 7.0;
/// The fewest pixels per point an image is drawn at (768 px for a 16:9 slide's 960 pt).
pub const MIN_PX_PER_PT: f64 = 0.8;
/// The most pixels per point an image is drawn at (1280 px for a 16:9 slide); an explicit
/// width is held to it too.
pub const MAX_PX_PER_PT: f64 = 4.0 / 3.0;
/// The cap-height ratio a face without a known one is taken to have: Calibri's (1294 of 2048).
pub const FALLBACK_CAP_RATIO: f64 = 0.632;

/// The width, in pixels, a page `page_width_pt` points wide is drawn at.
///
/// `smallest` is the smallest text drawn on it: its size in points and its face's cap-height
/// ratio ([`FALLBACK_CAP_RATIO`] where the face's is unknown); `None` (no text) draws at the
/// ceiling. An `explicit` width wins, held to the ceiling. Never less than one pixel.
#[must_use]
pub fn render_width(page_width_pt: f64, smallest: Option<(f64, f64)>, explicit: Option<u32>) -> u32 {
    let ceiling = page_width_pt * MAX_PX_PER_PT;
    let px = match (explicit, smallest) {
        (Some(asked), _) => f64::from(asked).min(ceiling),
        (None, Some((size, ratio))) if size > 0.0 && ratio > 0.0 => {
            page_width_pt * (MIN_CAP_PX / (ratio * size)).clamp(MIN_PX_PER_PT, MAX_PX_PER_PT)
        }
        (None, _) => ceiling,
    };
    // a page's width in pixels fits far inside u32
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let out = px.round().max(1.0) as u32;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLIDE: f64 = 960.0;

    #[test]
    fn small_text_draws_wider_within_the_floor_and_ceiling() {
        // 7 / (0.632 × 12) = 0.923 px/pt
        assert_eq!(render_width(SLIDE, Some((12.0, FALLBACK_CAP_RATIO)), None), 886);
        assert_eq!(render_width(SLIDE, Some((40.0, FALLBACK_CAP_RATIO)), None), 768);
        assert_eq!(render_width(SLIDE, Some((6.0, FALLBACK_CAP_RATIO)), None), 1280);
        assert_eq!(render_width(SLIDE, None, None), 1280);
    }

    #[test]
    fn an_explicit_width_wins_below_the_ceiling() {
        assert_eq!(render_width(SLIDE, Some((40.0, 0.632)), Some(1000)), 1000);
        assert_eq!(render_width(SLIDE, None, Some(400)), 400);
        assert_eq!(render_width(SLIDE, None, Some(2000)), 1280);
        // a US Letter page, 612 pt wide
        assert_eq!(render_width(612.0, None, Some(1000)), 816);
    }
}
