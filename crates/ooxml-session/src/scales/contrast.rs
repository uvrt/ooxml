//! Owns: the text colour that reads on a fill (ooxml-edit's `contrast`, ported exactly): a
//! colour read as `RRGGBB` ([`hex_colour`]) and white or black, whichever has the higher WCAG
//! 2 contrast ratio with a fill, a tie to black ([`readable_text`]). The luminance and the
//! ratio ([`ratio`]) are ooxml-colour's ([`ooxml_colour::wcag`]).
//!
//! Must not: read a document's colours.

pub use ooxml_colour::wcag::ratio;

/// White, as a step's `text` names it.
pub const WHITE: &str = "FFFFFF";
/// Black, as a step's `text` names it.
pub const BLACK: &str = "000000";
/// WCAG 2's minimum contrast for text (AA).
pub const TEXT_MINIMUM: f64 = 4.5;

/// `value` as `RRGGBB` in capitals, `None` when it is not six hex digits (a leading `#`
/// allowed; spaces around it aside).
#[must_use]
pub fn hex_colour(value: &str) -> Option<String> {
    let text = ooxml_base::pystr::py_strip(value);
    let digits = text.strip_prefix('#').unwrap_or(text);
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| digits.to_ascii_uppercase())
}

/// The text colour for `fill`: white or black, whichever has the higher ratio with it (a tie
/// goes to black), and that ratio rounded to two places.
#[must_use]
pub fn readable_text(fill: &str) -> (&'static str, f64) {
    let (white, black) = (ratio(WHITE, fill), ratio(BLACK, fill));
    if white > black {
        (WHITE, ooxml_base::pyfmt::round2(white))
    } else {
        (BLACK, ooxml_base::pyfmt::round2(black))
    }
}
