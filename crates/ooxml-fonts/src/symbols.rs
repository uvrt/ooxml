//! Owns: text in a Microsoft symbol face drawn without the face (ooxml-common's
//! `text.symbol_fonts`): which families are symbol faces ([`symbol_face`]), what each of
//! their codes stands for in Unicode ([`to_unicode`], from `data/symbol-maps.tsv`, which
//! `data/generate.py` writes from `tools/office-tables`: Unicode's own identification of
//! every glyph, under the measured drawing preferences), a text translated
//! ([`translate`]), the families that draw the result ([`FALLBACK_FAMILIES`]), where the face
//! itself draws each code ([`ink`], from `data/symbol-boxes.tsv`, measured by
//! `tools/extract_symbol_boxes.py`), where PowerPoint draws a symbol of a face it falls back to
//! ([`fallback_ink`], from `data/fallback-boxes.tsv`, read off its slides), and whether
//! Office's copy of a face has a code's glyph (`has_symbol_code`, asked through
//! [`crate::OfficeTables::has_symbol_code`]).
//!
//! Office writes a symbol either as the code itself (0x20-0xFF, PowerPoint's bullets and
//! runs) or as its private-use alias U+F020-U+F0FF (Word's `w:sym` and bullets); both mean
//! the same glyph.
//!
//! Must not: decide whether a face is drawn this way (a renderer maps only a face the
//! drawing has no copy of), or hold a table written by hand.

use crate::office::OfficeFace;
use ooxml_base::Style;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Faces that draw what [`to_unicode`] returns, best first: Windows', macOS' (Apple
/// Symbols, and Zapf Dingbats for the Dingbats block), then the open families a server is
/// likely to have (ooxml-common's `FALLBACK_FAMILIES`).
pub const FALLBACK_FAMILIES: [&str; 7] = [
    "Segoe UI Symbol",
    "Apple Symbols",
    "Zapf Dingbats",
    "Noto Sans Symbols 2",
    "Noto Sans Symbols",
    "DejaVu Sans",
    "Symbola",
];

#[derive(Default)]
struct Tables {
    /// A face's key (no spaces, lower case) to its table's name.
    faces: HashMap<String, String>,
    /// A table's code to code point.
    maps: HashMap<String, HashMap<u32, u32>>,
    /// A table's code to the text drawn in its place, where preferred.
    preferred: HashMap<String, HashMap<u32, String>>,
}

fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text, 16).ok()
}

fn pairs(field: &str) -> impl Iterator<Item = (u32, &str)> {
    field.split(' ').filter_map(|pair| {
        let (code, value) = pair.split_once(':')?;
        Some((hex(code)?, value))
    })
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut out = Tables::default();
        for line in include_str!("../data/symbol-maps.tsv").lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let [kind, name, value] = fields.as_slice() else {
                continue;
            };
            match *kind {
                "face" => {
                    out.faces.insert((*name).to_owned(), (*value).to_owned());
                }
                "map" => {
                    let map = pairs(value).filter_map(|(c, p)| Some((c, hex(p)?))).collect();
                    out.maps.insert((*name).to_owned(), map);
                }
                "preferred" => {
                    let map = pairs(value)
                        .filter_map(|(c, points)| {
                            let text: Option<String> =
                                points.split('+').map(|p| hex(p).and_then(char::from_u32)).collect();
                            Some((c, text?))
                        })
                        .collect();
                    out.preferred.insert((*name).to_owned(), map);
                }
                _ => {}
            }
        }
        out
    })
}

/// The table name of `family` when it names a symbol face (`"Wingdings 2"` is
/// `"wingdings 2"`), else `None`.
pub fn symbol_face(family: &str) -> Option<&'static str> {
    let key: String = family.split_whitespace().collect::<String>().to_lowercase();
    tables().faces.get(&key).map(String::as_str)
}

/// The face's code (0x20-0xFF) `ch` stands for: itself, or its private-use alias.
pub fn code_of(ch: char) -> Option<u32> {
    let mut point = u32::from(ch);
    if (0xF020..=0xF0FF).contains(&point) {
        point -= 0xF000;
    }
    (0x20..=0xFF).contains(&point).then_some(point)
}

/// What `ch` in symbol face `face` (a [`symbol_face`] name) is, as Unicode text, or `None`
/// where the glyph has no equivalent.
pub fn to_unicode(face: &str, ch: char) -> Option<String> {
    let code = code_of(ch)?;
    let tables = tables();
    if let Some(text) = tables.preferred.get(face).and_then(|m| m.get(&code)) {
        return Some(text.clone());
    }
    let point = tables.maps.get(face)?.get(&code)?;
    char::from_u32(*point).map(String::from)
}

/// The box of what a glyph draws, in ems from its pen on the baseline, y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkBox {
    /// Its left edge.
    pub left: f64,
    /// Its lower edge.
    pub bottom: f64,
    /// Its right edge.
    pub right: f64,
    /// Its upper edge.
    pub top: f64,
}

/// Each face's codes and their boxes.
fn boxes() -> &'static HashMap<&'static str, HashMap<u32, InkBox>> {
    static BOXES: OnceLock<HashMap<&'static str, HashMap<u32, InkBox>>> = OnceLock::new();
    BOXES.get_or_init(|| {
        let rows = include_str!("../data/symbol-boxes.tsv").lines();
        rows.filter_map(|row| row.split_once('\t'))
            .map(|(face, cells)| {
                (
                    face,
                    pairs(cells)
                        .filter_map(|(c, edges)| Some((c, ink_box(edges)?)))
                        .collect(),
                )
            })
            .collect()
    })
}

/// `left,bottom,right,top`, thousandths of an em.
fn ink_box(edges: &str) -> Option<InkBox> {
    let mut edges = edges.split(',').map(|v| v.parse::<f64>().ok().map(|v| v / 1000.0));
    let mut next = || edges.next().flatten();
    Some(InkBox {
        left: next()?,
        bottom: next()?,
        right: next()?,
        top: next()?,
    })
}

/// Where symbol face `face` (a [`symbol_face`] name) draws `ch`; `None` where it draws nothing or
/// [`to_unicode`] has no equivalent.
#[must_use]
pub fn ink(face: &str, ch: char) -> Option<InkBox> {
    boxes().get(face)?.get(&code_of(ch)?).copied()
}

/// Where PowerPoint draws `ch` in `face`, a face it falls back to, upright; `None` where that is not
/// measured.
#[must_use]
pub fn fallback_ink(face: &str, ch: char) -> Option<InkBox> {
    let rows = include_str!("../data/fallback-boxes.tsv").lines();
    rows.filter_map(|row| row.split_once('\t'))
        .filter(|(name, _)| *name == face)
        .flat_map(|(_, cells)| cells.split(' '))
        .find_map(|cell| {
            let (span, edges) = cell.split_once(':')?;
            let (first, last) = span.split_once('-').unwrap_or((span, span));
            (hex(first)?..=hex(last)?)
                .contains(&u32::from(ch))
                .then(|| ink_box(edges))?
        })
}

/// `text` in `face` as the Unicode it stands for, and the characters that have no
/// equivalent (left as they are). Characters outside the face's codes pass through.
pub fn translate(face: &str, text: &str) -> (String, String) {
    let mut out = String::with_capacity(text.len());
    let mut unmapped = String::new();
    for ch in text.chars() {
        if ch == '\n' || ch == '\t' {
            out.push(ch);
            continue;
        }
        match to_unicode(face, ch) {
            Some(mapped) => out.push_str(&mapped),
            None => {
                if code_of(ch).is_some() && ch != ' ' {
                    unmapped.push(ch);
                }
                out.push(ch);
            }
        }
    }
    (out, unmapped)
}

/// Whether the face `family` names has a glyph for `ch`, a symbol code's private-use alias
/// (U+F020-U+F0FF): a symbol face ([`symbol_face`]) where its map identifies the code or
/// Office's table of it measures it, any other face where
/// Office's table of it (its own, its cut's, else its substitute's) measures the alias --
/// Office's text faces have none. `None` where `ch` is no such alias or nothing answers for
/// the face. `table`: a family's Office table, its own, its cut's, else its substitute's.
pub(crate) fn has_symbol_code<'t>(
    family: &str,
    ch: char,
    table: impl Fn(&str) -> Option<&'t OfficeFace>,
) -> Option<bool> {
    let point = code_of(ch)?;
    let code = char::from_u32(point)?;
    if code == ch {
        return None;
    }
    if let Some(face) = symbol_face(family) {
        let tables = tables();
        let mapped = |m: &HashMap<String, HashMap<u32, u32>>| m.get(face).is_some_and(|m| m.contains_key(&point));
        let preferred = tables.preferred.get(face).is_some_and(|m| m.contains_key(&point));
        if mapped(&tables.maps) || preferred {
            return Some(true);
        }
    }
    let table = table(family)?;
    Some(table.advance(ch, Style::REGULAR).is_some() || table.advance(code, Style::REGULAR).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_face_is_found_without_spaces_or_case() {
        assert_eq!(symbol_face("Wingdings 2"), Some("wingdings 2"));
        assert_eq!(symbol_face("SYMBOL"), Some("symbol"));
        assert_eq!(symbol_face("Calibri"), None);
    }

    #[test]
    fn codes_and_their_aliases_mean_one_glyph() {
        assert_eq!(to_unicode("wingdings", 'l').as_deref(), Some("\u{25cf}"));
        assert_eq!(to_unicode("wingdings", '\u{f06c}').as_deref(), Some("\u{25cf}"));
        assert_eq!(to_unicode("symbol", 'a').as_deref(), Some("\u{3b1}"));
        let (text, unmapped) = translate("wingdings", "\u{fc}\t");
        assert_eq!((text.as_str(), unmapped.as_str()), ("\u{2713}\t", ""));
    }

    /// `powerpoint/observations/symbol-widths.json`: how large, and how high above the baseline,
    /// PowerPoint draws a square, a tick, a small square and a bullet, to its half pixel (0.0125 em).
    #[test]
    fn a_symbols_box_is_the_one_powerpoint_draws() {
        let drawn = [
            ("wingdings", '\u{f06e}', [0.586, 0.586, 0.075]),
            ("wingdings", 'ü', [0.683, 0.645, 0.129]),
            ("wingdings", '\u{f0a7}', [0.294, 0.296, 0.22]),
            ("symbol", '\u{f0b7}', [0.362, 0.364, 0.107]),
        ];
        for (face, ch, powerpoint) in drawn {
            let ink = ink(face, ch).unwrap();
            let ours = [ink.right - ink.left, ink.top - ink.bottom, ink.bottom];
            for (a, b) in ours.into_iter().zip(powerpoint) {
                assert!(
                    (a - b).abs() < 0.0125,
                    "{face} {ch:?}: {ours:?}, PowerPoint {powerpoint:?}"
                );
            }
        }
        assert_eq!(ink("wingdings", ' '), None);
        assert_eq!(ink("calibri", 'n'), None);
        // every code that is drawn as another character, but for a few that draw nothing
        for (face, map) in &tables().maps {
            let without = map
                .keys()
                .filter(|code| !boxes()[face.as_str()].contains_key(code))
                .count();
            assert!(without <= 3, "{face}: {without}");
        }
    }

    #[test]
    fn a_range_of_symbols_has_one_box() {
        let found = fallback_ink("Cambria Math", '①').unwrap();
        assert_eq!((found.left, found.top), (0.049, 0.889));
        assert_eq!(fallback_ink("Cambria Math", '⑳'), Some(found));
        assert_eq!(fallback_ink("Cambria Math", '㉑'), None);
        assert_eq!(fallback_ink("MS Gothic", '│'), None);
    }

    /// `powerpoint/observations/symbol-font.json`: Wingdings 2 draws U+F098, Symbol and
    /// Calibri do not; a character that is no code's alias is not answered.
    #[test]
    fn a_face_has_a_symbol_code_where_its_office_table_lists_it() {
        let has_symbol_code = |family: &str, ch: char| {
            super::has_symbol_code(family, ch, |f| {
                crate::office::office_own_face(f)
                    .or_else(|| crate::office::office_cut(f))
                    .or_else(|| crate::office::office_metrics_for(f))
            })
        };
        assert_eq!(has_symbol_code("Wingdings 2", '\u{f098}'), Some(true));
        assert_eq!(has_symbol_code("Wingdings", '\u{f0fc}'), Some(true));
        assert_eq!(has_symbol_code("Symbol", '\u{f098}'), Some(false));
        assert_eq!(has_symbol_code("Calibri", '\u{f098}'), Some(false));
        assert_eq!(has_symbol_code("Nosuch Probe Symbols", '\u{f098}'), None);
        assert_eq!(has_symbol_code("Calibri", 'A'), None);
    }
}
