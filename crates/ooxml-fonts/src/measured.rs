//! Owns: a measure table ([`OfficeFace`]) built at run time instead of measured from Office:
//! from the faces a family supplies by `(bold, italic)` slot -- a deck's embedded faces,
//! installed ones read in place -- ([`metrics_from_faces`], ooxml-common's
//! `fonts.embedded.metrics_from_faces`), and from the advances recorded for an absent
//! Symbol or Wingdings ([`recorded_symbol_metrics`], `text.symbol_fonts.recorded_font_metrics`).
//! Each is the table pptx2svg 0.3.10 measured with, number for number: every character the
//! face maps, the mean lower-case advance for one it does not, the legacy `kern` pairs by
//! character, a bold table from the bold cut rescaled to the upright's em; and, unlike 0.3.10,
//! italic and bold-italic tables from those cuts likewise (decision italic-advances-2026-12-16).
//! And the table of a family the font bundle lays out from its own files
//! ([`metrics_from_files`]: its `GPOS` pairs per glyph and its line gap, no legacy pairs).
//!
//! What a slide sets a file of the font package by instead is [`crate::on_slides`]'.
//!
//! Must not: decode a container (`crate::eot`), find a face, or measure a line.

use crate::cmap::read_cmap_ranked;
use crate::gpos::PairKerning;
use crate::kern::read_legacy_kern;
use crate::office::{CharPairs, Cut, CutRows, GlyphKerning, KernClasses, OfficeFace};
use crate::reach::of_file;
use crate::recorded::recorded_face;
use crate::symbols::code_of;
use crate::FontError;
use ooxml_base::Style;
use read_fonts::tables::{avar::Avar, fvar::Fvar, hvar::Hvar};
use read_fonts::types::{F2Dot14, Fixed, GlyphId, Tag};
use read_fonts::{FontData, FontRead};
use std::collections::{HashMap, HashSet};

/// The ideograph an East Asian advance is read from (`_CJK_PROBE`).
const CJK_PROBE: u32 = 0x7DE8;
/// The no-break space, which PowerPoint sets as the space.
const NO_BREAK_SPACE: char = '\u{a0}';

/// Python's `round`: to the nearest, a half to the even one.
fn round_even(v: f64) -> i64 {
    let r = v.round_ties_even();
    // a table's advances fit far inside i64
    #[allow(clippy::cast_possible_truncation)]
    let out = r as i64;
    out
}

fn be16(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at + 2)?.try_into().ok().map(u16::from_be_bytes)
}

fn be32(data: &[u8], at: usize) -> Option<usize> {
    let word: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
    usize::try_from(u32::from_be_bytes(word)).ok()
}

/// A font file's tables by tag, as 0.3.10's `read_tables` reads them: those of the face whose
/// table directory is at `at` (0 for a single font; a collection member's, whose tables'
/// offsets count from the file's start, as ooxml-common's `face_bytes` gathers them).
fn tables(data: &[u8], at: usize) -> Result<HashMap<[u8; 4], &[u8]>, FontError> {
    let bad = |m: &str| FontError::malformed("embedded", m);
    let face = data.get(at..).unwrap_or_default();
    if face.len() < 12 {
        return Err(bad("font file is too short to hold an offset table"));
    }
    let tag = face.get(..4).unwrap_or_default();
    if !matches!(tag, b"\x00\x01\x00\x00" | b"OTTO" | b"true" | b"typ1") {
        return Err(bad("not a single TrueType or OpenType face"));
    }
    let count = usize::from(be16(face, 4).unwrap_or(0));
    if 12 + 16 * count > face.len() {
        return Err(bad("font table directory runs past the end of the file"));
    }
    let mut out = HashMap::new();
    for i in 0..count {
        let entry = 12 + 16 * i;
        let name: [u8; 4] = face
            .get(entry..entry + 4)
            .and_then(|n| n.try_into().ok())
            .ok_or_else(|| bad("font table directory runs past the end of the file"))?;
        let table = be32(face, entry + 8)
            .zip(be32(face, entry + 12))
            .and_then(|(offset, length)| data.get(offset..offset.checked_add(length)?))
            .ok_or_else(|| bad("a table runs past the end of the file"))?;
        out.insert(name, table);
    }
    Ok(out)
}

/// One face as a measure table reads it (0.3.10's `read_sfnt`).
struct Read {
    units_per_em: u16,
    ascender: i16,
    descender: i16,
    fs_type: u16,
    /// Code point -> advance, every mapped glyph within `maxp.numGlyphs`.
    advances: HashMap<u32, u16>,
    /// Code point -> glyph, the whole map.
    cmap: HashMap<u32, u32>,
    kern: Option<Vec<u8>>,
    /// The `GPOS` table.
    gpos: Option<Vec<u8>>,
    line_gap: i16,
    variable: bool,
    /// How far it reaches as Windows reads it ([`crate::reach::of_file`]).
    reach: Option<(u32, u32)>,
}

/// A variable face's advances at a weight: its `HVAR` table and the weight's coordinates.
struct Varied<'a> {
    hvar: Hvar<'a>,
    coords: Vec<F2Dot14>,
}

impl<'a> Varied<'a> {
    /// `None` for a face that is not variable, has no weight axis or no `HVAR` table: its
    /// advances are the default instance's.
    fn at(tables: &HashMap<[u8; 4], &'a [u8]>, weight: u16) -> Option<Varied<'a>> {
        let fvar = Fvar::read(FontData::new(tables.get(b"fvar")?)).ok()?;
        let hvar = Hvar::read(FontData::new(tables.get(b"HVAR")?)).ok()?;
        let avar = tables.get(b"avar").and_then(|t| Avar::read(FontData::new(t)).ok());
        let mut coords = vec![F2Dot14::default(); fvar.axes().ok()?.len()];
        let at = [(Tag::new(b"wght"), Fixed::from_i32(i32::from(weight)))];
        fvar.user_to_normalized(avar.as_ref(), at, &mut coords);
        Some(Varied { hvar, coords })
    }

    fn advance(&self, glyph: u32, own: u16) -> u16 {
        let delta = self.hvar.advance_delta(GlyphId::new(glyph), &self.coords);
        let moved = f64::from(own) + delta.map_or(0.0, |d| d.to_f64());
        u16::try_from(round_even(moved)).unwrap_or(own)
    }
}

fn read(data: &[u8], at: usize, weight: Option<u16>) -> Result<Read, FontError> {
    let bad = |m: &str| FontError::malformed("embedded", m);
    let t = tables(data, at)?;
    let (Some(&head), Some(&hhea), Some(&maxp), Some(&hmtx)) =
        (t.get(b"head"), t.get(b"hhea"), t.get(b"maxp"), t.get(b"hmtx"))
    else {
        return Err(bad("font lacks head, hhea, maxp or hmtx"));
    };
    if head.len() < 54 {
        return Err(bad("head table is too short"));
    }
    let units_per_em = be16(head, 18).unwrap_or(0);
    if units_per_em == 0 {
        return Err(bad("head table declares unitsPerEm of 0"));
    }
    if hhea.len() < 36 {
        return Err(bad("hhea table is too short"));
    }
    let signed = |at: usize| i16::from_be_bytes(be16(hhea, at).unwrap_or(0).to_be_bytes());
    let (ascender, descender, line_gap) = (signed(4), signed(6), signed(8));
    let h_metrics = usize::from(be16(hhea, 34).unwrap_or(0));
    if maxp.len() < 6 {
        return Err(bad("maxp table is too short"));
    }
    let glyphs = u32::from(be16(maxp, 4).unwrap_or(0));
    let fs_type = t
        .get(b"OS/2")
        .filter(|o| o.len() >= 10)
        .and_then(|o| be16(o, 8))
        .unwrap_or(0);
    let cmap = t.get(b"cmap").map(|c| read_cmap_ranked(c)).unwrap_or_default();
    let per_glyph: Vec<u16> = (0..h_metrics.min(hmtx.len() / 4))
        .filter_map(|i| be16(hmtx, 4 * i))
        .collect();
    let mut advances = HashMap::new();
    if h_metrics > 0 && t.contains_key(b"cmap") {
        if let Some(&last) = per_glyph.last() {
            let varied = weight.and_then(|w| Varied::at(&t, w));
            for (&code, &glyph) in &cmap {
                if glyph < glyphs {
                    let own = per_glyph.get(glyph as usize).copied().unwrap_or(last);
                    advances.insert(code, varied.as_ref().map_or(own, |v| v.advance(glyph, own)));
                }
            }
        }
    }
    Ok(Read {
        units_per_em,
        ascender,
        descender,
        fs_type,
        advances,
        cmap,
        kern: t.get(b"kern").map(|k| k.to_vec()),
        gpos: t.get(b"GPOS").map(|g| g.to_vec()),
        line_gap,
        variable: t.contains_key(b"fvar"),
        reach: t.get(b"OS/2").and_then(|o| of_file(o, t.contains_key(b"fvar"))),
    })
}

/// The `fsType` of the face in `data` (0 where it has no OS/2 table).
///
/// # Errors
/// [`FontError`] where the face cannot be read.
pub fn face_fs_type(data: &[u8]) -> Result<u16, FontError> {
    read(data, 0, None).map(|r| r.fs_type)
}

/// Every character the face maps, the mean lower-case advance and the East Asian one.
fn widths(face: &Read) -> (HashMap<char, u32>, u32, u32) {
    let widths: HashMap<char, u32> = face
        .advances
        .iter()
        .filter_map(|(&code, &advance)| Some((char::from_u32(code)?, u32::from(advance))))
        .collect();
    let alphabet: Vec<u32> = ('a'..='z').filter_map(|c| widths.get(&c).copied()).collect();
    let default = if alphabet.is_empty() {
        u32::from(face.units_per_em) / 2
    } else {
        let sum: u32 = alphabet.iter().sum();
        u32::try_from(round_even(f64::from(sum) / alphabet.len() as f64)).unwrap_or(0)
    };
    let cjk = face
        .advances
        .get(&CJK_PROBE)
        .map_or(u32::from(face.units_per_em), |&a| u32::from(a));
    (widths, default, cjk)
}

/// A face's legacy `kern` pairs by character: every pair of characters whose glyphs it
/// kerns (0.3.10's `_legacy_pairs`); and those of its characters that PowerPoint for Windows
/// does not kern ([`unkerned`]), sorted.
fn legacy_pairs(face: &Read) -> (HashMap<(char, char), i32>, Vec<char>) {
    let mut out = HashMap::new();
    let Some(kern) = &face.kern else {
        return (out, Vec::new());
    };
    let mut by_glyph: HashMap<u32, Vec<char>> = HashMap::new();
    for (&code, &glyph) in &face.cmap {
        if let Some(ch) = char::from_u32(code) {
            by_glyph.entry(glyph).or_default().push(ch);
        }
    }
    let mut kerned = HashSet::new();
    for (&(left, right), &value) in &read_legacy_kern(kern) {
        if value == 0 {
            continue;
        }
        let glyphs = [u32::from(left), u32::from(right)];
        kerned.extend(glyphs);
        let [Some(firsts), Some(seconds)] = glyphs.map(|glyph| by_glyph.get(&glyph)) else {
            continue;
        };
        for &a in firsts {
            for &b in seconds {
                out.insert((a, b), i32::from(value));
            }
        }
    }
    let served = kerned.iter().filter_map(|glyph| by_glyph.get(glyph));
    let mut silent: Vec<char> = served.flat_map(|chars| unkerned(chars)).collect();
    silent.sort_unstable();
    (out, silent)
}

/// Of `served`, the characters one glyph serves, those PowerPoint for Windows does not kern: all
/// but the last, the highest code. Not counted: controls; U+00A0, which is set as the space and
/// kerns as it does; U+00AD, which never kerns (decision text-kerning-windows-2027-01-01; for the
/// measured tables `tools/extract_font_metrics.py` has the rule, `read_unkerned`).
fn unkerned(served: &[char]) -> Vec<char> {
    const SOFT_HYPHEN: char = '\u{ad}';
    let counts = |ch: char| !ch.is_control() && !matches!(ch, NO_BREAK_SPACE | SOFT_HYPHEN);
    let last = served.iter().copied().filter(|&ch| counts(ch)).max();
    let silent = |ch: char| match ch {
        SOFT_HYPHEN => true,
        NO_BREAK_SPACE => served.contains(&' ') && last != Some(' '),
        _ => counts(ch) && last != Some(ch),
    };
    served.iter().copied().filter(|&ch| silent(ch)).collect()
}

/// Which of a face's kern pairs a table built from it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// A deck's embedded faces and installed ones read in place, as pptx2svg 0.3.10 read
    /// them: each cut's legacy `kern` pairs by character, no line gap; and its `GPOS` pairs (a
    /// variable face's default instance's), which PowerPoint kerns a variable face by and a
    /// viewer every face: a static one's are not laid out with, and are what its drawing has to
    /// make up for (`ooxml_render`'s `text/eighths.rs`).
    InPlace,
    /// The font bundle's own files (decision from-file-faces-2026-12-17): each cut's `GPOS`
    /// `kern` feature per glyph, no legacy `kern` table, and the `hhea` line gap.
    Bundle,
    /// An application's own file of a face the font package has, or that a table measured from
    /// Office is of: [`Reading::InPlace`], with the `hhea` line gap those say.
    Supplied,
}

/// A face a family's table is built from: its `(bold, italic)` slot, its file, its table
/// directory's offset there (a collection's members are read in place), and the weight a
/// variable face is read at (`None`: as its file's default instance has it).
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// Its `(bold, italic)` slot.
    pub slot: (bool, bool),
    /// Its file.
    pub data: &'a [u8],
    /// Its table directory's offset.
    pub at: usize,
    /// The weight a variable face is read at.
    pub weight: Option<u16>,
}

fn whole<'a>(faces: &[((bool, bool), &'a [u8])]) -> Vec<Source<'a>> {
    let source = |&(slot, data)| Source {
        slot,
        data,
        at: 0,
        weight: None,
    };
    faces.iter().map(source).collect()
}

/// One family's measure table from its faces by `(bold, italic)` slot: the upright table
/// from the regular cut, else the italic, else the bold; the bold one from the bold cut,
/// else the bold italic, where that is not the upright's; the italic and bold italic ones
/// from those cuts, where they are not already the upright's or the bold's.
///
/// # Errors
/// [`FontError`] where no slot is given or a face cannot be read.
pub fn metrics_from_faces(name: &str, faces: &[((bool, bool), &[u8])]) -> Result<OfficeFace, FontError> {
    build(name, &whole(faces), Reading::InPlace)
}

/// [`metrics_from_faces`] of faces each read where it is ([`Source`]).
///
/// # Errors
/// [`FontError`] where no slot is given or a face cannot be read.
pub fn metrics_from_sources(name: &str, faces: &[Source<'_>]) -> Result<OfficeFace, FontError> {
    build(name, faces, Reading::InPlace)
}

/// [`metrics_from_sources`] of a family measured from an application's file in place of the font
/// package's or of a table measured from Office, its line gap with it.
///
/// # Errors
/// [`FontError`] where no slot is given or a face cannot be read.
pub(crate) fn metrics_supplied(name: &str, faces: &[Source<'_>]) -> Result<OfficeFace, FontError> {
    build(name, faces, Reading::Supplied)
}

/// The measure table of a family the font bundle lays out from its own files, one per
/// `(bold, italic)` slot ([`metrics_from_faces`]' slots): every character each cut maps at
/// its `hmtx` advance, the `hhea` line metrics, each cut's `GPOS` `kern` pairs per glyph and
/// no legacy `kern` table.
///
/// # Errors
/// [`FontError`] where no slot is given or a face cannot be read.
pub(crate) fn metrics_from_files(name: &str, faces: &[((bool, bool), &[u8])]) -> Result<OfficeFace, FontError> {
    build(name, &whole(faces), Reading::Bundle)
}

/// The `(bold, italic)` slots `style`'s rows of a table built from faces are read from, first to
/// last: of the faces there are, the first of these is the one whose numbers it has.
pub(crate) fn read_from(style: Style) -> &'static [(bool, bool); 4] {
    match (style.bold, style.italic) {
        (false, false) => &[(false, false), (false, true), (true, false), (true, true)],
        (true, false) => &[(true, false), (true, true), (false, false), (false, true)],
        (false, true) => &[(false, true), (false, false), (true, false), (true, true)],
        (true, true) => &[(true, true), (true, false), (false, true), (false, false)],
    }
}

fn build(name: &str, faces: &[Source<'_>], reading: Reading) -> Result<OfficeFace, FontError> {
    let slot = |order: &[(bool, bool)]| order.iter().find_map(|s| faces.iter().find(|f| f.slot == *s));
    let upright = slot(read_from(Style::REGULAR)).ok_or_else(|| FontError::malformed(name, "no face"))?;
    let bold = slot(&[(true, false), (true, true)]).filter(|f| f.slot != upright.slot);
    let italic = slot(&[(false, true)]).filter(|f| f.slot != upright.slot);
    let bold_italic = slot(&[(true, true)]).filter(|f| f.slot != upright.slot && bold.is_none_or(|b| b.slot != f.slot));
    let face = read(upright.data, upright.at, upright.weight)?;
    let mut out = OfficeFace {
        name: name.to_owned(),
        units_per_em: u32::from(face.units_per_em),
        ascender: i32::from(face.ascender),
        descender: i32::from(face.descender),
        line_gap: (reading != Reading::InPlace).then_some(i32::from(face.line_gap)),
        variable: face.variable,
        ..OfficeFace::default()
    };
    *out.rows_mut(Cut::Upright) = cut_rows(&face, face.units_per_em, reading);
    for (cut, found) in [(Cut::Bold, bold), (Cut::Italic, italic), (Cut::BoldItalic, bold_italic)] {
        if let Some(f) = found {
            *out.rows_mut(cut) = cut_rows(&read(f.data, f.at, f.weight)?, face.units_per_em, reading);
        }
    }
    if reading != Reading::Bundle {
        // a legacy table is the upright's where any cut has pairs (empty where only another
        // cut kerns), another cut's only where it has pairs of its own
        let any = out.cuts.iter().any(|rows| rows.legacy_kerning.is_some());
        let upright = out.rows_mut(Cut::Upright);
        if any && upright.legacy_kerning.is_none() {
            upright.legacy_kerning = Some(KernClasses::Pairs(HashMap::new()));
        }
    }
    Ok(out)
}

/// One cut's rows from `face`, rescaled to the table's em `units` where its own differs.
fn cut_rows(face: &Read, units: u16, reading: Reading) -> CutRows {
    let (widths, default_width, cjk_width) = self::widths(face);
    let scale = f64::from(units) / f64::from(face.units_per_em);
    let rescale = |v: i64| {
        if face.units_per_em == units {
            v
        } else {
            round_even(v as f64 * scale)
        }
    };
    let width = |v: u32| u32::try_from(rescale(i64::from(v))).unwrap_or(0);
    let hhea = (face.ascender.unsigned_abs(), face.descender.unsigned_abs());
    let (up, down) = face.reach.unwrap_or((hhea.0.into(), hhea.1.into()));
    let mut rows = CutRows {
        widths: widths.into_iter().map(|(k, v)| (k, width(v))).collect(),
        default_width: width(default_width),
        cjk_width: width(cjk_width),
        reach: Some((width(up), width(down))),
        ..CutRows::default()
    };
    if reading != Reading::Bundle {
        let (pairs, silent) = legacy_pairs(face);
        let pairs: CharPairs = pairs
            .into_iter()
            .map(|(k, v)| (k, i32::try_from(rescale(i64::from(v))).unwrap_or(0)))
            .collect();
        if !pairs.is_empty() {
            rows.legacy_kerning = Some(KernClasses::Pairs(pairs));
            rows.unkerned = silent;
        }
    }
    if let Some(pairs) = face.gpos.as_deref().and_then(PairKerning::new) {
        let glyphs = face
            .cmap
            .iter()
            .filter_map(|(&code, &glyph)| Some((char::from_u32(code)?, u16::try_from(glyph).ok()?)))
            .collect();
        rows.kerning = Some(KernClasses::Glyphs(GlyphKerning::new(glyphs, pairs, scale)));
    }
    rows
}

/// The measure table of an absent Symbol or Wingdings from the advances recorded from
/// Word's copy: every code at its glyph's advance under both its spellings (0x20-0xFF and
/// U+F020-U+F0FF), the mean advance for any other. `None` for a face nothing was recorded
/// for.
pub fn recorded_symbol_metrics(face: &str) -> Option<OfficeFace> {
    let recorded = recorded_face(face)?;
    let m = recorded.metrics;
    let mut points: Vec<(u32, u16)> = recorded.advances().collect();
    if points.is_empty() {
        return None;
    }
    points.sort_unstable();
    let mut widths = HashMap::new();
    for &(point, advance) in &points {
        let Some(code) = char::from_u32(point).and_then(code_of) else {
            continue;
        };
        for spelling in [code, 0xF000 + code] {
            if let Some(ch) = char::from_u32(spelling) {
                widths.entry(ch).or_insert(u32::from(advance));
            }
        }
    }
    let sum: u64 = points.iter().map(|&(_, a)| u64::from(a)).sum();
    let mean = round_even(sum as f64 / points.len() as f64);
    Some(OfficeFace {
        name: face.to_owned(),
        units_per_em: u32::from(m.units_per_em),
        ascender: m.ascent,
        descender: -m.descent,
        line_gap: Some(m.line_gap),
        cuts: [
            CutRows {
                widths,
                default_width: u32::try_from(mean).unwrap_or(0),
                cjk_width: u32::from(m.units_per_em),
                ..CutRows::default()
            },
            CutRows::default(),
            CutRows::default(),
            CutRows::default(),
        ],
        ..OfficeFace::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::office::KerningSource;

    /// What PowerPoint for Windows kerns where a glyph serves several characters, measured
    /// (powerpoint/observations/windows/kerning.json): the highest code alone.
    #[test]
    fn of_the_characters_a_glyph_serves_the_last_kerns() {
        let silent = |served: &str| {
            let mut out = unkerned(&served.chars().collect::<Vec<_>>());
            out.sort_unstable();
            out.into_iter().collect::<String>()
        };
        for (served, expected) in [
            ("A", ""),
            ("aA", "A"),                                        // Castellar: capitals and small letters
            ("J\u{408}", "J"),                                  // Segoe Pro: Latin and Cyrillic
            ("\u{2012}-\u{2011}\u{2010}", "-\u{2010}\u{2011}"), // Meiryo UI
            ("\u{21a}\u{162}", "\u{162}"),                      // Candara: comma and cedilla
            (" \u{a0}", ""),                                    // Arial: the space kerns, and as it the no-break space
            (" \u{7f}", ""),
            ("-\u{ad}", "\u{ad}"), // Arial: the hyphen kerns, the soft one never
            ("-\u{ad}\u{2010}", "-\u{ad}"),
            ("\u{ad}\u{2212}", "\u{ad}"),
        ] {
            assert_eq!(silent(served), expected, "{served:?}");
        }
    }

    /// A file read at run time is kerned on a slide by that rule, from its own character map, and
    /// in Word by every pair.
    #[test]
    fn a_files_shared_glyphs_kern_as_on_windows_on_slides_alone() {
        // one horizontal subtable: glyphs 1 2 by -100, 1 3 by -50
        let pairs: [u16; 6] = [1, 2, 100_u16.wrapping_neg(), 1, 3, 50_u16.wrapping_neg()];
        let table = [&[0, 1, 0, 26, 1, 2, 0, 0, 0][..], &pairs].concat();
        let face = Read {
            units_per_em: 1000,
            ascender: 800,
            descender: -200,
            fs_type: 0,
            advances: HashMap::from([(0x54, 600)]),
            cmap: HashMap::from([(0x54, 1), (0x56, 2), (0x2d, 3), (0xad, 3), (0x2010, 3)]),
            kern: Some(table.into_iter().flat_map(u16::to_be_bytes).collect()),
            gpos: None,
            line_gap: 0,
            variable: false,
            reach: None,
        };
        let mut office = OfficeFace::default();
        *office.rows_mut(Cut::Upright) = cut_rows(&face, 1000, Reading::InPlace);
        for (right, slides, word) in [
            ('V', -100, -100),
            ('-', 0, -50),
            ('\u{ad}', 0, -50),
            ('\u{2010}', -50, -50),
        ] {
            let kern = |source| office.kern_from(source, 'T', right, Style::REGULAR);
            assert_eq!(kern(KerningSource::POWERPOINT), slides, "{right:?}");
            assert_eq!(kern(KerningSource::WORD), word, "{right:?}");
        }
    }
}
