//! Owns: a symbol font's character as the deck's writing tools take it (`symbol: "Wingdings 2
//! F098"`, round 66 T2; symbol-write-2026-12-15) -- one string, its font and its code, since a
//! run's object would nest past the six levels a tool schema may have: read from what an agent
//! sends ([`Symbol::parse`]: the code as `F098`, `98`, `U+F098` or its private-use character,
//! before or after the font, a `:` or `,` between them taken as a space), stored as Insert
//! Symbol stores it -- the code's private-use alias U+F020-U+F0FF in a run whose `a:sym` names
//! the face (`powerpoint/observations/symbol-font.json`: PowerPoint draws such a character in
//! the run's symbol face and only there) -- with `charset="2"` for the symbol faces Office ships
//! ([`Symbol::face`]); a text spec's symbol runs made ready to write ([`symbol_runs`]).
//!
//! Must not: write DrawingML (`ooxml_drawingml::text_format::format_run` does), or decide a
//! symbol face's glyphs (`ooxml_fonts::symbols` does).

use crate::args::Paragraph;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::text_format::SymbolFace;
use ooxml_fonts::symbols::{code_of, symbol_face as known_face, to_unicode};
use ooxml_fonts::OfficeTables;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

/// The symbol faces Office ships, as a note names them.
const FACES: [&str; 5] = ["Wingdings", "Wingdings 2", "Wingdings 3", "Webdings", "Symbol"];

/// A symbol as given: its font and its character (a code's private-use alias).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Symbol {
    /// The font it is drawn in.
    pub font: String,
    /// Its character, U+F020-U+F0FF.
    pub ch: char,
}

impl Symbol {
    /// The symbol `given` names (`Wingdings 2 F098`), `None` for an empty one (a placeholder
    /// strict mode fills in).
    ///
    /// # Errors
    /// `invalid_arguments` at `field` for a symbol without a font or a code: its form as the
    /// way out.
    pub(crate) fn parse(given: &str, field: &str) -> Result<Option<Symbol>, ToolError> {
        let spaced = given.replace([':', ','], " ");
        let words: Vec<&str> = spaced.split_whitespace().collect();
        let Some((&first, rest)) = words.split_first() else {
            return Ok(None);
        };
        let found = match rest.split_last() {
            None => None,
            Some((&last, middle)) => match alias(last) {
                Some(ch) => Some(([first].iter().chain(middle).copied().collect::<Vec<_>>().join(" "), ch)),
                None => alias(first).map(|ch| (rest.join(" "), ch)),
            },
        };
        match found {
            Some((font, ch)) => Ok(Some(Symbol { font, ch })),
            None => Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "{} is no symbol: give its font and the hex code Insert Symbol shows (20 to FF, or F020 \
                     to F0FF), e.g. \"Wingdings 2 F098\"",
                    repr_str(given)
                ),
                WayOut::one(Value::from("Wingdings 2 F098")),
            )
            .at(field.to_owned())),
        }
    }

    /// The `a:sym` it writes: its font, `charset="2"` where Office ships it as a symbol face.
    pub(crate) fn face(&self) -> SymbolFace {
        face_of(&self.font)
    }

    /// What a reply says about it, at `field`: a font with no symbol map here (written all the
    /// same), or a symbol font without that glyph (PowerPoint's empty box).
    pub(crate) fn note(&self, office: &Arc<OfficeTables>, field: &str) -> Option<String> {
        let code = u32::from(self.ch);
        match known_face(&self.font) {
            None => unknown_face_note(field, &self.font),
            Some(_) if office.has_symbol_code(&self.font, self.ch) == Some(false) => Some(format!(
                "{field}: {} has no glyph at U+{code:04X}: PowerPoint draws an empty box; check the code \
                 Insert Symbol shows",
                self.font
            )),
            Some(_) => None,
        }
    }
}

/// The `a:sym` `font` writes: `charset="2"` where Office ships it as a symbol face.
pub(crate) fn face_of(font: &str) -> SymbolFace {
    SymbolFace {
        symbol_charset: known_face(font).is_some(),
        typeface: font.to_owned(),
    }
}

/// What a reply says, at `field`, of `font` where it is no symbol face known here (written
/// all the same); `None` for a known one.
pub(crate) fn unknown_face_note(field: &str, font: &str) -> Option<String> {
    known_face(font).is_none().then(|| {
        format!(
            "{field}: {} is no symbol font known here ({}): written as asked; renders and \
             ppt_read_slides cannot say which glyphs its codes are",
            repr_str(font),
            FACES.join(", ")
        )
    })
}

/// The private-use alias (U+F020-U+F0FF) of a symbol code `ch` stands for: the code itself
/// (0x20-0xFF) or its alias; `None` for any other character.
pub(crate) fn alias_of(ch: char) -> Option<char> {
    code_of(ch).and_then(|code| char::from_u32(0xF000 + code))
}

/// The private-use alias `word` names: a hex code of 2 to 4 digits (with or without `U+` or
/// `0x`), or the alias itself.
fn alias(word: &str) -> Option<char> {
    let mut chars = word.chars();
    let point = match (chars.next(), chars.next()) {
        (Some(only), None) if ('\u{f020}'..='\u{f0ff}').contains(&only) => code_of(only),
        _ => {
            let hex = ["U+", "u+", "0x", "0X"]
                .iter()
                .find_map(|p| word.strip_prefix(p))
                .unwrap_or(word);
            (2..=4)
                .contains(&hex.len())
                .then(|| u32::from_str_radix(hex, 16).ok())
                .flatten()
                .and_then(char::from_u32)
                .and_then(code_of)
        }
    };
    point.and_then(|p| char::from_u32(0xF000 + p))
}

/// What `ch` in `font` is in Unicode, where it has an equivalent.
pub(crate) fn as_unicode(font: &str, ch: char) -> Option<String> {
    to_unicode(known_face(font)?, ch)
}

/// `paragraphs`' symbol runs (at `field`) made ready to write: each one's text its character,
/// an empty symbol dropped; a note where its font is unknown or lacks the glyph.
///
/// # Errors
/// [`Symbol::parse`]'s; `invalid_arguments` for a run holding a symbol and other text, its way
/// out the two runs that say it.
pub(crate) fn symbol_runs(
    paragraphs: &mut [Paragraph],
    office: &Arc<OfficeTables>,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<(), ToolError> {
    for (j, paragraph) in paragraphs.iter_mut().enumerate() {
        for (k, run) in paragraph.runs.iter_mut().enumerate() {
            let Some(given) = run.symbol.clone() else {
                continue;
            };
            let at = format!("{field}.paragraphs[{j}].runs[{k}]");
            let Some(symbol) = Symbol::parse(&given, &format!("{at}.symbol"))? else {
                run.symbol = None;
                continue;
            };
            if !run.text.is_empty() && run.text != symbol.ch.to_string() {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "a run holds a symbol or text, not both: give the symbol its own run with text \"\"",
                    WayOut::one(json!([{"text": "", "symbol": given}, {"text": run.text}])),
                )
                .at(format!("{at}.text")));
            }
            warnings.extend(symbol.note(office, &format!("{at}.symbol")));
            run.text = symbol.ch.to_string();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(given: &str) -> Option<(String, char)> {
        Symbol::parse(given, "s").ok().flatten().map(|s| (s.font, s.ch))
    }

    #[test]
    fn a_symbol_is_read_in_every_form_an_agent_sends() {
        let low = Some(("Wingdings 2".to_owned(), '\u{f098}'));
        for given in [
            "Wingdings 2 F098",
            "Wingdings 2 98",
            "wingdings 2: f098",
            "Wingdings 2, U+F098",
            "Wingdings 2 0x98",
            "Wingdings 2 \u{f098}",
            "F098 Wingdings 2",
            " 98  Wingdings 2 ",
        ] {
            let got = parsed(given).map(|(f, c)| (f.replace('w', "W"), c));
            assert_eq!(got, low, "{given}");
        }
        assert_eq!(parsed("Symbol 61"), Some(("Symbol".into(), '\u{f061}')));
        assert_eq!(Symbol::parse("  ", "s").ok(), Some(None));
        for given in [
            "Wingdings 2",
            "F098",
            "Wingdings 1F600",
            "Wingdings F120",
            "Wingdings E001",
            "Wingdings l",
        ] {
            let error = Symbol::parse(given, "s").err();
            assert!(error.is_some_and(|e| e.message().contains("F020 to F0FF")), "{given}");
        }
    }

    #[test]
    fn a_known_symbol_face_gets_its_charset_another_a_note() {
        let symbol = |given: &str| {
            Symbol::parse(given, "s")
                .ok()
                .flatten()
                .unwrap_or_else(|| unreachable!())
        };
        assert!(symbol("Wingdings 2 98").face().symbol_charset);
        assert!(!symbol("Segoe Fluent Icons 98").face().symbol_charset);
        assert_eq!(
            symbol("Wingdings 2 98").note(ooxml_fonts::testing::repo_office(), "s"),
            None
        );
        assert!(symbol("Segoe Fluent Icons 98")
            .note(ooxml_fonts::testing::repo_office(), "s")
            .is_some_and(|n| n.contains("no symbol font known")));
        assert!(symbol("Symbol 98")
            .note(ooxml_fonts::testing::repo_office(), "s")
            .is_some_and(|n| n.contains("empty box")));
        assert_eq!(as_unicode("Wingdings", '\u{f06c}').as_deref(), Some("\u{25cf}"));
    }
}
