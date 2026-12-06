//! Owns: WCAG 2's relative luminance of an `RRGGBB` colour ([`luminance`]) and the contrast
//! ratio of two ([`ratio`]), ooxml-edit's `contrast` (round 36) ported exactly: the one
//! measure a scale's text colour and a deck's text contrast are both judged by.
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

#[cfg(test)]
mod tests {
    use super::{luminance, ratio};

    #[test]
    fn black_on_white_is_21_and_a_colour_on_itself_is_1() {
        assert!((ratio("FFFFFF", "000000") - 21.0).abs() < 1e-9);
        assert!((ratio("#336699", "336699") - 1.0).abs() < 1e-12);
        assert!((luminance("#FFFFFF") - 1.0).abs() < 1e-12);
        assert!(luminance("000000").abs() < 1e-12);
    }
}
