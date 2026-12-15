//! Owns: a symbol font's character as the deck's writing tools take it (`symbol: {font, char}`,
//! round 66 T2; symbol-write-2026-12-15): its code read from what an agent sends
//! ([`symbol_char`]: `F098`, `98`, `U+F098`, or the character itself), stored as Insert Symbol
//! stores it -- the code's private-use alias U+F020-U+F0FF in a run whose `a:sym` names the face
//! (`powerpoint/observations/symbol-font.json`: PowerPoint draws such a character in the run's
//! symbol face and only there) -- with `charset="2"` for the symbol faces Office ships
//! ([`symbol_face`]); a text spec's symbol runs made ready to write ([`symbol_runs`]).
//!
//! Must not: write DrawingML (`ooxml_drawingml::text_format::format_run` does), or decide a
//! symbol face's glyphs (`ooxml_fonts::symbols` does).

use crate::args::{Paragraph, Symbol};
use ooxml_drawingml::text_format::SymbolFace;
use ooxml_fonts::symbols::{code_of, has_symbol_code, symbol_face as known_face, to_unicode};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};

/// The symbol faces Office ships, as a refusal offers them.
const FACES: [&str; 5] = ["Wingdings", "Wingdings 2", "Wingdings 3", "Webdings", "Symbol"];

/// Whether `given` is a placeholder strict mode fills in (`{font: "", char: ""}`): no symbol.
pub(crate) fn is_placeholder(given: &Symbol) -> bool {
    given.font.trim().is_empty() && given.code.trim().is_empty()
}

/// The character `given` stands for: its code's private-use alias (U+F020-U+F0FF), from a
/// hex code (`F098`, `98`, with or without `U+` or `0x`) or the character itself (`l`, or its
/// alias).
///
/// # Errors
/// `invalid_arguments` at `field` for an empty font, or a char that is no symbol code: the
/// forms a char takes as the way out.
pub(crate) fn symbol_char(given: &Symbol, field: &str) -> Result<char, ToolError> {
    if given.font.trim().is_empty() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "a symbol needs its font: the symbol font the character is drawn in",
            WayOut::names(FACES).unwrap_or_else(|| WayOut::one(Value::from(FACES[0]))),
        )
        .at(format!("{field}.font")));
    }
    let code = given.code.trim();
    let mut chars = code.chars();
    let point = match (chars.next(), chars.next()) {
        (Some(only), None) => code_of(only),
        _ => {
            let hex = ["U+", "u+", "0x", "0X"]
                .iter()
                .find_map(|p| code.strip_prefix(p))
                .unwrap_or(code);
            u32::from_str_radix(hex, 16)
                .ok()
                .and_then(char::from_u32)
                .filter(|_| (2..=4).contains(&hex.len()))
                .and_then(code_of)
        }
    };
    point.and_then(|p| char::from_u32(0xF000 + p)).ok_or_else(|| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "{} is no symbol code: give the hex code Insert Symbol shows (20 to FF, or F020 to F0FF)",
                ooxml_base::pyfmt::repr_str(code)
            ),
            WayOut::names(["F098", "98"]).unwrap_or_else(|| WayOut::one(Value::from("F098"))),
        )
        .at(format!("{field}.char"))
    })
}

/// The `a:sym` `given` writes: its font, `charset="2"` where Office ships it as a symbol face.
pub(crate) fn symbol_face(given: &Symbol) -> SymbolFace {
    let typeface = given.font.trim().to_owned();
    SymbolFace {
        symbol_charset: known_face(&typeface).is_some(),
        typeface,
    }
}

/// What a reply says about `ch` in `given`'s font, at `field`: a font with no symbol map here
/// (written all the same), or a symbol font without that glyph (PowerPoint's empty box).
pub(crate) fn symbol_note(given: &Symbol, ch: char, field: &str) -> Option<String> {
    let font = given.font.trim();
    let code = u32::from(ch);
    match known_face(font) {
        None => Some(format!(
            "{field}: {} is no symbol font known here ({}): written as asked; renders and \
             ppt_read_slides cannot say which glyph U+{code:04X} is",
            ooxml_base::pyfmt::repr_str(font),
            FACES.join(", ")
        )),
        Some(_) if has_symbol_code(font, ch) == Some(false) => Some(format!(
            "{field}: {font} has no glyph at U+{code:04X}: PowerPoint draws an empty box; check the code \
             Insert Symbol shows"
        )),
        Some(_) => None,
    }
}

/// What `ch` in `font` is in Unicode, where it has an equivalent.
pub(crate) fn as_unicode(font: &str, ch: char) -> Option<String> {
    to_unicode(known_face(font)?, ch)
}

/// `paragraphs`' symbol runs (at `field`) made ready to write: each one's text its
/// character, a placeholder symbol dropped; a note where its font is unknown or lacks the glyph.
///
/// # Errors
/// [`symbol_char`]'s; `invalid_arguments` for a run holding a symbol and other text, its way out
/// the two runs that say it.
pub(crate) fn symbol_runs(
    paragraphs: &mut [Paragraph],
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<(), ToolError> {
    for (j, paragraph) in paragraphs.iter_mut().enumerate() {
        for (k, run) in paragraph.runs.iter_mut().enumerate() {
            let Some(given) = run.symbol.clone() else {
                continue;
            };
            if is_placeholder(&given) {
                run.symbol = None;
                continue;
            }
            let at = format!("{field}.paragraphs[{j}].runs[{k}]");
            let ch = symbol_char(&given, &format!("{at}.symbol"))?;
            if !run.text.is_empty() && run.text != ch.to_string() {
                let symbol = json!({"font": given.font, "char": given.code});
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "a run holds a symbol or text, not both: give the symbol its own run with text \"\"",
                    WayOut::one(json!([{"text": "", "symbol": symbol}, {"text": run.text}])),
                )
                .at(format!("{at}.text")));
            }
            warnings.extend(symbol_note(&given, ch, &format!("{at}.symbol")));
            run.text = ch.to_string();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(font: &str, code: &str) -> Symbol {
        Symbol {
            font: font.into(),
            code: code.into(),
        }
    }

    #[test]
    fn a_char_is_read_in_every_form_an_agent_sends() {
        for code in ["F098", "98", "f098", "U+F098", "0x98", "\u{f098}"] {
            assert_eq!(
                symbol_char(&symbol("Wingdings 2", code), "s").ok(),
                Some('\u{f098}'),
                "{code}"
            );
        }
        assert_eq!(symbol_char(&symbol("Wingdings", "l"), "s").ok(), Some('\u{f06c}'));
        for code in ["", "1F600", "F120", "zz", "E001"] {
            let error = symbol_char(&symbol("Wingdings", code), "s").err();
            assert!(error.is_some_and(|e| e.message().contains("F020 to F0FF")), "{code}");
        }
        assert!(symbol_char(&symbol("", "98"), "s").is_err());
    }

    #[test]
    fn a_known_symbol_face_gets_its_charset_another_a_note() {
        assert!(symbol_face(&symbol("Wingdings 2", "98")).symbol_charset);
        assert!(!symbol_face(&symbol("Segoe Fluent Icons", "98")).symbol_charset);
        assert_eq!(symbol_note(&symbol("Wingdings 2", "98"), '\u{f098}', "s"), None);
        let unknown = symbol_note(&symbol("Segoe Fluent Icons", "98"), '\u{f098}', "s");
        assert!(unknown.is_some_and(|n| n.contains("no symbol font known")));
        let missing = symbol_note(&symbol("Symbol", "98"), '\u{f098}', "s");
        assert!(missing.is_some_and(|n| n.contains("empty box")));
        assert_eq!(as_unicode("Wingdings", '\u{f06c}').as_deref(), Some("\u{25cf}"));
    }
}
