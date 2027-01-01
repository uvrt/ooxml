//! Owns: the characters PowerPoint gives no room (word joiner, zero width space, joiner and
//! no-break space, soft hyphen) and the no-break hyphen it sets as the hyphen, whatever a face's
//! table says ([`unseen`], [`NO_BREAK_HYPHEN`]), the narrow no-break space's room, one in every
//! face ([`NARROW_NO_BREAK_SPACE`]); and what PowerPoint does with those of them a face
//! lacks, in words ([`measured`]). Measured in Open Sans, Calibri and Aptos, U+FEFF in six more
//! (`crates/ooxml-oracle/powerpoint/observations/no-room.json`: PowerPoint for the Mac 16.106;
//! decision no-room-characters-2026-12-29).
//!
//! In another face the room is taken to be the same, and nothing is said of what is drawn.
//!
//! Must not: say whether a face has a character ([`crate::fallback`], a face's own file).

use crate::fallback::ScriptAdvance;

/// The no-break hyphen: PowerPoint sets the face's own hyphen for it, as wide.
pub const NO_BREAK_HYPHEN: char = '\u{2011}';
/// The word joiner.
const WORD_JOINER: char = '\u{2060}';
/// The zero width no-break space.
const NO_BREAK_SPACE: char = '\u{FEFF}';
/// The narrow no-break space: PowerPoint for Windows gives it 0.2 em in all 48 cuts measured, also
/// in Calibri and Verdana, whose own is wider and narrower
/// (`powerpoint/observations/windows/symbols.json`, `nnbsp`).
pub const NARROW_NO_BREAK_SPACE: char = '\u{202F}';
/// Its advance, that of Arial, Times New Roman and Cambria Math; which face PowerPoint takes it from
/// is not known.
const NARROW: ScriptAdvance = ScriptAdvance {
    advance: 410,
    units_per_em: 2048,
    bold_cut: true,
};
const SOFT_HYPHEN: char = '\u{AD}';
const ZERO_WIDTH_SPACE: char = '\u{200B}';
const ZERO_WIDTH_JOINER: char = '\u{200D}';

/// The faces measured whose text shows U+FEFF: they lack the character, and Courier New has a dot
/// for it (`characters` and `dots`; none of the faces that have it shows one).
const DOTTED: [&str; 5] = ["Aptos", "Arial", "Georgia", "Times New Roman", "Verdana"];

fn is(family: &str, name: &str) -> bool {
    family.trim().eq_ignore_ascii_case(name)
}

fn is_dotted(ch: char, family: &str) -> bool {
    ch == NO_BREAK_SPACE && DOTTED.iter().any(|name| is(family, name))
}

/// Whether PowerPoint shows nothing for `ch`, and gives it no room.
fn shows_nothing(ch: char) -> bool {
    matches!(
        ch,
        SOFT_HYPHEN | ZERO_WIDTH_SPACE | ZERO_WIDTH_JOINER | WORD_JOINER | NO_BREAK_SPACE
    )
}

/// The advance PowerPoint gives `ch`, a character that shows nothing, in a text in `family`, and
/// the face it draws it in where that is another; `None` for any other character. An application's
/// own file of the face does not change it.
#[must_use]
pub fn unseen(ch: char, family: Option<&str>) -> Option<(Option<&'static str>, ScriptAdvance)> {
    let advance = |advance| ScriptAdvance {
        advance,
        units_per_em: 10,
        bold_cut: true,
    };
    if family.is_some_and(|f| is_dotted(ch, f)) {
        return Some((Some("Courier New"), advance(6)));
    }
    if ch == NARROW_NO_BREAK_SPACE {
        return Some((None, NARROW));
    }
    shows_nothing(ch).then(|| (None, advance(0)))
}

/// What PowerPoint does with a character a face lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured {
    /// What it does, in words.
    pub does: &'static str,
    /// Whether the text looks otherwise than one without the character.
    pub seen: bool,
}

/// What PowerPoint does with `ch` in a text in `family`, which lacks it; `None` where that is not
/// measured.
#[must_use]
pub fn measured(ch: char, family: &str) -> Option<Measured> {
    let quiet = |does| Some(Measured { does, seen: false });
    let seen = |does| Some(Measured { does, seen: true });
    if is_dotted(ch, family) {
        return seen("draws a small dot of Courier New, 0.6 em wide");
    }
    if !["Open Sans", "Calibri", "Aptos"].iter().any(|name| is(family, name)) {
        return None;
    }
    match ch {
        NO_BREAK_HYPHEN => quiet("draws the font's own hyphen"),
        ZERO_WIDTH_JOINER if is(family, "Open Sans") => {
            seen("shows nothing for it, but draws the next letter in Times New Roman")
        }
        _ if shows_nothing(ch) => quiet("shows nothing, takes no room"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fallback::{covers, fallback_script, has_sign};

    /// `no-room.json`, `characters`: no room in any of the three faces, but for U+FEFF
    /// where the face lacks it (`dots`).
    #[test]
    fn what_shows_nothing_takes_no_room() {
        for family in ["Open Sans", "Calibri", "Aptos", "Georgia", "Tahoma"] {
            for ch in ['\u{2060}', '\u{200B}', '\u{200D}', '\u{AD}', '\u{FEFF}'] {
                let (face, room) = unseen(ch, Some(family)).unwrap();
                let em = f64::from(room.advance) / f64::from(room.units_per_em);
                let dot = matches!(family, "Aptos" | "Georgia") && ch == '\u{FEFF}';
                assert_eq!((face, em), if dot { (Some("Courier New"), 0.6) } else { (None, 0.0) });
            }
            for ch in ['-', '\u{2011}', '\u{2212}', '\u{A0}', '\u{2009}'] {
                assert_eq!(unseen(ch, Some(family)), None, "{family} {ch:?}");
            }
        }
        assert_eq!(unseen('\u{2060}', None).unwrap().1.advance, 0);
        // one room in every face, the face's own or not
        for family in [
            Some("Open Sans"),
            Some("Calibri"),
            Some("Verdana"),
            Some("No Such Face"),
            None,
        ] {
            assert_eq!(unseen('\u{202F}', family), Some((None, NARROW)), "{family:?}");
        }
    }

    /// Only what was measured is said, and only two of them are seen.
    #[test]
    fn what_powerpoint_does_is_said_where_it_was_measured() {
        let seen = |ch, family| measured(ch, family).map(|m| m.seen);
        assert_eq!(seen('\u{2060}', "Calibri"), Some(false));
        assert_eq!(seen('\u{2011}', "open sans"), Some(false));
        assert_eq!(seen('\u{FEFF}', "Aptos"), Some(true));
        assert_eq!(
            (seen('\u{FEFF}', "Arial"), seen('\u{FEFF}', "Tahoma")),
            (Some(true), None)
        );
        assert_eq!(seen('\u{200D}', "Open Sans"), Some(true));
        assert_eq!(seen('\u{200D}', "Calibri"), Some(false));
        assert_eq!((seen('\u{2060}', "Georgia"), seen('\u{2009}', "Aptos")), (None, None));
    }

    /// `faces-scripts.bin`'s `signs`: what a face has of punctuation, and nothing of a script's
    /// blocks. U+FEFF lies in Arabic's block and is no Arabic: measured as text before it was not.
    #[test]
    fn a_sign_is_covered_apart_from_the_scripts() {
        assert_eq!(has_sign("Calibri", '\u{2060}'), Some(false));
        assert_eq!(has_sign("Calibri", '\u{FEFF}'), Some(true));
        assert_eq!(has_sign("Aptos", '\u{FEFF}'), Some(false));
        assert_eq!(has_sign("Arial", '\u{2212}'), Some(true));
        assert_eq!(has_sign("Georgia", '\u{2011}'), Some(false));
        assert_eq!(
            (has_sign("Calibri", 'a'), has_sign("No Such Face", '\u{2060}')),
            (None, None)
        );
        assert_eq!(
            (covers("Calibri", '\u{2060}'), covers("Calibri", '\u{FEFF}')),
            (None, None)
        );
        assert_eq!(fallback_script('\u{FEFF}'), None);
    }
}
