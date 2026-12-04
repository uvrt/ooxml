//! Owns: the preview an EMF carries beside its records ([`preview`], pptx2svg 0.3.10's
//! `metafile.emf_preview.extract_metafile_preview`): the PDF Office writes into `GDIC`
//! comments (`BEGINGROUP` or `MULTIFORMATS`, perhaps split over several, carved from `%PDF`
//! to the last `%%EOF`), else the largest bitmap an `EMR_STRETCHDIBITS` record holds, as an
//! image ([`crate::dib::to_image`]). Every record is skipped by its own size; the walk stops at
//! the first record that is not a whole, aligned one.
//!
//! Must not: play a record, or draw the PDF (a caller that cannot is told it is a PDF).

use crate::dib;

/// `EMR_HEADER`.
const EMR_HEADER: u32 = 1;
/// `EMR_EOF`.
const EMR_EOF: u32 = 14;
/// `EMR_COMMENT`.
const EMR_COMMENT: u32 = 70;
/// `EMR_STRETCHDIBITS`.
const EMR_STRETCHDIBITS: u32 = 81;
/// `EMR_HEADER.dSignature`: " EMF".
const EMF_SIGNATURE: u32 = 0x464D_4520;
/// A public comment's identifier: "GDIC".
const GDIC: u32 = 0x4349_4447;
/// The public comment types Office writes a PDF under.
const PDF_COMMENTS: [u32; 2] = [0x0000_0002, 0x4000_0004];
/// The largest metafile looked at.
const MAX_INPUT: usize = 8 * 1024 * 1024;
/// The largest record; a longer one ends the walk.
const MAX_RECORD: usize = 4 * 1024 * 1024;
/// The records walked at most.
const MAX_RECORDS: usize = 50_000;
/// The smallest slice that could be a PDF.
const MIN_PDF: usize = 32;

/// A metafile's preview: its bytes and their media type (`application/pdf`, `image/png` or
/// `image/jpeg`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// The bytes.
    pub data: Vec<u8>,
    /// Their media type.
    pub mime: &'static str,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn i32_at(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The preview an EMF carries; `None` for a WMF, or an EMF that carries none.
#[must_use]
pub fn preview(data: &[u8]) -> Option<Preview> {
    if data.len() > MAX_INPUT || data.len() < 44 {
        return None;
    }
    let (kind, size, signature) = (u32_at(data, 0)?, u32_at(data, 4)?, u32_at(data, 40)?);
    if kind != EMR_HEADER || size < 44 || signature != EMF_SIGNATURE {
        return None;
    }
    let (comments, bitmaps) = walk(data);
    if let Some(pdf) = find_pdf(&comments) {
        return Some(Preview {
            data: pdf.to_vec(),
            mime: "application/pdf",
        });
    }
    // several bitmaps make a composition: the largest is the best single approximation;
    // of two as large, the first (a stable sort, as Python's)
    let mut bitmaps = bitmaps;
    bitmaps.sort_by_key(|(header, _)| std::cmp::Reverse(area(header)));
    bitmaps.into_iter().find_map(|(header, pixels)| {
        dib::to_image(header, pixels).map(|image| Preview {
            data: image.data,
            mime: image.mime,
        })
    })
}

/// A DIB's `BITMAPINFO` block and its pixels.
type Bitmap<'d> = (&'d [u8], &'d [u8]);

/// The comments' payloads run together, and each `EMR_STRETCHDIBITS`'s header and pixels.
fn walk(data: &[u8]) -> (Vec<u8>, Vec<Bitmap<'_>>) {
    let (mut comments, mut bitmaps) = (Vec::new(), Vec::new());
    let mut at = 0;
    for _ in 0..MAX_RECORDS {
        let (Some(kind), Some(size)) = (u32_at(data, at), u32_at(data, at + 4)) else {
            break;
        };
        let size = size as usize;
        if size < 8 || !size.is_multiple_of(4) || size > MAX_RECORD || at + size > data.len() {
            break;
        }
        let Some(record) = data.get(at..at + size) else { break };
        match kind {
            EMR_COMMENT => comments.extend_from_slice(comment(record).unwrap_or_default()),
            EMR_STRETCHDIBITS => bitmaps.extend(stretch_dib_bits(record)),
            EMR_EOF => break,
            _ => {}
        }
        at += size;
    }
    (comments, bitmaps)
}

/// A public comment's payload after its type, where the type is one a PDF comes under.
fn comment(record: &[u8]) -> Option<&[u8]> {
    let (size, identifier, kind) = (u32_at(record, 8)?, u32_at(record, 12)?, u32_at(record, 16)?);
    if identifier != GDIC || !PDF_COMMENTS.contains(&kind) {
        return None;
    }
    let end = record.len().min(12 + size as usize);
    (end > 20).then(|| record.get(20..end)).flatten()
}

/// An `EMR_STRETCHDIBITS`'s `BITMAPINFO` and pixels, both by offsets from the record.
fn stretch_dib_bits(record: &[u8]) -> Option<(&[u8], &[u8])> {
    if record.len() < 80 {
        return None;
    }
    let [bmi, cb_bmi, bits, cb_bits] = [48, 52, 56, 60].map(|at| u32_at(record, at).map_or(0, |v| v as usize));
    if cb_bmi == 0 || cb_bits == 0 || bmi < 8 || bits < 8 {
        return None;
    }
    Some((record.get(bmi..bmi + cb_bmi)?, record.get(bits..bits + cb_bits)?))
}

/// The pixel area a DIB header declares.
fn area(header: &[u8]) -> u64 {
    match (i32_at(header, 4), i32_at(header, 8)) {
        (Some(w), Some(h)) if header.len() >= 16 => u64::from(w.unsigned_abs()) * u64::from(h.unsigned_abs()),
        _ => 0,
    }
}

/// `%PDF` to the last `%%EOF` (or to the end, where there is none) of the comments' payload.
fn find_pdf(data: &[u8]) -> Option<&[u8]> {
    let start = data.windows(4).position(|w| w == b"%PDF")?;
    let end = data.windows(5).rposition(|w| w == b"%%EOF");
    let pdf = match end {
        Some(end) if end >= start => data.get(start..end + 5)?,
        _ => data.get(start..)?,
    };
    (pdf.len() >= MIN_PDF).then_some(pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: u32, body: &[u8]) -> Vec<u8> {
        let mut out = kind.to_le_bytes().to_vec();
        out.extend(u32::try_from(8 + body.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    fn header() -> Vec<u8> {
        let mut body = vec![0u8; 80];
        body[32..36].copy_from_slice(&EMF_SIGNATURE.to_le_bytes());
        record(EMR_HEADER, &body)
    }

    /// A PDF split over two `GDIC` comments is carved whole; a WMF, and an EMF with neither a
    /// PDF nor a bitmap, carry none.
    #[test]
    fn a_pdf_in_comments_is_the_preview() {
        let pdf = b"%PDF-1.4 a body long enough to be a document %%EOF";
        let comment = |part: &[u8]| {
            let mut body = Vec::new();
            body.extend(u32::try_from(8 + part.len()).unwrap_or(0).to_le_bytes());
            body.extend(GDIC.to_le_bytes());
            body.extend(2u32.to_le_bytes());
            body.extend_from_slice(part);
            while body.len() % 4 != 0 {
                body.push(0);
            }
            record(EMR_COMMENT, &body)
        };
        let (first, second) = pdf.split_at(20);
        let mut emf = header();
        emf.extend(comment(first));
        emf.extend(comment(second));
        emf.extend(record(EMR_EOF, &[0; 12]));
        let found = preview(&emf).unwrap_or_else(|| panic!("a preview"));
        assert_eq!(found.mime, "application/pdf");
        assert!(found.data.starts_with(b"%PDF") && found.data.ends_with(b"%%EOF"));
        let mut bare = header();
        bare.extend(record(EMR_EOF, &[0; 12]));
        assert_eq!(preview(&bare), None);
        assert_eq!(
            preview(b"\xd7\xcd\xc6\x9a not an EMF at all, a placeable WMF's key"),
            None
        );
    }
}
