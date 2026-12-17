//! Owns: reading a face pack (`data/facepack.py` writes them): its index of faces, and one
//! face's rows inflated on demand, so a table is decoded only when a deck names its face.
//!
//! Must not: parse the rows (the tables' reader, `office`, does).

use std::io::Read;

/// The pack's magic and the one layout version this reads (2: a face's italic cuts' rows beside
/// its upright's and bold's).
const MAGIC: &[u8; 4] = b"OXFP";
const VERSION: u32 = 2;

/// Each face in `pack`, by name, with its deflated rows; empty for data that is not a pack
/// of this version (a test holds the shipped packs to the layout).
pub(crate) fn index(pack: &'static [u8]) -> Vec<(String, &'static [u8])> {
    read_index(pack).unwrap_or_default()
}

fn read_index(pack: &'static [u8]) -> Option<Vec<(String, &'static [u8])>> {
    if pack.get(..4)? != MAGIC || u32_at(pack, 4)? != VERSION {
        return None;
    }
    let count = u32_at(pack, 8)?;
    let mut at = 12;
    let mut entries = Vec::new();
    for _ in 0..count {
        let size = usize::from(u16::from_le_bytes(pack.get(at..at + 2)?.try_into().ok()?));
        let name = std::str::from_utf8(pack.get(at + 2..at + 2 + size)?).ok()?.to_owned();
        let offset = usize::try_from(u32_at(pack, at + 2 + size)?).ok()?;
        let length = usize::try_from(u32_at(pack, at + 6 + size)?).ok()?;
        entries.push((name, offset, length));
        at += 2 + size + 8;
    }
    entries
        .into_iter()
        .map(|(name, offset, length)| Some((name, pack.get(at + offset..at + offset + length)?)))
        .collect()
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// One face's rows, inflated; `None` for a blob that does not inflate to UTF-8.
pub(crate) fn rows(blob: &[u8]) -> Option<String> {
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(blob).read_to_string(&mut text).ok()?;
    Some(text)
}
