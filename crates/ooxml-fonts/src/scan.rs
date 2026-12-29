//! Owns: what a folder scan learns of a font file without reading it whole -- each face's
//! table directory and its `name`, `OS/2` and `head` tables, a few kilobytes -- which is
//! the face's style and the family names Word finds it by (docx2svg's `_scanned_faces` and
//! `_scanned_entries`), and what a rasteriser files it under ([`FaceSummary`]: the CSS
//! keys and names [`crate::drawing`] and [`crate::plan`] match faces by), read from the
//! same bytes as [`Face`](crate::Face) reads them from the whole file; and what PowerPoint
//! finds it by ([`FoundBy`]: ooxml-common's `faces_in`), which [`crate::folders`] indexes.
//!
//! Must not: decide which face wins a name (that is [`crate::catalogue`]), or read a
//! whole file.

use crate::be::{u16_at, u32_at};
use crate::drawing::{css_of, rasteriser_families_of};
use crate::names::{name_records, NameRecord};
use crate::sfnt::{families_of, Tag};
use crate::store::FontFile;
use crate::substitutes::family_key;
use crate::FontError;
use read_fonts::tables::fvar::Fvar;
use read_fonts::types::Tag as Tagged;
use read_fonts::{FontData, FontRead, TableDirectory};
use std::collections::BTreeSet;

/// One face of a scanned file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFace {
    /// Its number in the file (0 for a single font).
    pub number: usize,
    /// Its style and the family names Word finds it by, or `None` where its style or names
    /// cannot be read.
    pub named: Option<Named>,
    /// What a rasteriser files it under, or `None` where [`Face`](crate::Face) refuses it.
    pub summary: Option<FaceSummary>,
    /// What PowerPoint finds it by, or `None` where it has no `name` table or no family name
    /// (ooxml-common's `faces_in`).
    pub found_by: Option<FoundBy>,
    /// Whether it has every table its text is measured with ([`MEASURED_TABLES`]).
    pub measurable: bool,
    /// Where its last table ends in the file: past the end of a file cut short.
    pub end: u64,
}

/// A face's style and the family names Word finds it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Bold (`OS/2` fsSelection bit 5, or `head` macStyle bit 0).
    pub bold: bool,
    /// Italic (`OS/2` fsSelection bit 0, or `head` macStyle bit 1).
    pub italic: bool,
    /// `OS/2` usWeightClass (400 where `OS/2` is short): what tells a bold cut that names
    /// itself the regular one (an instance of a variable font left with the default
    /// instance's names) from the regular cut ([`crate::catalogue`]).
    pub weight: u16,
    /// Its family names.
    pub families: BTreeSet<String>,
}

/// What PowerPoint finds a face by and chooses among a family's faces with (ooxml-common's
/// `HostFace`, as `office.faces_in` reads it from the header tables).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBy {
    /// Where its table directory is in the file.
    pub offset: u64,
    /// Its family names (name ID 1, every language), as family keys.
    pub families: BTreeSet<String>,
    /// Its typographic family names (name ID 16, English records alone), as family keys, less
    /// [`FoundBy::families`]: found by only after every face whose name ID 1 matches.
    pub typographic: BTreeSet<String>,
    /// Bold (`OS/2` fsSelection bit 5, or `head` macStyle bit 0).
    pub bold: bool,
    /// Italic (`OS/2` fsSelection bit 0, or `head` macStyle bit 1).
    pub italic: bool,
    /// `OS/2` usWeightClass (400 where `OS/2` is short).
    pub weight: u16,
    /// Whether it is a variable face (an `fvar` table).
    pub variable: bool,
    /// The names that name this cut alone, as family keys: its full and PostScript names (name
    /// ID 4 and 6), and its family's name with its subfamily's.
    pub full: BTreeSet<String>,
    /// A variable face's weight axis: its least, default and greatest weight.
    pub axis: Option<(u16, u16, u16)>,
    /// A variable face's named instances, each as a family key ("raleway light") with its
    /// weight.
    pub instances: Vec<(String, u16)>,
    /// Its version as it says it (name ID 5).
    pub version: Option<String>,
}

/// A face as a rasteriser files it, from its header tables: what
/// [`Face::at_offset`](crate::Face::at_offset), [`crate::drawing::css`] and
/// [`crate::drawing::rasteriser_families`] read from the whole file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceSummary {
    /// Where its table directory is in the file.
    pub offset: usize,
    /// `(usWeightClass, usWidthClass, style)` as resvg's database reads them.
    pub css: (u16, u16, &'static str),
    /// The family names a rasteriser files it under, the English one first.
    pub families: Vec<String>,
    /// Its legacy family names (name ID 1), lowercased.
    pub legacy: BTreeSet<String>,
}

const SCAN_TABLES: [&Tag; 4] = [b"name", b"OS/2", b"head", b"fvar"];
/// The tables a face's text is measured with ([`crate::measured`]).
const MEASURED_TABLES: [&Tag; 5] = [b"head", b"hhea", b"maxp", b"hmtx", b"cmap"];

fn short() -> FontError {
    FontError::Malformed {
        source_name: String::new(),
        message: "cut short".into(),
    }
}

/// Every face of a file, from its header tables. None at all where the file's header or a
/// face's table directory cannot be read.
pub fn scan_file(file: &dyn FontFile) -> Vec<ScannedFace> {
    scan(file).unwrap_or_default()
}

fn scan(file: &dyn FontFile) -> Result<Vec<ScannedFace>, FontError> {
    let head = file.read_at(0, 12)?;
    let offsets: Vec<u64> = if head.get(..4) == Some(b"ttcf".as_slice()) {
        let count = u32_at(&head, 8).ok_or_else(short)? as usize;
        let list = file.read_at(12, 4 * count)?;
        (0..count)
            .map(|i| u32_at(&list, 4 * i).map(u64::from).ok_or_else(short))
            .collect::<Result<_, _>>()?
    } else {
        vec![0]
    };
    offsets
        .into_iter()
        .enumerate()
        .map(|(number, offset)| scan_face(file, number, offset))
        .collect()
}

/// The offsets of a file's faces as [`face_offsets`](crate::face_offsets) reads them from
/// the whole file, read from its header; empty where the file cannot be read.
pub fn face_offsets_of(file: &dyn FontFile) -> Vec<u64> {
    let Ok(head) = file.read_at(0, 12) else {
        return Vec::new();
    };
    if head.get(..4) != Some(b"ttcf".as_slice()) {
        return vec![0];
    }
    let count = u32_at(&head, 8).unwrap_or_default() as usize;
    let Ok(list) = file.read_at(12, count.saturating_mul(4)) else {
        return Vec::new();
    };
    (0..count).map_while(|i| u32_at(&list, 4 * i).map(u64::from)).collect()
}

/// The face numbered `number` whose table directory is at `offset`, from its header
/// tables.
///
/// # Errors
/// Its table directory, or one of the tables read, cannot be read.
pub fn scan_face(file: &dyn FontFile, number: usize, offset: u64) -> Result<ScannedFace, FontError> {
    let header = file.read_at(offset, 12)?;
    let count = usize::from(u16_at(&header, 4).filter(|_| header.len() >= 12).ok_or_else(short)?);
    let directory = file.read_at(offset + 12, 16 * count)?;
    let mut tables: Vec<(Tag, u64, usize)> = Vec::new();
    for i in 0..count {
        let entry = directory.get(16 * i..16 * i + 16).ok_or_else(short)?;
        let tag: Tag = entry.get(..4).and_then(|t| t.try_into().ok()).ok_or_else(short)?;
        let (at, len) = (
            u32_at(entry, 8).ok_or_else(short)?,
            u32_at(entry, 12).ok_or_else(short)?,
        );
        tables.retain(|(t, _, _)| *t != tag);
        tables.push((tag, u64::from(at), len as usize));
    }
    let mut read: Vec<(Tag, Vec<u8>)> = Vec::new();
    for tag in SCAN_TABLES {
        if let Some((_, at, len)) = tables.iter().find(|(t, _, _)| t == tag) {
            read.push((*tag, file.read_at(*at, *len)?));
        }
    }
    let table = |tag: &Tag| read.iter().find(|(t, _)| t == tag).map(|(_, bytes)| bytes.as_slice());
    let names = table(b"name").map(name_records).unwrap_or_default();
    // What `Face::at_offset` checks: read-fonts' table directory over the same bytes, and a
    // `head` long enough to hold `unitsPerEm`.
    let accepted = TableDirectory::read(FontData::new(&[header.as_slice(), directory.as_slice()].concat())).is_ok()
        && table(b"head").and_then(|head| u16_at(head, 18)).is_some();
    let summary = accepted.then(|| FaceSummary {
        offset: usize::try_from(offset).unwrap_or(usize::MAX),
        css: css_of(table(b"OS/2")),
        families: rasteriser_families_of(&names),
        legacy: names
            .iter()
            .filter(|r| r.name_id == 1)
            .map(|r| r.text.to_lowercase())
            .collect(),
    });
    let has = |tag: &Tag| tables.iter().any(|(t, _, _)| t == tag);
    let units = table(b"head").filter(|h| h.len() >= 54).and_then(|h| u16_at(h, 18));
    let measurable = MEASURED_TABLES.into_iter().all(has) && units.is_some_and(|u| u > 0);
    let end = tables.iter().map(|(_, at, len)| at + *len as u64).max();
    let found_by = has(b"name").then(|| {
        let variable = has(b"fvar");
        found_by(
            offset,
            table(b"head"),
            table(b"OS/2"),
            &names,
            (variable, table(b"fvar")),
        )
    });
    Ok(ScannedFace {
        number,
        named: named(table(b"head"), table(b"OS/2"), &names),
        summary,
        found_by: found_by.flatten(),
        measurable,
        end: end.unwrap_or_default(),
    })
}

/// Whether a name record is an English one: Unicode's (no language), Macintosh English, or a
/// Windows English locale (ooxml-common's `_english`).
fn english(record: &NameRecord) -> bool {
    record.platform == 0
        || (record.platform == 1 && record.language == 0)
        || (record.platform == 3 && record.language & 0x3FF == 0x09)
}

fn found_by(
    offset: u64,
    head: Option<&[u8]>,
    os2: Option<&[u8]>,
    names: &[NameRecord],
    (variable, fvar): (bool, Option<&[u8]>),
) -> Option<FoundBy> {
    let named = |id: u16| {
        names
            .iter()
            .filter(move |r| r.name_id == id && !r.text.trim().is_empty())
    };
    let families: BTreeSet<String> = named(1).map(|r| family_key(&r.text)).collect();
    if families.is_empty() {
        return None;
    }
    let typographic: BTreeSet<String> = named(16)
        .filter(|r| english(r))
        .map(|r| family_key(&r.text))
        .filter(|key| !families.contains(key))
        .collect();
    // the family's own name in English, else in any language, and this cut's
    let own = |id: u16| named(id).find(|r| english(r)).or_else(|| named(id).next());
    let family = own(16).or_else(|| own(1));
    let joined = |sub: &NameRecord| family.map(|f| family_key(&format!("{} {}", f.text.trim(), sub.text)));
    let mut full: BTreeSet<String> = named(4).chain(named(6)).map(|r| family_key(&r.text)).collect();
    full.extend(own(17).or_else(|| own(2)).and_then(joined));
    let (axis, instances) = fvar.and_then(weights).unwrap_or_default();
    let instances = instances
        .into_iter()
        .filter_map(|(id, weight)| Some((joined(own(id)?)?, weight)))
        .collect();
    let os2 = os2.filter(|t| t.len() >= 64);
    let selection = os2.and_then(|t| u16_at(t, 62)).unwrap_or(0);
    let mac_style = head.filter(|h| h.len() >= 46).and_then(|h| u16_at(h, 44)).unwrap_or(0);
    Some(FoundBy {
        offset,
        families,
        typographic,
        bold: selection & 0x20 != 0 || mac_style & 1 != 0,
        italic: selection & 0x01 != 0 || mac_style & 2 != 0,
        weight: os2.and_then(|t| u16_at(t, 4)).unwrap_or(400),
        variable,
        full,
        axis,
        instances,
        version: own(5).map(|r| r.text.trim().to_owned()),
    })
}

/// The weight axis of an `fvar` table and its named instances' subfamily name IDs, each with
/// its weight; `None` where it has no weight axis.
#[allow(clippy::type_complexity)]
fn weights(fvar: &[u8]) -> Option<(Option<(u16, u16, u16)>, Vec<(u16, u16)>)> {
    let fvar = Fvar::read(FontData::new(fvar)).ok()?;
    let whole = |v: read_fonts::types::Fixed| u16::try_from(v.to_i32()).unwrap_or(0);
    let axes = fvar.axes().ok()?;
    let at = axes.iter().position(|a| a.axis_tag() == Tagged::new(b"wght"))?;
    let axis = axes.get(at)?;
    let instances = fvar.instances().ok()?;
    let named = instances.iter().filter_map(Result::ok).filter_map(|i| {
        let weight = i.coordinates.get(at)?.get();
        Some((i.subfamily_name_id.to_u16(), whole(weight)))
    });
    let range = (
        whole(axis.min_value()),
        whole(axis.default_value()),
        whole(axis.max_value()),
    );
    Some((Some(range), named.collect()))
}

fn named(head: Option<&[u8]>, os2: Option<&[u8]>, names: &[NameRecord]) -> Option<Named> {
    let head = head?;
    let os2 = os2.filter(|t| t.len() >= 64);
    let selection = os2.and_then(|t| u16_at(t, 62)).unwrap_or(0);
    let mac_style = u16_at(head, 44)?;
    Some(Named {
        bold: selection & 0x20 != 0 || mac_style & 1 != 0,
        italic: selection & 0x01 != 0 || mac_style & 2 != 0,
        weight: os2.and_then(|t| u16_at(t, 4)).unwrap_or(400),
        families: families_of(names),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::drawing::{css, rasteriser_families};
    use crate::sfnt::{face_offsets, Face};
    use std::sync::Arc;

    struct Bytes(Arc<[u8]>);

    impl FontFile for Bytes {
        fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>, FontError> {
            let start = usize::try_from(offset).unwrap_or(usize::MAX).min(self.0.len());
            let end = start.saturating_add(len).min(self.0.len());
            Ok(self.0[start..end].to_vec())
        }
    }

    /// Every face of `data` summarised from its header, and as [`Face`] reads it from the
    /// whole file: `(faces compared, faces accepted)`; panics where the two differ.
    fn compare(name: &str, data: &Arc<[u8]>) -> (usize, usize) {
        let file = Bytes(Arc::clone(data));
        let offsets = face_offsets_of(&file);
        let whole: Vec<u64> = face_offsets(data).into_iter().map(|o| o as u64).collect();
        assert_eq!(offsets, whole, "{name}: face offsets");
        let mut accepted = 0;
        for (number, offset) in offsets.into_iter().enumerate() {
            let header = scan_face(&file, number, offset).ok().and_then(|f| f.summary);
            let face = Face::at_offset(Arc::clone(data), offset as usize, name).ok();
            let read = face.map(|face| FaceSummary {
                offset: face.offset(),
                css: css(&face),
                families: rasteriser_families(&face),
                legacy: face
                    .names()
                    .into_iter()
                    .filter(|r| r.name_id == 1)
                    .map(|r| r.text.to_lowercase())
                    .collect(),
            });
            assert_eq!(header, read, "{name}: face {number}");
            accepted += usize::from(read.is_some());
        }
        (face_offsets(data).len(), accepted)
    }

    /// Every font file under `dirs` (not their subfolders) compared: `(files, faces, accepted)`.
    fn compare_dirs(dirs: &[std::path::PathBuf]) -> (usize, usize, usize) {
        let mut totals = (0, 0, 0);
        for dir in dirs {
            let Ok(listing) = std::fs::read_dir(dir) else { continue };
            for entry in listing.flatten() {
                let path = entry.path();
                let name = path.to_string_lossy().to_lowercase();
                if ![".ttf", ".otf", ".ttc"].iter().any(|s| name.ends_with(s)) {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else { continue };
                let (faces, accepted) = compare(&path.to_string_lossy(), &Arc::from(bytes));
                totals = (totals.0 + 1, totals.1 + faces, totals.2 + accepted);
            }
        }
        totals
    }

    const SHIPPED: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../python/ooxml-fonts/src/ooxml_fonts/files"
    );

    #[test]
    fn a_header_summary_is_what_the_whole_file_reads() {
        let dirs = [
            std::path::PathBuf::from(SHIPPED),
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data")),
        ];
        let (files, faces, accepted) = compare_dirs(&dirs);
        assert!(
            files >= 27 && faces == files && accepted == faces,
            "{files} {faces} {accepted}"
        );
    }

    #[test]
    fn a_cut_or_collected_file_is_refused_or_read_as_the_whole_file_reads_it() {
        let data: Arc<[u8]> = Arc::from(std::fs::read(format!("{SHIPPED}/Carlito-Regular.ttf")).unwrap());
        // Cut in the offset table, in the table directory, and in the tables.
        for cut in [0, 3, 4, 11, 12, 20, 27, 28, 100, 300, 1000, 5000, data.len() / 2] {
            compare(&format!("cut at {cut}"), &Arc::from(&data[..cut.min(data.len())]));
        }
        // A collection of two faces whose table offsets are off by its header, a third
        // past the end, and a count the offsets list falls short of (read on into the face).
        for (count, listed) in [(3_u32, 3_u32), (5, 3)] {
            let header_len = 12 + 4 * listed as usize;
            let mut collected = b"ttcf".to_vec();
            collected.extend(0x0001_0000_u32.to_be_bytes());
            collected.extend(count.to_be_bytes());
            let offsets = [header_len, header_len, header_len + data.len() + 64];
            for offset in offsets.iter().take(listed as usize) {
                collected.extend(u32::try_from(*offset).unwrap().to_be_bytes());
            }
            collected.extend_from_slice(&data);
            let (faces, _) = compare(&format!("collection of {count}"), &Arc::from(collected));
            assert_eq!(faces, count as usize);
        }
    }

    /// The one-off run over a machine's fonts: `OOXML_FONTS_COMPARE_DIRS`, colon separated.
    #[test]
    #[ignore = "reads the folders OOXML_FONTS_COMPARE_DIRS names"]
    fn every_face_of_the_named_folders_reads_the_same_from_its_header() {
        let dirs: Vec<std::path::PathBuf> = std::env::var("OOXML_FONTS_COMPARE_DIRS")
            .unwrap_or_default()
            .split(':')
            .filter(|d| !d.is_empty())
            .map(std::path::PathBuf::from)
            .collect();
        let (files, faces, accepted) = compare_dirs(&dirs);
        println!("compared {files} files, {faces} faces, {accepted} accepted");
    }
}
