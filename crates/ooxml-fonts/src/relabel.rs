//! Owns: a document's embedded face relabelled to the family and slot the document assigns
//! it ([`relabel`]), as ooxml-common 0.3.10's `sfnt.relabel` relabels it, byte for byte: the
//! `name` table's family, subfamily, unique id, full and PostScript names rewritten (Windows
//! Unicode and Macintosh Roman records) and its typographic family and subfamily dropped,
//! `OS/2`'s weight class and selection bits and `head`'s style bits set to the slot's, the
//! file written again with its tables in tag order and its checksums.
//!
//! A deck's `<p:embeddedFont><p:font typeface="X"/><p:bold r:id="Y"/>` says Y is the bold
//! cut of X; the file behind Y need not agree (a "Poppins Medium" cut that names itself
//! "Poppins" at weight 500), and a drawing that asks for X finds it only under the deck's
//! label. The measure tables are made from the file as decoded, so what measures is what draws.
//!
//! Must not: change a glyph, a metric or any other table, or write the result anywhere.

use crate::error::FontError;

const FAMILY: u16 = 1;
const SUBFAMILY: u16 = 2;
const UNIQUE_ID: u16 = 3;
const FULL: u16 = 4;
const POSTSCRIPT: u16 = 6;
const TYPOGRAPHIC_FAMILY: u16 = 16;
const TYPOGRAPHIC_SUBFAMILY: u16 = 17;

/// Macintosh Roman's characters from 0x80 on.
const MAC_ROMAN_HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{A0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›\u{FB01}\u{FB02}‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{F8FF}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// The style name of a slot.
fn style_name(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn put_u16(data: &mut [u8], at: usize, value: u16) {
    if let Some(slot) = data.get_mut(at..at + 2) {
        slot.copy_from_slice(&value.to_be_bytes());
    }
}

/// A face's tables: each tag and its bytes.
pub(crate) type Tables = Vec<([u8; 4], Vec<u8>)>;

/// A face's tables by tag, in its directory's order (a tag listed twice keeps its first
/// place and its last bytes, as a Python dict does).
pub(crate) fn read_tables(data: &[u8]) -> Result<Tables, FontError> {
    let bad = |why: &str| FontError::malformed("embedded face", why);
    let tag = data.get(..4).ok_or_else(|| bad("too short to hold an offset table"))?;
    if data.len() < 12 {
        return Err(bad("too short to hold an offset table"));
    }
    if ![&b"\x00\x01\x00\x00"[..], b"OTTO", b"true", b"typ1"].contains(&tag) {
        return Err(bad("not a single TrueType or OpenType face"));
    }
    let count = usize::from(u16_at(data, 4).unwrap_or(0));
    let mut tables: Tables = Vec::with_capacity(count);
    for i in 0..count {
        let entry = 12 + 16 * i;
        let name: [u8; 4] = data
            .get(entry..entry + 4)
            .and_then(|t| t.try_into().ok())
            .ok_or_else(|| bad("table directory runs past the end"))?;
        let (offset, length) = (u32_at(data, entry + 8), u32_at(data, entry + 12));
        let bytes = offset
            .zip(length)
            .and_then(|(o, l)| data.get(o as usize..(o as usize).checked_add(l as usize)?))
            .ok_or_else(|| bad("a table runs past the end"))?;
        match tables.iter_mut().find(|(t, _)| *t == name) {
            Some((_, kept)) => *kept = bytes.to_vec(),
            None => tables.push((name, bytes.to_vec())),
        }
    }
    Ok(tables)
}

/// `tables` as one file: in tag order, each padded to four bytes, with its checksum, and
/// `head`'s checksum adjustment worked out last, over `head` as it stands (0.3.10's sum, which
/// does not zero the old adjustment first).
pub(crate) fn write_sfnt(mut tables: Tables) -> Vec<u8> {
    tables.sort_by_key(|(tag, _)| *tag);
    let count = tables.len();
    let (mut power, mut selector, mut remaining) = (1usize, 0u16, count);
    while remaining > 1 {
        power *= 2;
        selector += 1;
        remaining /= 2;
    }
    let search = power * 16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    for value in [count, search, usize::from(selector), count * 16 - search] {
        out.extend_from_slice(&u16::try_from(value).unwrap_or(u16::MAX).to_be_bytes());
    }
    let first = out.len() + 16 * count;
    let (mut body, mut total, mut head) = (Vec::new(), 0u32, None);
    for (tag, bytes) in &tables {
        let offset = first + body.len();
        if tag == b"head" {
            head = Some(offset);
        }
        let checksum = word_sum(bytes);
        total = total.wrapping_add(checksum);
        out.extend_from_slice(tag);
        for value in [
            checksum,
            u32::try_from(offset).unwrap_or(0),
            u32::try_from(bytes.len()).unwrap_or(0),
        ] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        body.extend_from_slice(bytes);
        body.resize(body.len() + (4 - bytes.len() % 4) % 4, 0);
    }
    total = total.wrapping_add(word_sum(&out));
    out.extend_from_slice(&body);
    if let Some(slot) = head.and_then(|at| out.get_mut(at + 8..at + 12)) {
        slot.copy_from_slice(&0xB1B0_AFBAu32.wrapping_sub(total).to_be_bytes());
    }
    out
}

/// The sum of `bytes` read as big-endian 32-bit words, the last one padded with zeros.
fn word_sum(bytes: &[u8]) -> u32 {
    bytes
        .chunks(4)
        .map(|chunk| {
            let mut word = [0u8; 4];
            for (to, from) in word.iter_mut().zip(chunk) {
                *to = *from;
            }
            u32::from_be_bytes(word)
        })
        .fold(0u32, u32::wrapping_add)
}

/// `value` in Macintosh Roman, `?` for what it cannot hold (Python's `"replace"`).
fn mac_roman(value: &str) -> Vec<u8> {
    value
        .chars()
        .map(|c| match u8::try_from(u32::from(c)) {
            Ok(b) if b < 0x80 => b,
            _ => MAC_ROMAN_HIGH
                .chars()
                .position(|m| m == c)
                .and_then(|i| u8::try_from(0x80 + i).ok())
                .unwrap_or(b'?'),
        })
        .collect()
}

/// `Family-Style` without the characters a PostScript name may not hold, at most 63 long.
fn postscript_name(family: &str, style: &str) -> String {
    let clean: String = format!("{family}-{style}")
        .chars()
        .filter(|c| (33..=126).contains(&u32::from(*c)) && !" [](){}<>/%".contains(*c))
        .take(63)
        .collect();
    if clean.is_empty() {
        "EmbeddedFont-Regular".to_owned()
    } else {
        clean
    }
}

/// The `name` table with the identity records rewritten to `family` and `style`.
fn rebuild_name(data: Option<&[u8]>, family: &str, style: &str) -> Vec<u8> {
    let full = if style == "Regular" {
        family.to_owned()
    } else {
        format!("{family} {style}")
    };
    let replacements = [
        (FAMILY, family.to_owned()),
        (SUBFAMILY, style.to_owned()),
        (UNIQUE_ID, format!("pptx2svg embedded: {full}")),
        (FULL, full.clone()),
        (POSTSCRIPT, postscript_name(family, style)),
    ];
    let dropped = |id: u16| {
        replacements.iter().any(|(r, _)| *r == id) || [TYPOGRAPHIC_FAMILY, TYPOGRAPHIC_SUBFAMILY].contains(&id)
    };
    let mut records: Vec<([u16; 4], Vec<u8>)> = Vec::new();
    if let Some(data) = data.filter(|d| d.len() >= 6) {
        let (count, strings) = (u16_at(data, 2).unwrap_or(0), usize::from(u16_at(data, 4).unwrap_or(0)));
        for i in 0..usize::from(count) {
            let at = 6 + 12 * i;
            let fields: Option<Vec<u16>> = (0..6).map(|k| u16_at(data, at + 2 * k)).collect();
            let Some([platform, encoding, language, id, length, offset]) =
                fields.and_then(|f| <[u16; 6]>::try_from(f).ok())
            else {
                break;
            };
            if dropped(id) {
                continue;
            }
            let start = strings + usize::from(offset);
            let end = (start + usize::from(length)).min(data.len());
            let raw = data.get(start.min(end)..end).unwrap_or_default().to_vec();
            records.push(([platform, encoding, language, id], raw));
        }
    }
    for (id, value) in &replacements {
        records.push((
            [3, 1, 0x409, *id],
            value.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ));
        records.push(([1, 0, 0, *id], mac_roman(value)));
    }
    // a stable sort on the four keys, as Python's sort on the record's first four fields
    records.sort_by_key(|(keys, _)| *keys);
    let mut header = Vec::new();
    let mut strings = Vec::new();
    for value in [0, records.len(), 6 + 12 * records.len()] {
        header.extend_from_slice(&u16::try_from(value).unwrap_or(u16::MAX).to_be_bytes());
    }
    for (keys, raw) in &records {
        for value in keys.iter().copied().chain([
            u16::try_from(raw.len()).unwrap_or(u16::MAX),
            u16::try_from(strings.len()).unwrap_or(u16::MAX),
        ]) {
            header.extend_from_slice(&value.to_be_bytes());
        }
        strings.extend_from_slice(raw);
    }
    header.extend_from_slice(&strings);
    header
}

/// The TrueType file `data` relabelled as the `bold`/`italic` cut of `family`: its identity
/// names, weight class and style bits rewritten, every other table as it was.
///
/// # Errors
/// [`FontError::Malformed`] where `data` is not one TrueType or OpenType face.
pub fn relabel(data: &[u8], family: &str, bold: bool, italic: bool) -> Result<Vec<u8>, FontError> {
    let mut tables = read_tables(data)?;
    let name = tables.iter().find(|(t, _)| t == b"name").map(|(_, b)| b.clone());
    let rebuilt = rebuild_name(name.as_deref(), family, style_name(bold, italic));
    match tables.iter_mut().find(|(t, _)| t == b"name") {
        Some((_, bytes)) => *bytes = rebuilt,
        None => tables.push((*b"name", rebuilt)),
    }
    for (tag, bytes) in &mut tables {
        if tag == b"OS/2" && bytes.len() >= 64 {
            put_u16(bytes, 4, if bold { 700 } else { 400 });
            let mut selection = u16_at(bytes, 62).unwrap_or(0) & !0x0061;
            selection |= (if bold { 0x20 } else { 0 }) | (if italic { 0x01 } else { 0 });
            if !bold && !italic {
                selection |= 0x40;
            }
            put_u16(bytes, 62, selection);
        } else if tag == b"head" && bytes.len() >= 46 {
            let style = u16_at(bytes, 44).unwrap_or(0) & !0x0003;
            put_u16(
                bytes,
                44,
                style | (if bold { 0x01 } else { 0 }) | (if italic { 0x02 } else { 0 }),
            );
        }
    }
    Ok(write_sfnt(tables))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt::Face;
    use std::sync::Arc;

    fn bundle(file: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/../../python/ooxml-fonts/src/ooxml_fonts/files/{file}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn a_cut_answers_to_the_family_and_slot_it_is_given() {
        let font = bundle("Lato-Regular.ttf");
        let relabelled = relabel(&font, "Deck Face Medium", true, false).unwrap();
        let face = Face::new(Arc::from(relabelled.clone()), 0, "relabelled").unwrap();
        assert_eq!(face.families().into_iter().collect::<Vec<_>>(), ["Deck Face Medium"]);
        assert_eq!(face.style().unwrap(), (true, false));
        let named = |id: u16| {
            face.names()
                .into_iter()
                .filter(|r| r.name_id == id)
                .map(|r| r.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(named(2), ["Bold", "Bold"]);
        assert_eq!(named(4), ["Deck Face Medium Bold", "Deck Face Medium Bold"]);
        assert_eq!(named(6), ["DeckFaceMedium-Bold", "DeckFaceMedium-Bold"]);
        assert!(named(16).is_empty() && named(17).is_empty());
        // every other table as it was
        let before = read_tables(&font).unwrap();
        let after = read_tables(&relabelled).unwrap();
        for (tag, bytes) in &before {
            if ![b"name", b"OS/2", b"head"].contains(&tag) {
                assert_eq!(after.iter().find(|(t, _)| t == tag).map(|(_, b)| b), Some(bytes));
            }
        }
        assert!(relabel(b"not a font at all", "X", false, false).is_err());
        assert_eq!(mac_roman("Café ﬁ €"), b"Caf\x8e \xde \xdb");
        assert_eq!(postscript_name("A (b) é", "Bold Italic"), "Ab-BoldItalic");
    }
}
