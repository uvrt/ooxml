//! Owns: the coefficients of a JPEG whose image comes in several scans (progressive, or
//! sequential with its components in separate scans), kept for one band of MCU rows at a time
//! ([`Store`]), and every scan decoded into it (T.81 G.1.2: DC first and refinement scans, AC
//! first and refinement scans with their end-of-band runs; and whole sequential blocks).
//!
//! The first pass decodes every block of every scan and records, for each scan, where each
//! band's data starts and where the scan ends ([`JpegIndex`]); each later pass reads the part
//! again but decodes only its band's data in each scan, reading past the rest. Only the
//! coefficients the scaled IDCT reads are kept ([`kept_slots`]); a refinement scan needs to
//! know which coefficients of every block are already nonzero, so that history (1 bit a
//! coefficient) is kept for all blocks from the first scan with successive approximation on.
//!
//! Must not: allocate before the size is checked (a picture whose history could be over
//! [`MAX_HISTORY_BYTES`] is refused when the reader opens, which also bounds a band, at most
//! 1/[`MAX_PASSES`] of its coefficients past the pass budget, and the index), or panic on any
//! bytes.

use super::{corrupt, unsupported, Bits, Frame, Huffman, Place, Result, NATURAL};
use std::io::Read;
use std::ops::Range;

/// No slot: a coefficient not kept.
const NONE: u8 = u8::MAX;

/// The most scans a JPEG may have.
pub(crate) const MAX_SCANS: usize = 1000;

/// The most passes a read makes (a band holds more than the pass budget where it needs more).
pub(crate) const MAX_PASSES: usize = 64;

/// Where a scan's data is at a band's first unit (or the scan's end): the bits, and the
/// decoder's state there.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Checkpoint {
    place: Place,
    eobrun: u32,
    preds: [i32; 4],
    next_restart: u8,
}

/// One scan's checkpoints: each band's start from the second on, and its end.
#[derive(Debug, Default)]
pub(crate) struct ScanMarks {
    starts: Vec<Checkpoint>,
    end: Checkpoint,
}

/// Where each band's data is in each scan of a JPEG read in passes, recorded by its first
/// pass, for its later passes (and a later read of the same part with the same bands).
#[derive(Debug, Default)]
pub(crate) struct JpegIndex {
    /// The MCU rows a band holds.
    pub(crate) band_rows: usize,
    pub(crate) scans: Vec<ScanMarks>,
}

impl JpegIndex {
    /// The bytes it takes.
    pub(crate) fn bytes(&self) -> usize {
        self.scans
            .iter()
            .map(|s| (s.starts.capacity() + 1) * size_of::<Checkpoint>() + size_of::<ScanMarks>())
            .sum()
    }
}

/// How a pass reads a scan: decoding all of it, recording each band's checkpoint (the first
/// pass); or decoding only band `b`'s data from its checkpoint, then going to the scan's end.
pub(crate) enum Marks<'a> {
    Record(&'a mut ScanMarks),
    Band(&'a ScanMarks, usize),
}

/// The most bytes of nonzero history a JPEG read in passes is read with (8 a block: about
/// 350 Mpx at 4:2:0); one with more blocks is refused.
pub const MAX_HISTORY_BYTES: usize = 64 << 20;

/// The coefficients a scaled IDCT of `size` points reads, by natural index, to their slot:
/// all 64 at 8; every row and column but 4 at 4; rows and columns 0, 1, 3, 5, 7 at 2; the DC
/// alone at 1.
fn kept_slots(size: usize) -> [u8; 64] {
    let used = |i: usize| match size {
        8 => true,
        4 => i != 4,
        2 => matches!(i, 0 | 1 | 3 | 5 | 7),
        _ => i == 0,
    };
    let mut slots = [NONE; 64];
    let mut next = 0u8;
    for (n, slot) in slots.iter_mut().enumerate() {
        if used(n / 8) && used(n % 8) {
            *slot = next;
            next += 1;
        }
    }
    slots
}

/// One component's coefficients.
#[derive(Debug)]
pub(crate) struct Plane {
    h: usize,
    v: usize,
    /// Blocks across and down, padded to whole MCUs.
    across: usize,
    down: usize,
    /// Blocks a scan of this component alone covers, across and down.
    coded: (usize, usize),
    quant_id: usize,
    /// Its quantisation table, taken at its first scan (as libjpeg latches it).
    pub(crate) quant: Option<[u16; 64]>,
    slots: [u8; 64],
    /// The kept (natural index, slot) pairs.
    pub(crate) kept: Vec<(usize, usize)>,
    /// The band's blocks' kept coefficients.
    values: Vec<i16>,
    /// Each block's nonzero coefficients (bit = natural index); empty until needed.
    history: Vec<u64>,
    pred: i32,
    dc: usize,
    ac: usize,
}

impl Plane {
    /// Where block (`row`, `col`)'s kept coefficients start, where it is in `band`.
    #[inline(always)]
    fn at(&self, band: &Range<usize>, row: usize, col: usize) -> Option<usize> {
        let first = band.start * self.v;
        (row >= first && row < band.end * self.v).then(|| ((row - first) * self.across + col) * self.kept.len())
    }

    /// Block (`row`, `col`)'s coefficients, natural order (those not kept 0).
    pub(crate) fn block(&self, band: &Range<usize>, row: usize, col: usize, out: &mut [i16; 64]) {
        *out = [0; 64];
        let Some(at) = self.at(band, row, col) else { return };
        let Some(values) = self.values.get(at..at + self.kept.len()) else {
            return;
        };
        for (&(natural, _), &v) in self.kept.iter().zip(values) {
            if let Some(o) = out.get_mut(natural) {
                *o = v;
            }
        }
    }
}

/// A scan's header.
#[derive(Debug, Clone)]
pub(crate) struct Scan {
    /// (plane, table ids) in the scan's order.
    pub(crate) components: Vec<(usize, u8)>,
    pub(crate) ss: usize,
    pub(crate) se: usize,
    pub(crate) ah: u32,
    pub(crate) al: u32,
}

/// The coefficients of the band being read.
#[derive(Debug)]
pub(crate) struct Store {
    pub(crate) planes: Vec<Plane>,
    /// The MCU rows held, and a band's MCU rows.
    pub(crate) band: Range<usize>,
    band_rows: usize,
    mcus: (usize, usize),
    progressive: bool,
    eobrun: u32,
    /// Output rows (source pixels) per MCU row, and the source's height, for messages.
    rows_per_mcu: usize,
    height: usize,
}

/// Where a pass is when its data ends early.
fn ended(scan: usize, row: usize, height: usize) -> super::JpegDecodeError {
    super::JpegDecodeError::Corrupt(format!(
        "its data ends early: scan {scan} stops near its row {} of {height}",
        row.min(height)
    ))
}

impl Store {
    /// The store of `frame` (`mcus` across and down, the most sampling `max`), each component
    /// decoded at IDCT `sizes`; refused where its history could be over [`MAX_HISTORY_BYTES`].
    pub(crate) fn new(frame: &Frame, mcus: (usize, usize), max: (usize, usize), sizes: &[usize]) -> Result<Store> {
        let grey = frame.components.len() == 1;
        let mut planes = Vec::with_capacity(frame.components.len());
        let mut blocks = 0usize;
        for (&(_, h, v, quant_id), &size) in frame.components.iter().zip(sizes) {
            let (h, v) = if grey { (1, 1) } else { (h, v) };
            let (across, down) = (mcus.0 * h, mcus.1 * v);
            blocks = blocks.saturating_add(across.saturating_mul(down));
            let slots = kept_slots(size);
            let kept = (0..64)
                .filter_map(|n| slots.get(n).filter(|s| **s != NONE).map(|&s| (n, usize::from(s))))
                .collect();
            planes.push(Plane {
                h,
                v,
                across,
                down,
                coded: (
                    (frame.width * h).div_ceil(max.0).div_ceil(8),
                    (frame.height * v).div_ceil(max.1).div_ceil(8),
                ),
                quant_id,
                quant: None,
                slots,
                kept,
                values: Vec::new(),
                history: Vec::new(),
                pred: 0,
                dc: 0,
                ac: 0,
            });
        }
        if blocks.saturating_mul(8) > MAX_HISTORY_BYTES {
            return unsupported(format!(
                "it is a JPEG in several scans (progressive) of {} x {} pixels, whose {blocks} blocks are over the {} \
                 the reader keeps (a baseline JPEG of it is read at any size)",
                frame.width,
                frame.height,
                MAX_HISTORY_BYTES / 8
            ));
        }
        Ok(Store {
            planes,
            band: 0..0,
            band_rows: 1,
            mcus,
            progressive: frame.progressive,
            eobrun: 0,
            rows_per_mcu: 8 * max.1,
            height: frame.height,
        })
    }

    /// The bytes of kept coefficients an MCU row takes.
    pub(crate) fn row_bytes(&self) -> usize {
        self.planes.iter().map(|p| p.v * p.across * p.kept.len() * 2).sum()
    }

    /// The bytes held.
    pub(crate) fn held_bytes(&self) -> usize {
        self.planes
            .iter()
            .map(|p| p.values.capacity() * 2 + p.history.capacity() * 8)
            .sum()
    }

    /// Ready for a pass keeping band `b` (`band_rows` MCU rows a band): every coefficient and
    /// history bit cleared.
    pub(crate) fn begin(&mut self, b: usize, band_rows: usize) {
        self.band_rows = band_rows.max(1);
        self.band = (b * self.band_rows).min(self.mcus.1)..((b + 1) * self.band_rows).min(self.mcus.1);
        let rows = self.band.len();
        for p in &mut self.planes {
            let len = rows * p.v * p.across * p.kept.len();
            p.values.clear();
            p.values.resize(len, 0);
            p.history.fill(0);
            p.quant = None;
        }
    }

    /// Reads scan `scan` (number `n` of the pass) from `bits`, its tables `tables` and quant
    /// tables `quant`, a restart every `restart` units: all of it, or one band's data, as
    /// `marks` says.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn read<R: Read>(
        &mut self,
        bits: &mut Bits<R>,
        scan: &Scan,
        n: usize,
        tables: &[[Option<Box<Huffman>>; 4]; 2],
        quant: &[[u16; 64]; 4],
        restart: u32,
        mut marks: Marks<'_>,
    ) -> Result<()> {
        self.start(scan, tables, quant)?;
        // AC scans of a component whose IDCT reads its DC alone change nothing kept: skipped.
        if scan.ss > 0
            && scan
                .components
                .iter()
                .all(|&(c, _)| self.planes.get(c).is_some_and(|p| p.kept.len() == 1))
        {
            return match marks {
                Marks::Record(marks) => {
                    bits.skip_scan()?;
                    marks.end = self.checkpoint(bits, scan, 0);
                    Ok(())
                }
                Marks::Band(marks, _) => bits.go(&marks.end.place),
            };
        }
        self.eobrun = 0;
        let single = scan.components.len() == 1;
        let (units, across) = match scan.components.first().and_then(|&(c, _)| self.planes.get(c)) {
            Some(p) if single => (p.coded.0 * p.coded.1, p.coded.0),
            _ => (self.mcus.0 * self.mcus.1, self.mcus.0),
        };
        let bands = self.mcus.1.div_ceil(self.band_rows);
        let mut next_restart = 0u8;
        let (first, last) = match &marks {
            Marks::Record(_) => (0, units),
            Marks::Band(marks, b) => {
                if *b > 0 {
                    let Some(start) = marks.starts.get(b - 1) else {
                        return corrupt("the part read again is not the same JPEG (a scan has other bands)");
                    };
                    next_restart = self.resume(bits, scan, start)?;
                }
                (
                    self.band_unit(scan, *b).min(units),
                    self.band_unit(scan, b + 1).min(units),
                )
            }
        };
        let mut next_band = 1;
        let block = Block { tables, scan };
        for u in first..last {
            if let Marks::Record(marks) = &mut marks {
                while next_band < bands && self.band_unit(scan, next_band) <= u {
                    marks.starts.push(self.checkpoint(bits, scan, next_restart));
                    next_band += 1;
                }
            }
            if restart > 0 && u > 0 && u % restart as usize == 0 {
                bits.restart(next_restart, u)?;
                next_restart = (next_restart + 1) & 7;
                self.eobrun = 0;
                for &(c, _) in &scan.components {
                    if let Some(p) = self.planes.get_mut(c) {
                        p.pred = 0;
                    }
                }
            }
            self.unit(bits, &block, n, u, across)?;
        }
        match marks {
            Marks::Record(marks) => {
                while marks.starts.len() + 1 < bands {
                    marks.starts.push(self.checkpoint(bits, scan, next_restart));
                }
                marks.end = self.checkpoint(bits, scan, next_restart);
                Ok(())
            }
            Marks::Band(marks, _) => bits.go(&marks.end.place),
        }
    }

    /// Ready for `scan`: checked, each of its components' quantisation table latched, tables
    /// chosen and checked, predictions reset, and history kept from its first scan with
    /// successive approximation on.
    fn start(&mut self, scan: &Scan, tables: &[[Option<Box<Huffman>>; 4]; 2], quant: &[[u16; 64]; 4]) -> Result<()> {
        self.check(scan)?;
        for &(c, ids) in &scan.components {
            let Some(p) = self.planes.get_mut(c) else {
                return corrupt("its scan names a component its frame does not have");
            };
            if p.quant.is_none() {
                p.quant = quant.get(p.quant_id).copied();
            }
            (p.dc, p.ac) = (usize::from(ids >> 4), usize::from(ids & 15));
            let dc_needed = scan.ss == 0 && scan.ah == 0;
            let ac_needed = scan.se > 0;
            let defined =
                |class: usize, id: usize| tables.get(class).and_then(|t| t.get(id)).is_some_and(Option::is_some);
            if (dc_needed && !defined(0, p.dc)) || (ac_needed && !defined(1, p.ac)) {
                return corrupt("its scan uses a Huffman table it does not define");
            }
            p.pred = 0;
            if self.progressive && scan.ss > 0 && (scan.al > 0 || scan.ah > 0) && p.history.is_empty() {
                p.history = vec![0; p.across * p.down];
            }
        }
        Ok(())
    }

    /// Unit `u` of scan number `n` (an MCU, or a block where the scan has one component;
    /// `across` a row): its blocks decoded.
    #[inline(always)]
    fn unit<R: Read>(
        &mut self,
        bits: &mut Bits<R>,
        block: &Block<'_>,
        n: usize,
        u: usize,
        across: usize,
    ) -> Result<()> {
        let scan = block.scan;
        let single = scan.components.len() == 1;
        let (ux, uy) = (u % across.max(1), u / across.max(1));
        if single {
            let c = scan.components.first().map_or(0, |s| s.0);
            block.decode(self, bits, c, uy, ux)?;
        } else {
            for &(c, _) in &scan.components {
                let (h, v) = self.planes.get(c).map_or((0, 0), |p| (p.h, p.v));
                for by in 0..v {
                    for bx in 0..h {
                        block.decode(self, bits, c, uy * v + by, ux * h + bx)?;
                    }
                }
            }
        }
        if bits.overrun() {
            let row = match scan.components.first().and_then(|&(c, _)| self.planes.get(c)) {
                Some(p) if single => uy * self.rows_per_mcu / p.v.max(1),
                _ => uy * self.rows_per_mcu,
            };
            return Err(ended(n, row, self.height));
        }
        Ok(())
    }

    /// The first unit of band `b`'s data in `scan` (whole MCU rows, or a component's block
    /// rows where it is alone in the scan).
    fn band_unit(&self, scan: &Scan, b: usize) -> usize {
        let rows = b.saturating_mul(self.band_rows);
        match scan.components.first().and_then(|&(c, _)| self.planes.get(c)) {
            Some(p) if scan.components.len() == 1 => rows.saturating_mul(p.v).min(p.coded.1) * p.coded.0,
            _ => rows.min(self.mcus.1) * self.mcus.0,
        }
    }

    /// The decoder's state here.
    fn checkpoint<R: Read>(&self, bits: &Bits<R>, scan: &Scan, next_restart: u8) -> Checkpoint {
        let mut preds = [0; 4];
        for (pred, &(c, _)) in preds.iter_mut().zip(&scan.components) {
            *pred = self.planes.get(c).map_or(0, |p| p.pred);
        }
        Checkpoint {
            place: bits.place(),
            eobrun: self.eobrun,
            preds,
            next_restart,
        }
    }

    /// The decoder's state set back to `at`, and the bits moved there; the next restart
    /// marker's number.
    fn resume<R: Read>(&mut self, bits: &mut Bits<R>, scan: &Scan, at: &Checkpoint) -> Result<u8> {
        bits.go(&at.place)?;
        self.eobrun = at.eobrun;
        for (&pred, &(c, _)) in at.preds.iter().zip(&scan.components) {
            if let Some(p) = self.planes.get_mut(c) {
                p.pred = pred;
            }
        }
        Ok(at.next_restart)
    }

    /// Refused where the scan's spectral selection or approximation is not valid (as libjpeg
    /// refuses it).
    fn check(&self, scan: &Scan) -> Result<()> {
        let (ss, se, ah, al) = (scan.ss, scan.se, scan.ah, scan.al);
        let bad = if self.progressive {
            (if ss == 0 {
                se != 0
            } else {
                ss > se || se > 63 || scan.components.len() != 1
            }) || (ah != 0 && al + 1 != ah)
                || al > 13
        } else {
            ss != 0 || se != 63 || ah != 0 || al != 0
        };
        if bad {
            return corrupt(format!(
                "a scan's spectral selection or approximation is not valid (Ss={ss}, Se={se}, Ah={ah}, Al={al})"
            ));
        }
        Ok(())
    }
}

/// One block's decoding, by the scan's kind.
struct Block<'a> {
    tables: &'a [[Option<Box<Huffman>>; 4]; 2],
    scan: &'a Scan,
}

impl Block<'_> {
    #[inline(always)]
    fn decode<R: Read>(&self, store: &mut Store, bits: &mut Bits<R>, c: usize, row: usize, col: usize) -> Result<()> {
        let band = store.band.clone();
        let progressive = store.progressive;
        let eobrun = &mut store.eobrun;
        let Some(p) = store.planes.get_mut(c) else {
            return Ok(());
        };
        let at = p.at(&band, row, col);
        let index = row * p.across + col;
        let scan = self.scan;
        let dc = self.tables[0].get(p.dc).and_then(Option::as_deref);
        let ac = self.tables[1].get(p.ac).and_then(Option::as_deref);
        if !progressive {
            return sequential(bits, p, at, dc, ac);
        }
        match (scan.ss == 0, scan.ah == 0) {
            (true, true) => {
                let Some(dc) = dc else { return Ok(()) };
                let s = u32::from(bits.decode(dc)?);
                if s > 16 {
                    return corrupt("its data holds a DC difference over 16 bits");
                }
                p.pred = p.pred.wrapping_add(bits.extend(s)?);
                #[allow(clippy::cast_possible_truncation)]
                let value = p.pred.wrapping_shl(scan.al) as i16;
                if let Some(slot) = at.and_then(|at| p.values.get_mut(at)) {
                    *slot = value;
                }
            }
            (true, false) => {
                if bits.bit()? {
                    if let Some(slot) = at.and_then(|at| p.values.get_mut(at)) {
                        #[allow(clippy::cast_possible_truncation)]
                        {
                            *slot |= (1i32 << scan.al) as i16;
                        }
                    }
                }
            }
            (false, true) => {
                let Some(ac) = ac else { return Ok(()) };
                ac_first(bits, p, ac, at, index, scan, eobrun)?;
            }
            (false, false) => {
                let Some(ac) = ac else { return Ok(()) };
                ac_refine(bits, p, ac, at, index, scan, eobrun)?;
            }
        }
        Ok(())
    }
}

/// Coefficient `k` (zig-zag order; past 63, the last) of a block (kept at `at` where in the
/// band) set to `value`, its history marked.
#[inline(always)]
fn set(p: &mut Plane, at: Option<usize>, index: usize, k: usize, value: i16) {
    let k = k.min(63);
    if let Some(h) = p.history.get_mut(index) {
        *h |= 1 << k;
    }
    let slot = NATURAL.get(k).and_then(|&n| p.slots.get(n)).copied().unwrap_or(NONE);
    if let (Some(at), true) = (at, slot != NONE) {
        if let Some(v) = p.values.get_mut(at + usize::from(slot)) {
            *v = value;
        }
    }
}

/// A whole sequential block (a separate-scans sequential JPEG): its DC difference and AC run
/// lengths, as the baseline reader decodes them.
fn sequential<R: Read>(
    bits: &mut Bits<R>,
    p: &mut Plane,
    at: Option<usize>,
    dc: Option<&Huffman>,
    ac: Option<&Huffman>,
) -> Result<()> {
    let (Some(dc), Some(ac)) = (dc, ac) else {
        return corrupt("its scan uses a Huffman table it does not define");
    };
    let s = u32::from(bits.decode(dc)?);
    if s > 16 {
        return corrupt("its data holds a DC difference over 16 bits");
    }
    p.pred = p.pred.wrapping_add(bits.extend(s)?);
    #[allow(clippy::cast_possible_truncation)]
    set(p, at, usize::MAX, 0, p.pred as i16);
    let mut k = 1;
    while k < 64 {
        let rs = bits.decode(ac)?;
        let (r, s) = (usize::from(rs >> 4), u32::from(rs & 15));
        if s == 0 {
            if r != 15 {
                break;
            }
            k += 16;
            continue;
        }
        k += r;
        #[allow(clippy::cast_possible_truncation)]
        let value = bits.extend(s)? as i16;
        set(p, at, usize::MAX, k, value);
        k += 1;
    }
    Ok(())
}

/// An AC first scan's block: its coefficients `ss..=se` shifted up by `al`.
#[inline(always)]
fn ac_first<R: Read>(
    bits: &mut Bits<R>,
    p: &mut Plane,
    ac: &Huffman,
    at: Option<usize>,
    index: usize,
    scan: &Scan,
    eobrun: &mut u32,
) -> Result<()> {
    if *eobrun > 0 {
        *eobrun -= 1;
        return Ok(());
    }
    let mut k = scan.ss;
    while k <= scan.se {
        let rs = bits.decode(ac)?;
        let (r, s) = (u32::from(rs >> 4), u32::from(rs & 15));
        if s != 0 {
            k += r as usize;
            #[allow(clippy::cast_possible_truncation)]
            let value = bits.extend(s)?.wrapping_shl(scan.al) as i16;
            set(p, at, index, k, value);
        } else if r == 15 {
            k += 15;
        } else {
            *eobrun = (1 << r) + bits.bits(r)? - 1;
            break;
        }
        k += 1;
    }
    Ok(())
}

/// Zig-zag positions `from..=to` as bits (none where `from` is past `to`).
#[inline(always)]
fn span(from: usize, to: usize) -> u64 {
    if from > to || from > 63 {
        return 0;
    }
    (u64::MAX >> (63 - to.min(63))) & (u64::MAX << from)
}

/// The correction bits of the nonzero coefficients `nonzero` (zig-zag bits), in order: each
/// one set moves its coefficient away from zero by `p1` where it is not already odd there
/// (only those kept in the band are held; the others' bits are read past).
#[inline(always)]
fn corrections<R: Read>(bits: &mut Bits<R>, p: &mut Plane, at: Option<usize>, mut nonzero: u64, p1: i32) -> Result<()> {
    let Some(at) = at else {
        let mut n = nonzero.count_ones();
        while n > 0 {
            let take = n.min(16);
            bits.bits(take)?;
            n -= take;
        }
        return Ok(());
    };
    while nonzero != 0 {
        let k = nonzero.trailing_zeros() as usize;
        nonzero &= nonzero - 1;
        if !bits.bit()? {
            continue;
        }
        let slot = NATURAL.get(k).and_then(|&n| p.slots.get(n)).copied().unwrap_or(NONE);
        if slot == NONE {
            continue;
        }
        if let Some(v) = p.values.get_mut(at + usize::from(slot)) {
            let w = i32::from(*v);
            if w & p1 == 0 {
                #[allow(clippy::cast_possible_truncation)]
                {
                    *v = if w >= 0 { w + p1 } else { w - p1 } as i16;
                }
            }
        }
    }
    Ok(())
}

/// An AC refinement scan's block: a correction bit for each nonzero coefficient of
/// `ss..=se`, and coefficients newly nonzero at +/- 2^`al` (T.81 G.1.2.3, as libjpeg reads
/// it), the nonzero ones found from the block's history a word at a time.
#[inline(always)]
fn ac_refine<R: Read>(
    bits: &mut Bits<R>,
    p: &mut Plane,
    ac: &Huffman,
    at: Option<usize>,
    index: usize,
    scan: &Scan,
    eobrun: &mut u32,
) -> Result<()> {
    let p1 = 1i32 << scan.al;
    let mut k = scan.ss;
    if *eobrun == 0 {
        while k <= scan.se {
            let rs = bits.decode(ac)?;
            let (r, s) = (u32::from(rs >> 4), rs & 15);
            let mut new = 0;
            if s != 0 {
                new = if bits.bit()? { p1 } else { -p1 };
            } else if r != 15 {
                *eobrun = (1 << r) + bits.bits(r)?;
                break;
            }
            // past the nonzero coefficients (each with its correction bit) to the r+1th zero one
            let history = p.history.get(index).copied().unwrap_or(0);
            let mut zeros = !history & span(k, scan.se);
            for _ in 0..r {
                zeros &= zeros.wrapping_sub(1);
            }
            let stop = if zeros == 0 {
                scan.se + 1
            } else {
                zeros.trailing_zeros() as usize
            };
            corrections(bits, p, at, history & span(k, stop.saturating_sub(1)), p1)?;
            k = stop;
            if new != 0 {
                #[allow(clippy::cast_possible_truncation)]
                set(p, at, index, k, new as i16);
            }
            k += 1;
        }
    }
    if *eobrun > 0 {
        let history = p.history.get(index).copied().unwrap_or(0);
        corrections(bits, p, at, history & span(k, scan.se), p1)?;
        *eobrun -= 1;
    }
    Ok(())
}
