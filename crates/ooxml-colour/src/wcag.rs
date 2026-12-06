//! Owns: WCAG 2's relative luminance of an `RRGGBB` colour ([`luminance`]) and the contrast
//! ratio of two ([`ratio`]), ooxml-edit's `contrast` (round 36) ported exactly: the one
//! measure a scale's text colour and a deck's or document's text contrast are judged by; and
//! WCAG's large text ([`is_large`]), held to a lower threshold ([`held_to`]).
//!
//! Must not: read a document's colours or choose one.

/// WCAG 2's relative luminance of `RRGGBB` (a leading `#` allowed), 0 to 1; a channel that
/// is not two hex digits reads as 0.
#[must_use]
pub fn luminance(colour: &str) -> f64 {
    let value = colour.trim_start_matches('#');
    let channel = |at: usize| {
        let c = f64::from(
            value
                .get(at..at + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .unwrap_or(0),
        ) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
}

/// WCAG 2's contrast ratio of two colours, 1 to 21.
#[must_use]
pub fn ratio(first: &str, second: &str) -> f64 {
    let (a, b) = (luminance(first), luminance(second));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Large text is held to this share of the threshold (WCAG's 3:1 of 4.5:1).
pub const LARGE_SHARE: f64 = 2.0 / 3.0;
/// WCAG's large text: 18 pt, or [`LARGE_BOLD_SIZE`] in bold.
pub const LARGE_SIZE: f64 = 18.0;
/// WCAG's large text in bold: 14 pt.
pub const LARGE_BOLD_SIZE: f64 = 14.0;

/// Whether text of `size_pt`, `bold` or not, is WCAG's large text.
#[must_use]
pub fn is_large(size_pt: f64, bold: bool) -> bool {
    size_pt >= LARGE_SIZE || (size_pt >= LARGE_BOLD_SIZE && bold)
}

/// The ratio text of `size_pt`, `bold` or not, is held to under a `minimum`: two thirds of
/// it for large text ([`is_large`]).
#[must_use]
pub fn held_to(minimum: f64, size_pt: f64, bold: bool) -> f64 {
    if is_large(size_pt, bold) {
        minimum * LARGE_SHARE
    } else {
        minimum
    }
}

#[cfg(test)]
mod tests {
    use super::{held_to, is_large, luminance, ratio};

    #[test]
    fn large_text_is_held_to_two_thirds() {
        assert!(is_large(18.0, false) && !is_large(17.99, false));
        assert!(is_large(14.0, true) && !is_large(13.99, true) && !is_large(14.0, false));
        assert!((held_to(4.5, 18.0, false) - 3.0).abs() < 1e-12);
        assert!((held_to(4.5, 12.0, true) - 4.5).abs() < 1e-12);
    }

    #[test]
    fn black_on_white_is_21_and_a_colour_on_itself_is_1() {
        assert!((ratio("FFFFFF", "000000") - 21.0).abs() < 1e-9);
        assert!((ratio("#336699", "336699") - 1.0).abs() < 1e-12);
        assert!((luminance("#FFFFFF") - 1.0).abs() < 1e-12);
        assert!(luminance("000000").abs() < 1e-12);
    }
}
