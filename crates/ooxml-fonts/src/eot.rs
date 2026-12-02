//! Owns: a deck's embedded face as PowerPoint stores it (`ppt/fonts/*.fntdata`), an
//! Embedded OpenType container (ooxml-common's `fonts.eot`): its fixed little-endian header
//! ([`read_eot_header`]), whether the face's embedding permissions let it be drawn
//! ([`embedding_refusal`], LibreOffice's rule plus bitmap-only), and the TrueType file it
//! holds ([`decode_eot`]: the font data, XOR-unobfuscated and MicroType Express-decompressed
//! as its flags say, [`crate::mtx`]).
//!
//! The bytes are untrusted: every read is bounds-checked and every failure an [`EotError`].
//!
//! Must not: read the deck's parts, or measure the face.

use crate::mtx::{decode_mtx, MtxError};

const TTEMBED_TTCOMPRESSED: u32 = 0x0000_0004;
const TTEMBED_XORENCRYPTDATA: u32 = 0x1000_0000;
/// The byte the XOR variant obfuscates with (a constant of the format).
const XOR_KEY: u8 = 0x50;
const EMBEDDING_RESTRICTED: u16 = 0x0002;
const EMBEDDING_BITMAP_ONLY: u16 = 0x0200;
const PERMISSION_MASK: u16 = 0x000F;

/// Why an EOT payload could not be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EotError {
    /// Shorter than the fixed header.
    #[error("payload is too short to be an EOT font")]
    Short,
    /// The magic number is not `0x504C`.
    #[error("not an EOT font: magic number is 0x{0:04X}, expected 0x504C")]
    Magic(u16),
    /// The header's sizes disagree with each other or with the part.
    #[error("EOT header sizes are inconsistent")]
    Sizes,
    /// The face's permissions refuse it.
    #[error("embedding is not permitted: {0}")]
    Refused(&'static str),
    /// The font data is shorter than the header says.
    #[error("EOT font data is truncated")]
    Truncated,
    /// The compressed font data could not be decoded.
    #[error("MicroType Express payload could not be decoded: {0}")]
    Mtx(#[from] MtxError),
}

/// The fixed part of an EOT header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EotHeader {
    /// `EOTSize`.
    pub eot_size: u32,
    /// `FontDataSize`.
    pub font_data_size: u32,
    /// `Version`.
    pub version: u32,
    /// `Flags`.
    pub flags: u32,
    /// `fsType`: the embedding permissions.
    pub fs_type: u16,
    /// `Weight`.
    pub weight: u32,
    /// `Italic`.
    pub italic: bool,
    /// The family name, where the header holds it whole.
    pub family_name: String,
    /// The style name, where the header holds it whole.
    pub style_name: String,
}

impl EotHeader {
    /// Where the font data starts (`EOTSize - FontDataSize`, as libEOT takes it).
    pub fn font_data_offset(&self) -> usize {
        (self.eot_size - self.font_data_size) as usize
    }
}

fn le16(data: &[u8], at: usize) -> Result<u16, EotError> {
    match data.get(at..at + 2) {
        Some(&[a, b]) => Ok(u16::from_le_bytes([a, b])),
        _ => Err(EotError::Short),
    }
}

fn le32(data: &[u8], at: usize) -> Result<u32, EotError> {
    match data.get(at..at + 4) {
        Some(&[a, b, c, d]) => Ok(u32::from_le_bytes([a, b, c, d])),
        _ => Err(EotError::Short),
    }
}

/// A `Padding`, `Size`, UTF-16LE name at `at`, and where the next starts; empty where the
/// header does not hold it whole (the names are for reporting only).
fn name_at(data: &[u8], at: usize) -> (String, usize) {
    let Ok(size) = le16(data, at + 2) else {
        return (String::new(), at);
    };
    let start = at + 4;
    let size = usize::from(size);
    match data.get(start..start + size).filter(|_| size % 2 == 0) {
        Some(bytes) => {
            let (pairs, _) = bytes.as_chunks::<2>();
            let units: Vec<u16> = pairs.iter().map(|&p| u16::from_le_bytes(p)).collect();
            (String::from_utf16_lossy(&units), start + size)
        }
        None => (String::new(), start),
    }
}

/// The fixed header of a `.fntdata` payload.
///
/// # Errors
/// [`EotError`] where it is short, not an EOT, or its sizes disagree.
pub fn read_eot_header(data: &[u8]) -> Result<EotHeader, EotError> {
    if data.len() < 84 {
        return Err(EotError::Short);
    }
    let eot_size = le32(data, 0)?;
    let font_data_size = le32(data, 4)?;
    let version = le32(data, 8)?;
    let flags = le32(data, 12)?;
    let weight = le32(data, 28)?;
    let fs_type = le16(data, 32)?;
    let magic = le16(data, 34)?;
    if magic != 0x504C {
        return Err(EotError::Magic(magic));
    }
    if font_data_size > eot_size || eot_size - font_data_size < 84 {
        return Err(EotError::Sizes);
    }
    if eot_size as usize > data.len() {
        return Err(EotError::Sizes);
    }
    let (family_name, next) = name_at(data, 80);
    let (style_name, _) = name_at(data, next);
    Ok(EotHeader {
        eot_size,
        font_data_size,
        version,
        flags,
        fs_type,
        weight,
        italic: data.get(27).is_some_and(|&b| b != 0),
        family_name,
        style_name,
    })
}

/// Why a face whose `fsType` is `fs_type` may not be drawn, or `None` where it may:
/// LibreOffice's rule (refuse a restricted-licence face that says nothing else), and a
/// bitmap-only face (this draws outlines).
pub fn embedding_refusal(fs_type: u16) -> Option<&'static str> {
    if fs_type & EMBEDDING_BITMAP_ONLY != 0 {
        return Some("its OS/2 fsType permits bitmap embedding only (0x0200), and this renderer draws outlines");
    }
    let permissions = fs_type & PERMISSION_MASK;
    if permissions != 0 && permissions & 0x0E == EMBEDDING_RESTRICTED {
        return Some(
            "its OS/2 fsType is restricted-licence embedding (0x0002), which permits no use without the foundry's permission",
        );
    }
    None
}

/// A `.fntdata` payload turned into a TrueType file.
///
/// # Errors
/// [`EotError`] for anything this cannot read, a face its header's permissions refuse
/// among them.
pub fn decode_eot(data: &[u8]) -> Result<Vec<u8>, EotError> {
    let header = read_eot_header(data)?;
    if let Some(refusal) = embedding_refusal(header.fs_type) {
        return Err(EotError::Refused(refusal));
    }
    let start = header.font_data_offset();
    let payload = data
        .get(start..start + header.font_data_size as usize)
        .ok_or(EotError::Truncated)?;
    let payload: Vec<u8> = if header.flags & TTEMBED_XORENCRYPTDATA != 0 {
        payload.iter().map(|b| b ^ XOR_KEY).collect()
    } else {
        payload.to_vec()
    };
    if header.flags & TTEMBED_TTCOMPRESSED == 0 {
        return Ok(payload);
    }
    Ok(decode_mtx(&payload)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(flags: u32, fs_type: u16, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 84];
        let total = u32::try_from(84 + data.len()).unwrap_or(0);
        out[0..4].copy_from_slice(&total.to_le_bytes());
        out[4..8].copy_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_le_bytes());
        out[8..12].copy_from_slice(&0x0002_0002u32.to_le_bytes());
        out[12..16].copy_from_slice(&flags.to_le_bytes());
        out[32..34].copy_from_slice(&fs_type.to_le_bytes());
        out[34..36].copy_from_slice(&0x504Cu16.to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn plain_and_xor_payloads_come_back_whole() {
        assert_eq!(decode_eot(&header(0, 0, b"font")).as_deref(), Ok(&b"font"[..]));
        let hidden: Vec<u8> = b"font".iter().map(|b| b ^ 0x50).collect();
        assert_eq!(
            decode_eot(&header(TTEMBED_XORENCRYPTDATA, 0, &hidden)).as_deref(),
            Ok(&b"font"[..])
        );
    }

    #[test]
    fn bad_payloads_are_errors() {
        assert_eq!(decode_eot(b"short"), Err(EotError::Short));
        assert!(matches!(
            decode_eot(&header(0, 0x0002, b"x")),
            Err(EotError::Refused(_))
        ));
        assert!(matches!(
            decode_eot(&header(0, 0x0200, b"x")),
            Err(EotError::Refused(_))
        ));
        assert_eq!(decode_eot(&header(0, 0x0004, b"x")).as_deref(), Ok(&b"x"[..]));
        let mut wrong = header(0, 0, b"x");
        wrong[34] = 0;
        assert!(matches!(decode_eot(&wrong), Err(EotError::Magic(_))));
        assert!(decode_eot(&header(TTEMBED_TTCOMPRESSED, 0, b"tiny")).is_err());
    }
}
