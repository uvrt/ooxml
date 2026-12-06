//! Owns: a measure table ([`OfficeFace`]) built at run time instead of measured from Office:
//! from the faces a family supplies by `(bold, italic)` slot -- a deck's embedded faces,
//! installed ones read in place -- ([`metrics_from_faces`], ooxml-common's
//! `fonts.embedded.metrics_from_faces`), and from the advances recorded for an absent
//! Symbol or Wingdings ([`recorded_symbol_metrics`], `text.symbol_fonts.recorded_font_metrics`).
//! Each is the table pptx2svg 0.3.10 measured with, number for number: every character the
//! face maps, the mean lower-case advance for one it does not, the legacy `kern` pairs by
//! character, a bold table from the bold cut rescaled to the upright's em.
//!
//! Must not: decode a container (`crate::eot`), find a face, or measure a line.

use crate::cmap::read_cmap_ranked;
use crate::kern::read_legacy_kern;
use crate::office::{KernClasses, OfficeFace};
use crate::recorded::recorded_face;
use crate::symbols::code_of;
use crate::FontError;
use std::collections::HashMap;

/// The ideograph an East Asian advance is read from (`_CJK_PROBE`).
const CJK_PROBE: u32 = 0x7DE8;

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
    variable: bool,
}

fn read(data: &[u8], at: usize) -> Result<Read, FontError> {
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
    let (ascender, descender) = (signed(4), signed(6));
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
            for (&code, &glyph) in &cmap {
                if glyph < glyphs {
                    advances.insert(code, per_glyph.get(glyph as usize).copied().unwrap_or(last));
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
        variable: t.contains_key(b"fvar"),
    })
}

/// The `fsType` of the face in `data` (0 where it has no OS/2 table).
///
/// # Errors
/// [`FontError`] where the face cannot be read.
pub fn face_fs_type(data: &[u8]) -> Result<u16, FontError> {
    read(data, 0).map(|r| r.fs_type)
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
/// kerns (0.3.10's `_legacy_pairs`).
fn legacy_pairs(face: &Read) -> HashMap<(char, char), i32> {
    let Some(kern) = &face.kern else {
        return HashMap::new();
    };
    if face.cmap.is_empty() {
        return HashMap::new();
    }
    let glyph_pairs = read_legacy_kern(kern);
    let mut by_glyph: HashMap<u32, Vec<char>> = HashMap::new();
    for (&code, &glyph) in &face.cmap {
        if let Some(ch) = char::from_u32(code) {
            by_glyph.entry(glyph).or_default().push(ch);
        }
    }
    let mut out = HashMap::new();
    for (&(left, right), &value) in &glyph_pairs {
        if value == 0 {
            continue;
        }
        let (Some(firsts), Some(seconds)) = (by_glyph.get(&u32::from(left)), by_glyph.get(&u32::from(right))) else {
            continue;
        };
        for &a in firsts {
            for &b in seconds {
                out.insert((a, b), i32::from(value));
            }
        }
    }
    out
}

fn scaled<K: std::hash::Hash + Eq>(map: HashMap<K, i64>, scale: f64) -> HashMap<K, i64> {
    map.into_iter()
        .map(|(k, v)| (k, round_even(v as f64 * scale)))
        .collect()
}

/// One family's measure table from its faces by `(bold, italic)` slot: the upright table
/// from the regular cut, else the italic, else the bold; the bold one from the bold cut,
/// else the bold italic, where that is not the upright's.
///
/// # Errors
/// [`FontError`] where no slot is given or the upright or bold face cannot be read.
pub fn metrics_from_faces(name: &str, faces: &[((bool, bool), &[u8])]) -> Result<OfficeFace, FontError> {
    let faces: Vec<((bool, bool), &[u8], usize)> = faces.iter().map(|(slot, data)| (*slot, *data, 0)).collect();
    metrics_from_faces_at(name, &faces)
}

/// [`metrics_from_faces`] of faces each read from its file at its table directory's offset
/// (`(slot, file, offset)`): a collection's members read in place.
///
/// # Errors
/// [`FontError`] where no slot is given or the upright or bold face cannot be read.
pub fn metrics_from_faces_at(name: &str, faces: &[((bool, bool), &[u8], usize)]) -> Result<OfficeFace, FontError> {
    let slot = |order: &[(bool, bool)]| order.iter().find_map(|s| faces.iter().find(|(k, _, _)| k == s));
    let (upright_slot, upright, upright_at) = slot(&[(false, false), (false, true), (true, false), (true, true)])
        .ok_or_else(|| FontError::malformed(name, "no face"))?;
    let bold = slot(&[(true, false), (true, true)]).filter(|(k, _, _)| k != upright_slot);
    let face = read(upright, *upright_at)?;
    let (widths, default_width, cjk_width) = self::widths(&face);
    let mut out = OfficeFace {
        name: name.to_owned(),
        units_per_em: u32::from(face.units_per_em),
        ascender: i32::from(face.ascender),
        descender: i32::from(face.descender),
        default_width,
        cjk_width,
        variable: face.variable,
        widths,
        ..OfficeFace::default()
    };
    let pairs = legacy_pairs(&face);
    let mut bold_pairs = HashMap::new();
    if let Some((_, bytes, at)) = bold {
        let bold_face = read(bytes, *at)?;
        let (bold_widths, bold_default, bold_cjk) = self::widths(&bold_face);
        let as_i64 = |m: HashMap<char, u32>| m.into_iter().map(|(k, v)| (k, i64::from(v))).collect();
        let mut w: HashMap<char, i64> = as_i64(bold_widths);
        let (mut d, mut c) = (i64::from(bold_default), i64::from(bold_cjk));
        let mut p: HashMap<(char, char), i64> = legacy_pairs(&bold_face)
            .into_iter()
            .map(|(k, v)| (k, i64::from(v)))
            .collect();
        if bold_face.units_per_em != face.units_per_em {
            let scale = f64::from(face.units_per_em) / f64::from(bold_face.units_per_em);
            w = scaled(w, scale);
            d = round_even(d as f64 * scale);
            c = round_even(c as f64 * scale);
            p = scaled(p, scale);
        }
        out.bold_widths = w.into_iter().map(|(k, v)| (k, u32::try_from(v).unwrap_or(0))).collect();
        out.bold_default_width = u32::try_from(d).unwrap_or(0);
        out.bold_cjk_width = u32::try_from(c).unwrap_or(0);
        bold_pairs = p.into_iter().map(|(k, v)| (k, i32::try_from(v).unwrap_or(0))).collect();
    }
    if !pairs.is_empty() || !bold_pairs.is_empty() {
        out.legacy_kerning = Some(KernClasses::of_pairs(pairs));
        if !bold_pairs.is_empty() {
            out.legacy_bold_kerning = Some(KernClasses::of_pairs(bold_pairs));
        }
    }
    Ok(out)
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
        default_width: u32::try_from(mean).unwrap_or(0),
        cjk_width: u32::from(m.units_per_em),
        widths,
        ..OfficeFace::default()
    })
}
