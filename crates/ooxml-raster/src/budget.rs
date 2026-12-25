//! Owns: the decode budgets a drawing's pictures are charged against before any of their pixels
//! are decoded (decision picture-budgets-2026-12-04, [`BUDGETS`]): each raster picture's size
//! read from its header ([`Header`]), judged against a budget per picture and what is left of
//! the drawing's (a slide's or a page's) budget, charged in the order usvg resolves the pictures
//! ([`Ledger`]); a picture within both drawn as it is, one over them decoded at a reduced size
//! that fits (a PNG or JPEG streamed, [`crate::reduce`]; an interlaced PNG or a WebP decoded
//! whole within a one-off ceiling, then halved), one that cannot be (a side over 65,535 px,
//! which PowerPoint does not draw either; a progressive JPEG whose coefficients alone are over
//! the cap; an interlaced PNG or WebP over the ceiling; a GIF) not drawn; and a note
//! for each picture reduced or not drawn ([`PictureNote`]), in that order, which the drawing
//! carries ([`crate::Raster::notes`]).
//!
//! Must not: decode a picture to judge it, change a picture within its budgets, or name a
//! picture's part (its caller does, by [`picture_digest`]).

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// 2^20.
const MEBI: u64 = 1 << 20;

/// The bytes a decoded pixel takes (8-bit RGBA, as resvg decodes every picture).
pub const PIXEL_BYTES: u64 = 4;

/// The limits a drawing's pictures are decoded within.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    /// The pixels one picture is decoded at, at most (its bytes: [`PIXEL_BYTES`] each).
    pub picture_pixels: u64,
    /// The pixels a drawing's pictures are decoded at together, at most.
    pub drawing_pixels: u64,
    /// The longest side a picture may declare; one longer is not drawn.
    pub side: u32,
    /// The pixels a picture over its budget without a streamed reduced decode (an interlaced
    /// PNG, a WebP) is decoded whole at, at most, to be halved; one with more is not drawn.
    pub whole_pixels: u64,
    /// The pixels a picture prepared for a model (ooxml-prepare) is read row by row at, at most;
    /// a one-bit TIFF, whose rows are reduced on their packed bits, is held by `side` alone.
    pub read_pixels: u64,
    /// The bytes a progressive JPEG's coefficients may take (decoded whole, at any size); a
    /// baseline one in several scans whose coefficients take more is decoded reduced.
    pub coefficient_bytes: u64,
}

/// Decision picture-budgets-2026-12-04 (approved by main from the corpus's largest pictures:
/// 25.2 Mpx one picture, pptarena-077; 66.9 Mpx one slide's, score-matrix; and from PowerPoint,
/// `crates/ooxml-oracle/powerpoint/observations/picture-budgets.json`, which draws a 1.09 Gpx
/// PNG and a 72 Mpx WebP but not a side over 65,535 px nor a 72 Mpx GIF): 64 Mpx (256 MiB) a
/// picture, 128 Mpx (512 MiB) a slide or page and decoded whole to be halved, a side over
/// 65,535 px not drawn, and a progressive JPEG's coefficients at most 512 MiB. Read row by row
/// at most 1,152 Mpx (2026-12-25): the 1.09 Gpx PNG PowerPoint draws stays within, twice an A0
/// page at 600 dpi, and a small file claiming the most costs about 15 s of CPU.
pub const BUDGETS: Budgets = Budgets {
    picture_pixels: 64 * MEBI,
    drawing_pixels: 128 * MEBI,
    side: 65_535,
    whole_pixels: 128 * MEBI,
    read_pixels: 1152 * MEBI,
    coefficient_bytes: 512 * MEBI,
};

/// The halvings at most a reduced decode takes.
const MOST_HALVINGS: u8 = 16;

/// A raster picture's format and what its header says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// A PNG.
    Png {
        /// Whether it is interlaced.
        interlaced: bool,
    },
    /// A JPEG, which the raster decodes itself where it holds inks ([`crate::reduce::jpeg`]).
    Jpeg {
        /// Its coefficients' bytes where it is progressive.
        coefficients: Option<u64>,
        /// The bytes its coefficients take in resvg's decoder where it is not progressive but its
        /// components come in scans of their own: held whole until the last scan.
        separate: Option<u64>,
        /// Whether it holds inks (four components: CMYK or YCCK).
        inks: bool,
    },
    /// A WebP (decoded whole to be reduced).
    Webp,
    /// A GIF, or another kind (no reduced decode).
    Other,
}

impl Format {
    /// Whether a reduced decode streams it (never holding its whole pixels).
    fn streamed(self) -> bool {
        matches!(self, Format::Png { interlaced: false } | Format::Jpeg { .. })
    }

    /// Whether it is decoded whole to be reduced (within [`Budgets::whole_pixels`]).
    fn whole_to_reduce(self) -> bool {
        matches!(self, Format::Png { interlaced: true } | Format::Webp)
    }

    /// What a note calls it.
    fn named(self) -> &'static str {
        match self {
            Format::Png { interlaced: true } => "an interlaced PNG",
            Format::Png { .. } => "a PNG",
            Format::Jpeg { .. } => "a JPEG",
            Format::Webp => "a WebP",
            Format::Other => "a GIF",
        }
    }
}

/// A raster picture's header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Its pixels across.
    pub width: u32,
    /// Its pixels down.
    pub height: u32,
    /// Its format.
    pub format: Format,
}

impl Header {
    /// What `data`'s header says, or `None` where it is not a raster picture usvg draws (an SVG,
    /// or bytes no header names).
    #[must_use]
    pub fn read(data: &[u8]) -> Option<Header> {
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            return png_header(data);
        }
        if data.starts_with(&[0xff, 0xd8]) {
            return jpeg_header(data);
        }
        let size = imagesize::blob_size(data).ok()?;
        let format = match imagesize::image_type(data).ok()? {
            imagesize::ImageType::Webp => Format::Webp,
            _ => Format::Other,
        };
        Some(Header {
            width: u32::try_from(size.width).ok()?,
            height: u32::try_from(size.height).ok()?,
            format,
        })
    }

    /// Its pixels.
    #[must_use]
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// Whether `budgets` let it be decoded whole, as the first picture of a drawing.
    pub(crate) fn whole_within(&self, budgets: &Budgets) -> bool {
        judge(self, 0, 0, budgets) == Verdict::Whole
    }
}

/// A PNG's IHDR: its size and interlacing.
fn png_header(data: &[u8]) -> Option<Header> {
    let ihdr = data.get(8..29)?;
    if ihdr.get(4..8)? != b"IHDR" {
        return None;
    }
    let number = |at: usize| Some(u32::from_be_bytes(ihdr.get(at..at + 4)?.try_into().ok()?));
    Some(Header {
        width: number(8)?,
        height: number(12)?,
        format: Format::Png {
            interlaced: *ihdr.get(20)? != 0,
        },
    })
}

/// A JPEG's frame header (SOFn): its size and, where it is progressive (SOF2, SOF6, SOF10,
/// SOF14), the bytes its coefficients take whole (64 two-byte coefficients a block, each
/// component's blocks over whole MCUs), or the bytes a baseline one's take in resvg's decoder
/// (four a coefficient) where its first scan does not hold every component.
fn jpeg_header(data: &[u8]) -> Option<Header> {
    let mut header = None;
    let _ = jpeg_segments(data, &mut header);
    header
}

/// [`jpeg_header`]'s walk: `header` from the frame, then its `separate` from the first scan.
fn jpeg_segments(data: &[u8], header: &mut Option<Header>) -> Option<()> {
    let mut at = 2;
    let mut whole = (0, 0);
    loop {
        // a marker: 0xff, any fill bytes, then its code
        while *data.get(at)? == 0xff && *data.get(at + 1)? == 0xff {
            at += 1;
        }
        if *data.get(at)? != 0xff {
            return None;
        }
        let code = *data.get(at + 1)?;
        at += 2;
        if (0xd0..=0xd9).contains(&code) || code == 0x01 {
            continue;
        }
        let length = usize::from(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]));
        let segment = data.get(at + 2..at + length)?;
        if code == 0xda {
            let (components, bytes) = whole;
            if let Some(Header {
                format: Format::Jpeg { separate, .. },
                ..
            }) = header
            {
                *separate = (*segment.first()? < components).then_some(bytes);
            }
            return Some(());
        }
        let frame = header.is_none() && matches!(code, 0xc0..=0xcf) && !matches!(code, 0xc4 | 0xc8 | 0xcc);
        if frame {
            let height = u32::from(u16::from_be_bytes([*segment.get(1)?, *segment.get(2)?]));
            let width = u32::from(u16::from_be_bytes([*segment.get(3)?, *segment.get(4)?]));
            let progressive = matches!(code, 0xc2 | 0xc6 | 0xca | 0xce);
            let coefficients = if progressive {
                Some(coefficient_bytes(segment, width, height)?)
            } else {
                None
            };
            let components = *segment.get(5)?;
            *header = Some(Header {
                width,
                height,
                format: Format::Jpeg {
                    coefficients,
                    separate: None,
                    inks: components == 4,
                },
            });
            if progressive {
                return Some(());
            }
            whole = (components, 2 * coefficient_bytes(segment, width, height)?);
        }
        at += length;
    }
}

/// The bytes a progressive frame's coefficients take: each component's blocks over the frame's
/// whole MCUs, 64 coefficients of 2 bytes a block.
fn coefficient_bytes(segment: &[u8], width: u32, height: u32) -> Option<u64> {
    let count = usize::from(*segment.get(5)?);
    let factors: Vec<(u64, u64)> = (0..count)
        .map(|c| {
            let sampling = *segment.get(6 + 3 * c + 1)?;
            Some((u64::from(sampling >> 4).max(1), u64::from(sampling & 0x0f).max(1)))
        })
        .collect::<Option<_>>()?;
    let most_h = factors.iter().map(|f| f.0).max()?;
    let most_v = factors.iter().map(|f| f.1).max()?;
    let mcus_across = u64::from(width).div_ceil(8 * most_h);
    let mcus_down = u64::from(height).div_ceil(8 * most_v);
    Some(
        factors
            .iter()
            .map(|(h, v)| mcus_across * h * mcus_down * v * 64 * 2)
            .sum(),
    )
}

/// What a picture's budget allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Drawn as its drawing asks (at the level it names, from its whole decode).
    Whole,
    /// Drawn halved more often than its drawing asks: `halvings` in all, the first `first` of
    /// them in a reduced decode (none: its whole decode halved).
    Reduced {
        /// The halvings in all.
        halvings: u8,
        /// The halvings its reduced decode takes ([`crate::reduce`]).
        first: u8,
    },
    /// Not drawn.
    Refused(Refusal),
}

/// Why a picture is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A header without a width or a height (a JPEG may give its height after its data, in a
    /// DNL marker): what it decodes to is not known before it is decoded.
    NoSize,
    /// A side over [`Budgets::side`].
    Side,
    /// A progressive JPEG whose coefficients take more than [`Budgets::coefficient_bytes`].
    Coefficients(u64),
    /// Over budget, without a streamed reduced decode (an interlaced PNG, a WebP), and more
    /// pixels than [`Budgets::whole_pixels`] to decode whole.
    OverWhole,
    /// Over budget, and a GIF (no reduced decode).
    NoReducedDecode,
    /// The drawing's budget spent by the pictures before it.
    Spent,
    /// Over budget, and its reduced decode failed.
    Unreadable,
}

/// The halvings that bring `width` x `height` within `allowed` pixels, each side rounded up.
pub(crate) fn halvings_within(width: u32, height: u32, allowed: u64) -> Option<u8> {
    (0..=MOST_HALVINGS).find(|k| {
        let (w, h) = reduced_size(width, height, *k);
        u64::from(w) * u64::from(h) <= allowed
    })
}

/// `width` x `height` halved `k` times, each side rounded up.
pub(crate) fn reduced_size(width: u32, height: u32, k: u8) -> (u32, u32) {
    let step = 1u64 << k;
    (
        u32::try_from(u64::from(width).div_ceil(step)).unwrap_or(u32::MAX),
        u32::try_from(u64::from(height).div_ceil(step)).unwrap_or(u32::MAX),
    )
}

/// The bytes the coefficients of `header`'s separate scans take, where over their cap.
fn separate_over(header: &Header, budgets: &Budgets) -> Option<u64> {
    match header.format {
        Format::Jpeg {
            separate: Some(bytes), ..
        } if bytes > budgets.coefficient_bytes => Some(bytes),
        _ => None,
    }
}

/// The verdict on a picture of `header` its drawing asks for halved `level` times, drawn after
/// `used` pixels of the drawing's budget: within the budget per picture it is decoded whole,
/// else reduced until it fits (streamed, or decoded whole within [`Budgets::whole_pixels`]);
/// what it is drawn at fits in what is left of the drawing's.
pub(crate) fn judge(header: &Header, level: u8, used: u64, budgets: &Budgets) -> Verdict {
    if header.width == 0 || header.height == 0 {
        return Verdict::Refused(Refusal::NoSize);
    }
    if header.width > budgets.side || header.height > budgets.side {
        return Verdict::Refused(Refusal::Side);
    }
    if let Format::Jpeg {
        coefficients: Some(bytes),
        ..
    } = header.format
    {
        if bytes > budgets.coefficient_bytes {
            return Verdict::Refused(Refusal::Coefficients(bytes));
        }
    }
    // a side within 65,535 px is within the budget after 16 halvings; a JPEG whose separate scans
    // take too much whole is halved once, its reduced decode holding half as much a coefficient
    let over = halvings_within(header.width, header.height, budgets.picture_pixels)
        .unwrap_or(MOST_HALVINGS)
        .max(u8::from(separate_over(header, budgets).is_some()));
    if over > 0 {
        if header.format.whole_to_reduce() && header.pixels() > budgets.whole_pixels {
            return Verdict::Refused(Refusal::OverWhole);
        }
        if !header.format.streamed() && !header.format.whole_to_reduce() {
            return Verdict::Refused(Refusal::NoReducedDecode);
        }
    }
    let left = budgets.drawing_pixels.saturating_sub(used);
    let need = match halvings_within(header.width, header.height, left) {
        Some(k) if left > 0 => k,
        _ => return Verdict::Refused(Refusal::Spent),
    };
    let halvings = level.max(over).max(need);
    if halvings == level && over == 0 {
        Verdict::Whole
    } else if header.format == Format::Other {
        Verdict::Refused(Refusal::NoReducedDecode)
    } else {
        // a JPEG's every level is made by its scaled decode (decision jpeg-idct-levels-2026-12-05);
        // a PNG streams the halvings its budget needs, a whole decode none
        let first = match header.format {
            Format::Jpeg { .. } => halvings,
            format if format.streamed() => over,
            _ => 0,
        };
        Verdict::Reduced { halvings, first }
    }
}

/// What happened to a picture over its budgets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Drawn from its pixels decoded at this size.
    Reduced {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
    },
    /// Not drawn: its frame draws as a picture that is missing does.
    Refused(Refusal),
}

/// A picture a drawing reduced or did not draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureNote {
    /// Its media type, as its `data:` URI or holder names it.
    pub mime: String,
    /// [`picture_digest`] of its bytes, by which its caller finds its part.
    pub digest: u64,
    /// Its pixels across, from its header.
    pub width: u32,
    /// Its pixels down, from its header.
    pub height: u32,
    /// What happened to it.
    pub outcome: Outcome,
    /// What happened and why, with the budget's figures, for a reader.
    pub message: String,
}

/// The refusal `data` meets from its header alone, whatever else its drawing holds, where
/// PowerPoint too shows its placeholder for it (`observations/picture-budgets.json`): a side
/// over [`Budgets::side`], or a GIF over [`Budgets::picture_pixels`] (PowerPoint's own limit
/// for a GIF is not measured). `None` for any other picture, and for bytes no header names.
#[must_use]
pub fn refused_by_header(data: &[u8]) -> Option<Refusal> {
    match judge(&Header::read(data)?, 0, 0, &BUDGETS) {
        Verdict::Refused(refusal @ (Refusal::Side | Refusal::NoReducedDecode)) => Some(refusal),
        _ => None,
    }
}

/// The digest a note names its picture's bytes by: 64-bit FNV-1a.
#[must_use]
pub fn picture_digest(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// For each of `notes`, the names among `parts` (name and bytes; a package's media, say)
/// whose bytes are its picture's ([`PictureNote::digest`]), in `parts`' order.
pub fn parts_of<B: AsRef<[u8]>>(
    notes: &[PictureNote],
    parts: impl IntoIterator<Item = (String, B)>,
) -> Vec<Vec<String>> {
    if notes.is_empty() {
        return Vec::new();
    }
    let digests: Vec<(String, u64)> = parts
        .into_iter()
        .map(|(name, data)| {
            let digest = picture_digest(data.as_ref());
            (name, digest)
        })
        .collect();
    notes
        .iter()
        .map(|note| {
            digests
                .iter()
                .filter(|(_, digest)| *digest == note.digest)
                .map(|(name, _)| name.clone())
                .collect()
        })
        .collect()
}

/// `n` written with thousands separated.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `pixels` in megapixels (2^20), one decimal.
fn mpx(pixels: u64) -> String {
    format!("{:.1} Mpx", pixels as f64 / MEBI as f64)
}

/// The sentence a note says for `outcome` of a `header` picture, `left` pixels of the drawing's
/// budget left before it, its reduced decode taking `took` (said where over a second).
fn message(header: &Header, outcome: &Outcome, left: u64, took: Duration, budgets: &Budgets) -> String {
    let what = format!(
        "a {} x {} picture ({})",
        grouped(u64::from(header.width)),
        grouped(u64::from(header.height)),
        mpx(header.pixels())
    );
    let picture = format!(
        "the budget of {} ({} MiB decoded) a picture",
        mpx(budgets.picture_pixels),
        budgets.picture_pixels * PIXEL_BYTES / MEBI
    );
    let drawing = format!(
        "the budget of {} ({} MiB decoded) a slide or page, {} of it left",
        mpx(budgets.drawing_pixels),
        budgets.drawing_pixels * PIXEL_BYTES / MEBI,
        mpx(left)
    );
    let over = if header.pixels() > budgets.picture_pixels {
        picture
    } else if let Some(bytes) = separate_over(header, budgets) {
        format!(
            "the {} MiB for a JPEG's coefficients: its colours come in separate scans, {} MiB in all",
            budgets.coefficient_bytes / MEBI,
            bytes.div_ceil(MEBI)
        )
    } else {
        drawing
    };
    match outcome {
        Outcome::Reduced { width, height } => {
            let slow = if took > Duration::from_secs(1) {
                format!(" (decoding it took {:.1} s)", took.as_secs_f64())
            } else {
                String::new()
            };
            format!(
                "{what} was drawn from {} x {} pixels: it is over {over}{slow}",
                grouped(u64::from(*width)),
                grouped(u64::from(*height))
            )
        }
        Outcome::Refused(refusal) => {
            let why = match refusal {
                Refusal::NoSize => "its header gives no width or no height".to_owned(),
                Refusal::Side => format!("a side is over {} px", grouped(u64::from(budgets.side))),
                Refusal::Coefficients(bytes) => format!(
                    "it is a progressive JPEG whose coefficients take {} MiB, over {} MiB",
                    bytes.div_ceil(MEBI),
                    budgets.coefficient_bytes / MEBI
                ),
                Refusal::OverWhole => format!(
                    "it is over {over}, and {} cannot be decoded reduced nor whole over {} ({} MiB)",
                    header.format.named(),
                    mpx(budgets.whole_pixels),
                    budgets.whole_pixels * PIXEL_BYTES / MEBI
                ),
                Refusal::NoReducedDecode => format!(
                    "it is over {over}, and {} cannot be decoded reduced",
                    header.format.named()
                ),
                Refusal::Spent => format!("it is over {over}"),
                Refusal::Unreadable => format!("it is over {over}, and it could not be decoded reduced"),
            };
            format!("{what} was not drawn: {why}")
        }
    }
}

/// A drawing's charges: the pixels its pictures took and the notes they left, in the order usvg
/// resolved them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Charges {
    /// The pixels charged.
    pub used: u64,
    /// The notes, in order.
    pub notes: Vec<PictureNote>,
}

/// What a note is made from ([`Ledger::charge`]).
#[derive(Debug)]
pub(crate) struct Noted<'n> {
    /// The picture's media type.
    pub mime: &'n str,
    /// The bytes it was held as, which the note names it by.
    pub source: &'n [u8],
    /// Its header.
    pub header: &'n Header,
    /// What happened to it.
    pub outcome: Outcome,
    /// How long its reduced decode took (zero where there was none).
    pub took: Duration,
}

/// A drawing's [`Charges`], shared by usvg's resolvers (`Send + Sync`).
#[derive(Debug, Default)]
pub(crate) struct Ledger {
    charges: Mutex<Charges>,
    budgets: Option<Budgets>,
}

impl Ledger {
    /// A ledger from `charges` already made (a kept backdrop's), against [`BUDGETS`].
    pub(crate) fn from(charges: Charges) -> Ledger {
        Ledger {
            charges: Mutex::new(charges),
            budgets: None,
        }
    }

    /// A ledger against `budgets` instead of [`BUDGETS`] (tests).
    #[cfg(test)]
    pub(crate) fn against(budgets: Budgets) -> Ledger {
        Ledger {
            charges: Mutex::new(Charges::default()),
            budgets: Some(budgets),
        }
    }

    /// A ledger with its charges so far and its budgets, to judge ahead on without charging
    /// it ([`crate::raster`]'s levels made ahead).
    pub(crate) fn scratch(&self) -> Ledger {
        Ledger {
            charges: Mutex::new(self.charges()),
            budgets: self.budgets,
        }
    }

    /// The budgets it charges against.
    pub(crate) fn budgets(&self) -> Budgets {
        self.budgets.unwrap_or(BUDGETS)
    }

    /// The charges so far.
    pub(crate) fn charges(&self) -> Charges {
        self.charges.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The verdict on a picture of `header` asked for halved `level` times, before it is
    /// charged.
    pub(crate) fn judge(&self, header: &Header, level: u8) -> Verdict {
        let used = self.charges.lock().unwrap_or_else(PoisonError::into_inner).used;
        judge(header, level, used, &self.budgets())
    }

    /// `pixels` charged; a note where `noted` is not `None`.
    pub(crate) fn charge(&self, pixels: u64, noted: Option<Noted<'_>>) {
        let budgets = self.budgets();
        let mut charges = self.charges.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(noted) = noted {
            let left = budgets.drawing_pixels.saturating_sub(charges.used);
            let header = noted.header;
            charges.notes.push(PictureNote {
                mime: noted.mime.to_owned(),
                digest: picture_digest(noted.source),
                width: header.width,
                height: header.height,
                message: message(header, &noted.outcome, left, noted.took, &budgets),
                outcome: noted.outcome,
            });
        }
        charges.used = charges.used.saturating_add(pixels);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, interlace: u8) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        data.extend([8, 6, 0, 0, interlace, 0, 0, 0, 0]);
        data
    }

    fn jpeg(code: u8, width: u16, height: u16) -> Vec<u8> {
        let mut data = vec![
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, code, 0x00, 0x11, 8,
        ];
        data.extend(height.to_be_bytes());
        data.extend(width.to_be_bytes());
        data.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        data
    }

    /// A header declaring a huge picture in a few dozen bytes is judged from the header alone:
    /// within the side cap it is streamed reduced (never decoded whole, so nothing of its size
    /// is allocated), interlaced it is over the ceiling to decode whole, and a side over the cap
    /// is refused.
    #[test]
    fn a_header_refuses_where_powerpoint_shows_its_placeholder() {
        let png = |w: u32, h: u32| {
            let mut d = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            d.extend_from_slice(&w.to_be_bytes());
            d.extend_from_slice(&h.to_be_bytes());
            d.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
            d
        };
        let gif = |w: u16, h: u16| {
            let mut d = b"GIF89a".to_vec();
            d.extend_from_slice(&w.to_le_bytes());
            d.extend_from_slice(&h.to_le_bytes());
            d.extend_from_slice(&[0, 0, 0]);
            d
        };
        assert_eq!(refused_by_header(&png(70_000, 100)), Some(Refusal::Side));
        // a PNG within its side is streamed and reduced, as PowerPoint draws it
        assert_eq!(refused_by_header(&png(33_000, 33_000)), None);
        assert_eq!(refused_by_header(&gif(12_000, 6_000)), Some(Refusal::NoReducedDecode));
        assert_eq!(refused_by_header(&gif(400, 300)), None);
        assert_eq!(refused_by_header(b"<svg/>"), None);
    }

    #[test]
    fn a_header_only_bomb_is_never_decoded_whole() {
        let bomb = png(65_535, 65_535, 0);
        assert!(bomb.len() < 40);
        let header = Header::read(&bomb).unwrap_or_else(|| panic!("a header"));
        // within the side cap: streamed down 16 times over, never decoded whole
        assert_eq!(
            judge(&header, 0, 0, &BUDGETS),
            Verdict::Reduced { halvings: 3, first: 3 }
        );
        let interlaced = png(65_535, 65_535, 1);
        let header = Header::read(&interlaced).unwrap_or_else(|| panic!("a header"));
        assert_eq!(judge(&header, 0, 0, &BUDGETS), Verdict::Refused(Refusal::OverWhole));
        let wide = png(70_000, 10, 0);
        let header = Header::read(&wide).unwrap_or_else(|| panic!("a header"));
        assert_eq!(judge(&header, 0, 0, &BUDGETS), Verdict::Refused(Refusal::Side));
        let photo = jpeg(0xc0, 60_000, 60_000);
        let header = Header::read(&photo).unwrap_or_else(|| panic!("a header"));
        assert_eq!(
            judge(&header, 0, 0, &BUDGETS),
            Verdict::Reduced { halvings: 3, first: 3 }
        );
    }

    #[test]
    fn a_four_component_jpeg_holds_inks() {
        let cmyk =
            Header::read(include_bytes!("../tests/data/cmyk-patches-adobe.jpg")).unwrap_or_else(|| panic!("cmyk"));
        let ycck =
            Header::read(include_bytes!("../tests/data/cmyk-patches-ycck.jpg")).unwrap_or_else(|| panic!("ycck"));
        let rgb = Header::read(&jpeg(0xc0, 40, 24)).unwrap_or_else(|| panic!("rgb"));
        assert!(matches!(cmyk.format, Format::Jpeg { inks: true, .. }));
        assert!(matches!(ycck.format, Format::Jpeg { inks: true, .. }));
        assert!(matches!(rgb.format, Format::Jpeg { inks: false, .. }));
    }

    /// A progressive JPEG whose coefficients alone are over the cap is refused, though its
    /// pixels would be reduced; a baseline one of that size is reduced.
    #[test]
    fn a_progressive_jpeg_over_the_coefficient_cap_is_refused() {
        // 30,000 x 30,000, 4:2:0: 1.5 blocks of 128 bytes per 64 pixels, about 2,575 MiB
        let progressive = Header::read(&jpeg(0xc2, 30_000, 30_000)).unwrap_or_else(|| panic!("a header"));
        assert!(matches!(
            judge(&progressive, 0, 0, &BUDGETS),
            Verdict::Refused(Refusal::Coefficients(bytes)) if bytes > BUDGETS.coefficient_bytes
        ));
        let baseline = Header::read(&jpeg(0xc0, 30_000, 30_000)).unwrap_or_else(|| panic!("a header"));
        assert_eq!(
            judge(&baseline, 0, 0, &BUDGETS),
            Verdict::Reduced { halvings: 2, first: 2 }
        );
    }

    /// A baseline JPEG whose colours come in scans of their own is decoded reduced where its
    /// coefficients, held whole, are over the cap; one scan of them all is read row by row.
    #[test]
    fn separate_scans_are_held_to_the_coefficient_cap() {
        let scan = |components: u8, side: u16| {
            let mut data = jpeg(0xc0, side, side);
            data.extend([0xff, 0xda, 0, 6 + 2 * components, components]);
            data.extend(std::iter::repeat_n(0, usize::from(3 + 2 * components)));
            Header::read(&data).unwrap_or_else(|| panic!("a header"))
        };
        // 4:2:0: 1.5 coefficients a pixel, 4 bytes each
        let header = scan(1, 8_000);
        assert!(matches!(
            header.format,
            Format::Jpeg {
                separate: Some(384_000_000),
                ..
            }
        ));
        assert_eq!(judge(&header, 0, 0, &BUDGETS), Verdict::Whole);
        let large = Header {
            format: Format::Jpeg {
                coefficients: None,
                separate: Some(BUDGETS.coefficient_bytes + 1),
                inks: false,
            },
            ..header
        };
        let reduced = Verdict::Reduced { halvings: 1, first: 1 };
        assert_eq!(judge(&large, 0, 0, &BUDGETS), reduced);
        assert_eq!(judge(&large, 1, 0, &BUDGETS), reduced);
        let outcome = Outcome::Reduced {
            width: 4_000,
            height: 4_000,
        };
        assert_eq!(
            message(&large, &outcome, 0, Duration::ZERO, &BUDGETS),
            "a 8,000 x 8,000 picture (61.0 Mpx) was drawn from 4,000 x 4,000 pixels: it is over the 512 MiB for a \
             JPEG's coefficients: its colours come in separate scans, 513 MiB in all"
        );
        let header = scan(3, 8_000);
        assert!(matches!(header.format, Format::Jpeg { separate: None, .. }));
    }

    /// Within both budgets a picture is drawn whole; over the picture's it is halved until it
    /// fits (streamed, or decoded whole within the ceiling); over what the drawing has left
    /// likewise; one over the ceiling, or a GIF, over budget is refused.
    #[test]
    fn verdicts_follow_the_budgets() {
        let at = |w, h| Header {
            width: w,
            height: h,
            format: Format::Png { interlaced: false },
        };
        assert_eq!(judge(&at(4_500, 5_600), 0, 0, &BUDGETS), Verdict::Whole);
        assert_eq!(judge(&at(8_192, 8_192), 0, 0, &BUDGETS), Verdict::Whole);
        assert_eq!(
            judge(&at(8_193, 8_192), 0, 0, &BUDGETS),
            Verdict::Reduced { halvings: 1, first: 1 }
        );
        // a level its drawing asks for that is already within budget
        assert_eq!(
            judge(&at(8_193, 8_192), 2, 0, &BUDGETS),
            Verdict::Reduced { halvings: 2, first: 1 }
        );
        assert_eq!(judge(&at(4_096, 4_096), 1, 0, &BUDGETS), Verdict::Whole);
        // what the slide has left: whole decode, halved further
        assert_eq!(
            judge(&at(4_096, 4_096), 0, 120 * MEBI, &BUDGETS),
            Verdict::Reduced { halvings: 1, first: 0 }
        );
        assert_eq!(
            judge(&at(10, 10), 0, 128 * MEBI, &BUDGETS),
            Verdict::Refused(Refusal::Spent)
        );
        for format in [Format::Png { interlaced: true }, Format::Webp] {
            let within = Header {
                format,
                ..at(9_000, 9_000)
            };
            assert_eq!(
                judge(&within, 0, 0, &BUDGETS),
                Verdict::Reduced { halvings: 1, first: 0 }
            );
            let over = Header {
                format,
                ..at(12_000, 12_000)
            };
            assert_eq!(judge(&over, 0, 0, &BUDGETS), Verdict::Refused(Refusal::OverWhole));
        }
        let gif = Header {
            format: Format::Other,
            ..at(9_000, 9_000)
        };
        assert_eq!(judge(&gif, 0, 0, &BUDGETS), Verdict::Refused(Refusal::NoReducedDecode));
    }

    /// A JPEG whose header gives no height (a DNL marker may after its data) is not decoded: the
    /// budget cannot judge what it would hold.
    #[test]
    fn a_jpeg_without_a_height_is_refused() {
        // SOF0: 8 bits, height 0, width 16,384, one component
        let data = [
            0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 0, 0x40, 0, 1, 1, 0x11, 0, 0xff, 0xd9,
        ];
        let header = Header::read(&data).unwrap();
        assert_eq!((header.width, header.height), (16_384, 0));
        assert_eq!(judge(&header, 0, 0, &BUDGETS), Verdict::Refused(Refusal::NoSize));
    }

    /// A note says what happened and why, with the budget's figures.
    #[test]
    fn a_note_says_what_was_limited() {
        let ledger = Ledger::default();
        let header = Header {
            width: 12_000,
            height: 8_000,
            format: Format::Jpeg {
                coefficients: None,
                separate: None,
                inks: false,
            },
        };
        ledger.charge(
            6_000 * 4_000,
            Some(Noted {
                mime: "image/jpeg",
                source: b"bytes",
                header: &header,
                outcome: Outcome::Reduced {
                    width: 6_000,
                    height: 4_000,
                },
                took: Duration::from_millis(1_250),
            }),
        );
        let charges = ledger.charges();
        assert_eq!(charges.used, 24_000_000);
        assert_eq!(
            charges.notes[0].message,
            "a 12,000 x 8,000 picture (91.6 Mpx) was drawn from 6,000 x 4,000 pixels: it is over the \
             budget of 64.0 Mpx (256 MiB decoded) a picture (decoding it took 1.2 s)"
        );
        assert_eq!(charges.notes[0].digest, picture_digest(b"bytes"));
    }
}
