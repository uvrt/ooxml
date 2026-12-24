//! Owns: an entry of an [`Archive`] read once from its start to its end with marks
//! ([`Archive::marked_reader`]) -- a deflated entry's inflate state taken every
//! [`MARK_EVERY`] bytes of output (the decompressor's state, its 32 KiB window and where in
//! the input it stands) -- so that a range of its bytes is read again later by inflating from
//! the mark before it, not from the start, and without the entry's bytes held
//! ([`EntryMarks`]). A stored entry needs no mark: its range is its data's.
//!
//! The entry's data is read through the archive's store, by position, [`STEP`] bytes at a
//! time into a buffer of the reader's own: in memory or from a file alike.
//!
//! The one read checks what [`Archive::read_entry`] checks (its stated size and CRC-32); a
//! range is read only from marks that read reached the end with, so a range read again is
//! bytes that were checked once.
//!
//! Must not: hold an entry's bytes, or read a range from before the mark it needs.

use crate::inflate::readable;
use crate::read::{Archive, Entry};
use crate::ZipError;
use flate2::Crc;
use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_HAS_MORE_INPUT;
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use ooxml_base::held::{Account, Charge};
use std::io::{self, Read};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// The bytes of output between two marks of a deflated entry, at least: a range read again
/// inflates half this, on average, before it gets to its bytes.
pub const MARK_EVERY: usize = 512 << 10;

/// The decompressor's window: what a mark keeps of the output before it.
const RING: usize = miniz_oxide::inflate::core::TINFL_LZ_DICT_SIZE;

/// The entry's data read from the store at a time.
const STEP: usize = 64 << 10;

/// An entry read once to its end, with marks to read its ranges again from; see the module.
#[derive(Debug)]
pub struct EntryMarks {
    archive: Arc<Archive>,
    name: String,
    /// The entry's data in the archive's bytes.
    data: Range<usize>,
    size: u64,
    deflated: bool,
    account: &'static Account,
    /// Set once the one read got to the end of the entry and found it as stated.
    marks: OnceLock<Held>,
}

#[derive(Debug)]
struct Held {
    marks: Box<[Mark]>,
    _charge: Charge,
}

/// Where a deflated entry's inflate stood at a point of its output.
#[derive(Clone)]
struct Mark {
    /// The output before it.
    out: u64,
    /// The data read before it.
    input: usize,
    state: Box<DecompressorOxide>,
    /// The last [`RING`] bytes of output, each at its offset modulo [`RING`].
    ring: Box<[u8]>,
}

impl std::fmt::Debug for Mark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mark")
            .field("out", &self.out)
            .field("input", &self.input)
            .finish_non_exhaustive()
    }
}

impl Mark {
    /// The bytes a mark holds, about.
    fn held_bytes() -> usize {
        size_of::<Mark>() + size_of::<DecompressorOxide>() + RING
    }
}

impl EntryMarks {
    /// Whether they are of `entry` of `archive`.
    #[must_use]
    pub fn is_of(&self, archive: &Arc<Archive>, entry: &Entry) -> bool {
        Arc::ptr_eq(&self.archive, archive) && self.data == entry.data() && self.size == entry.meta().size
    }
}

impl Archive {
    /// A reader of `entry`'s bytes (an entry of this archive) that marks them as it reads
    /// ([`EntryMarks`]), with the marks: they can read ranges of the entry once the reader
    /// has read it to its end and found it as stated, the bytes they hold charged to
    /// `account` from then. Its errors are as [`Archive::owned_reader`]'s.
    ///
    /// # Errors
    /// [`ZipError::Unsupported`] for an encrypted entry or another compression method.
    pub fn marked_reader(
        self: &Arc<Self>,
        entry: &Entry,
        account: &'static Account,
    ) -> Result<(MarkedReader, Arc<EntryMarks>), ZipError> {
        let meta = entry.meta();
        let deflated = readable(meta)?;
        let marks = Arc::new(EntryMarks {
            archive: Arc::clone(self),
            name: meta.name.clone(),
            data: entry.data(),
            size: meta.size,
            deflated,
            account,
            marks: OnceLock::new(),
        });
        let reader = MarkedReader {
            marks: Arc::clone(&marks),
            inflater: Inflater::fresh(),
            found: Vec::new(),
            next_mark: MARK_EVERY as u64,
            pending: 0..0,
            crc: Crc::new(),
            crc32: meta.crc32,
            done: false,
        };
        Ok((reader, marks))
    }
}

/// [`Archive::marked_reader`]'s reader.
pub struct MarkedReader {
    marks: Arc<EntryMarks>,
    inflater: Inflater,
    found: Vec<Mark>,
    next_mark: u64,
    /// The output not handed out yet: in the ring (deflated) or the input buffer (stored).
    pending: Range<usize>,
    crc: Crc,
    crc32: u32,
    done: bool,
}

impl std::fmt::Debug for MarkedReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkedReader")
            .field("name", &self.marks.name)
            .field("out", &self.inflater.out)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl MarkedReader {
    /// The next output to hand out, made `pending`; whether there is any.
    fn fill(&mut self) -> Result<bool, ZipError> {
        let marks = &*self.marks;
        if !marks.deflated {
            self.inflater.refill(marks)?;
            let n = self.inflater.buf.len();
            self.inflater.pos = n;
            self.inflater.input += n;
            self.pending = 0..n;
            self.inflater.out += n as u64;
            return Ok(n > 0);
        }
        let made = self.inflater.step(marks)?;
        if self.inflater.out > marks.size {
            return Err(marks.corrupt());
        }
        if self.inflater.out >= self.next_mark && self.inflater.out < marks.size {
            self.found.push(self.inflater.mark());
            self.next_mark = self.inflater.out + MARK_EVERY as u64;
        }
        self.pending = made;
        Ok(!self.pending.is_empty())
    }

    /// The entry read to its end: its size and CRC-32 checked, the marks kept.
    fn finish(&mut self) -> Result<(), ZipError> {
        let marks = &*self.marks;
        if self.inflater.out != marks.size {
            return Err(if marks.deflated {
                marks.corrupt()
            } else {
                marks.error("its data is not its stated size")
            });
        }
        if self.crc.sum() != self.crc32 {
            return Err(marks.error("bad CRC-32"));
        }
        let found = std::mem::take(&mut self.found).into_boxed_slice();
        let charge = Charge::new(marks.account, found.len() * Mark::held_bytes());
        // (set once: this reader is the only one that sets it)
        let _ = marks.marks.set(Held {
            marks: found,
            _charge: charge,
        });
        self.done = true;
        Ok(())
    }
}

impl Read for MarkedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.pending.is_empty() && !self.fill().map_err(io_error)? {
            self.finish().map_err(io_error)?;
            return Ok(0);
        }
        let marks = &*self.marks;
        let from = if marks.deflated {
            self.inflater.ring.get(self.pending.clone())
        } else {
            self.inflater.buf.get(self.pending.clone())
        };
        let from = from.unwrap_or_default();
        let n = from.len().min(buf.len());
        if let (Some(to), Some(from)) = (buf.get_mut(..n), from.get(..n)) {
            to.copy_from_slice(from);
            self.crc.update(from);
        }
        self.pending.start += n;
        Ok(n)
    }
}

fn io_error(error: ZipError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

impl EntryMarks {
    fn error(&self, message: &str) -> ZipError {
        ZipError::Corrupt {
            name: self.name.clone(),
            message: message.to_owned(),
        }
    }

    fn corrupt(&self) -> ZipError {
        self.error("its data does not inflate to its size")
    }

    /// The entry's size.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether the one read got to the end of the entry and found it as stated: only then are
    /// ranges read.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.marks.get().is_some()
    }

    /// How many marks are kept, and the bytes they hold.
    #[must_use]
    pub fn held(&self) -> (usize, usize) {
        self.marks
            .get()
            .map_or((0, 0), |h| (h.marks.len(), h.marks.len() * Mark::held_bytes()))
    }

    /// A reader of ranges of the entry, in ascending order best ([`RangeReader::read_into`]).
    #[must_use]
    pub fn ranges(self: &Arc<Self>) -> RangeReader {
        RangeReader {
            marks: Arc::clone(self),
            inflater: None,
        }
    }

    /// The bytes of each of `ranges`, in the order given: they are read in ascending order,
    /// each stretch of output inflated once, from the mark before it.
    ///
    /// # Errors
    /// [`ZipError::Corrupt`] for a range past the entry or marks not ready.
    pub fn read(self: &Arc<Self>, ranges: &[Range<u64>]) -> Result<Vec<Vec<u8>>, ZipError> {
        let mut order: Vec<usize> = (0..ranges.len()).collect();
        order.sort_by_key(|&i| ranges.get(i).map_or(0, |r| r.start));
        let mut out = vec![Vec::new(); ranges.len()];
        let mut reader = self.ranges();
        for i in order {
            if let (Some(range), Some(into)) = (ranges.get(i), out.get_mut(i)) {
                reader.read_into(range.clone(), into)?;
            }
        }
        Ok(out)
    }
}

/// Ranges of an entry read again ([`EntryMarks::ranges`]): one inflate kept from range to
/// range while they ascend and lie within reach of it.
#[derive(Debug)]
pub struct RangeReader {
    marks: Arc<EntryMarks>,
    inflater: Option<Inflater>,
}

impl RangeReader {
    /// Append the bytes `range` of the entry to `out`.
    ///
    /// # Errors
    /// [`ZipError::Corrupt`] for a range past the entry or marks not ready.
    pub fn read_into(&mut self, range: Range<u64>, out: &mut Vec<u8>) -> Result<(), ZipError> {
        let marks = &*self.marks;
        let Some(held) = marks.marks.get() else {
            return Err(marks.error("its marks are not ready"));
        };
        if range.end > marks.size || range.start > range.end {
            return Err(marks.error("a range past its end"));
        }
        if !marks.deflated {
            let at = |o: u64| marks.data.start + usize::try_from(o).unwrap_or(usize::MAX);
            return marks.archive.store().append(at(range.start)..at(range.end), out);
        }
        // the last mark at or before the range's start
        let at = held.marks.partition_point(|m| m.out <= range.start);
        let mark = at.checked_sub(1).and_then(|i| held.marks.get(i));
        let reuse = self
            .inflater
            .as_ref()
            .is_some_and(|inf| inf.last.start <= range.start && mark.is_none_or(|m| m.out <= inf.last.start));
        if !reuse {
            self.inflater = Some(mark.map_or_else(Inflater::fresh, Inflater::from_mark));
        }
        let Some(inf) = self.inflater.as_mut() else {
            return Ok(());
        };
        let copy = |inf: &Inflater, out: &mut Vec<u8>| {
            let (from, to) = (range.start.max(inf.last.start), range.end.min(inf.last.end));
            if from < to {
                let ring = |o: u64| (o % RING as u64) as usize;
                let start = ring(from);
                let len = usize::try_from(to - from).unwrap_or(0);
                out.extend_from_slice(inf.ring.get(start..start + len).unwrap_or_default());
            }
        };
        copy(inf, out);
        while inf.out < range.end {
            let made = inf.step(marks)?;
            if made.is_empty() {
                return Err(marks.corrupt());
            }
            copy(inf, out);
        }
        Ok(())
    }
}

/// A raw inflate over the entry's data, its output in a ring of [`RING`] bytes, its input
/// read from the store into a buffer of [`STEP`] bytes.
struct Inflater {
    state: Box<DecompressorOxide>,
    ring: Box<[u8]>,
    /// The data the inflate has taken so far.
    input: usize,
    /// The data read from the store and not taken yet: `buf[pos..]`, at `input` in the data.
    buf: Vec<u8>,
    pos: usize,
    /// The output so far.
    out: u64,
    /// The output the last step made (still in the ring).
    last: Range<u64>,
}

impl std::fmt::Debug for Inflater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inflater")
            .field("out", &self.out)
            .finish_non_exhaustive()
    }
}

impl Inflater {
    fn fresh() -> Inflater {
        Inflater {
            state: Box::new(DecompressorOxide::new()),
            ring: vec![0u8; RING].into_boxed_slice(),
            input: 0,
            buf: Vec::new(),
            pos: 0,
            out: 0,
            last: 0..0,
        }
    }

    fn from_mark(mark: &Mark) -> Inflater {
        Inflater {
            state: mark.state.clone(),
            ring: mark.ring.clone(),
            input: mark.input,
            buf: Vec::new(),
            pos: 0,
            out: mark.out,
            last: mark.out..mark.out,
        }
    }

    fn mark(&self) -> Mark {
        Mark {
            out: self.out,
            input: self.input,
            state: self.state.clone(),
            ring: self.ring.clone(),
        }
    }

    /// Read the next [`STEP`] bytes of the entry's data (from `input`) into the buffer, if
    /// what it holds is all taken; fewer at the data's end, none past it.
    fn refill(&mut self, marks: &EntryMarks) -> Result<(), ZipError> {
        if self.pos < self.buf.len() {
            return Ok(());
        }
        let from = marks.data.start + self.input;
        let to = marks.data.end.min(from.saturating_add(STEP));
        self.buf.clear();
        self.pos = 0;
        if from < to {
            marks.archive.store().append(from..to, &mut self.buf)?;
        }
        Ok(())
    }

    /// Inflate on, up to the ring's end: the ring range made (empty at the data's end).
    fn step(&mut self, marks: &EntryMarks) -> Result<Range<usize>, ZipError> {
        let at = (self.out % RING as u64) as usize;
        loop {
            self.refill(marks)?;
            let rest = self.buf.get(self.pos..).unwrap_or_default();
            let more = marks.data.start + self.input + rest.len() < marks.data.end;
            let flags = if more { TINFL_FLAG_HAS_MORE_INPUT } else { 0 };
            let (status, read, made) = decompress(&mut self.state, rest, &mut self.ring, at, flags);
            self.pos += read;
            self.input += read;
            match status {
                TINFLStatus::Done | TINFLStatus::HasMoreOutput => {}
                // the buffer taken, more data to read
                TINFLStatus::NeedsMoreInput if more && made == 0 && self.pos == self.buf.len() => continue,
                TINFLStatus::NeedsMoreInput if more => {}
                TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress if made > 0 => {}
                _ => return Err(marks.corrupt()),
            }
            self.last = self.out..self.out + made as u64;
            self.out += made as u64;
            return Ok(at..at + made);
        }
    }
}

#[cfg(test)]
mod tests;
