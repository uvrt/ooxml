//! Owns: [`SourceArchive`], an archive read where it lies -- a file, or bytes in memory
//! (any [`ReadAt`]): its structure through positioned reads, with the checks and limits of
//! [`Archive::read`](crate::Archive::read) (the same code, `read::structure`), and each
//! entry streamed by [`EntryReader`] (borrowing the archive) or [`OwnedEntryReader`]
//! (holding an `Arc` of it) -- and an in-memory [`Archive`]'s entries by
//! [`ArchiveEntryReader`] -- inflated when deflated, never past its stated size, its
//! CRC-32 checked at the end. Memory is a buffer's, whatever the size of an entry or of the
//! archive; an entry's reader reads that entry's data and nothing else.
//!
//! Must not: hold an entry's or the archive's bytes (beyond what the source holds), or
//! write.

use crate::inflate::readable;
use crate::read::{structure, Archive, Entry, Source};
use crate::source::{read_exact_at, InMemory, ReadAt};
use crate::ZipError;
use flate2::bufread::DeflateDecoder;
use flate2::Crc;
use ooxml_base::ZipLimits;
use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt;
use std::io::{self, BufReader, Read};
use std::sync::Arc;

/// How much is read at once: the central directory's records in a few reads, and an
/// entry's deflated data in pieces of this size.
const BUFFER: usize = 64 << 10;

/// An archive in a file ([`SourceArchive`] over [`File`](std::fs::File)).
#[cfg(any(unix, windows))]
pub type FileArchive = SourceArchive<std::fs::File>;

/// An archive read where it lies: its entries in central-directory order, read within the
/// limits; their data stays in the source until a reader streams it
/// ([`SourceArchive::reader`], [`SourceArchive::owned_reader`]).
pub struct SourceArchive<R: ReadAt> {
    source: R,
    entries: Vec<Entry>,
    comment: Box<[u8]>,
}

impl<R: ReadAt> SourceArchive<R> {
    /// Read the structure of the archive in `source` within `limits`: the same checks as
    /// [`Archive::read`](crate::Archive::read), and the same errors for the same bytes;
    /// [`ZipError::Io`] where the source cannot be read. Nothing is inflated.
    pub fn open(source: R, limits: &ZipLimits) -> Result<SourceArchive<R>, ZipError> {
        let len = source.len().map_err(io_error)?;
        let len =
            usize::try_from(len).map_err(|_| ZipError::Malformed("an offset does not fit this platform".into()))?;
        let src = Window {
            source: &source,
            len,
            window: RefCell::new((0, Vec::new())),
        };
        let (entries, comment) = structure(&src, limits)?;
        let comment = src
            .get(comment.start, comment.len())?
            .map(|c| Box::from(&*c))
            .unwrap_or_default();
        Ok(SourceArchive {
            source,
            entries,
            comment,
        })
    }

    /// The entries, in central-directory order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The archive comment.
    pub fn comment(&self) -> &[u8] {
        &self.comment
    }

    /// A reader of `entry`'s uncompressed bytes (an entry of this archive), streamed from the
    /// source: no more than its stated size, which the limits bounded, and an error at the
    /// end where the data is not that size or its CRC-32 is not the stated one. Its errors
    /// are [`io::ErrorKind::InvalidData`], holding a [`ZipError::Corrupt`], and the source's
    /// own read errors as they are.
    ///
    /// # Errors
    /// [`ZipError::Unsupported`] for an encrypted entry or another compression method.
    pub fn reader<'a>(&'a self, entry: &Entry) -> Result<EntryReader<'a, R>, ZipError> {
        Stream::new(self, entry).map(EntryReader)
    }

    /// [`reader`](Self::reader), holding the archive rather than borrowing it: the reader
    /// can outlive every other handle of the archive, and move to another thread.
    ///
    /// # Errors
    /// [`ZipError::Unsupported`] for an encrypted entry or another compression method.
    pub fn owned_reader(self: &Arc<Self>, entry: &Entry) -> Result<OwnedEntryReader<R>, ZipError> {
        Stream::new(Arc::clone(self), entry).map(OwnedEntryReader)
    }
}

/// An entry's uncompressed bytes, read from the archive's source
/// ([`SourceArchive::reader`]).
pub struct EntryReader<'a, R: ReadAt>(Stream<&'a SourceArchive<R>>);

/// An entry's uncompressed bytes, read from the source of the archive it holds
/// ([`SourceArchive::owned_reader`]).
pub struct OwnedEntryReader<R: ReadAt>(Stream<Arc<SourceArchive<R>>>);

/// An entry's uncompressed bytes, read from the bytes of the [`Archive`] it holds
/// ([`Archive::owned_reader`]): inflated as they are read, never past the entry's stated
/// size, its CRC-32 checked at the end -- the checks of
/// [`Archive::read_entry`](crate::Archive::read_entry), with the entry never held whole.
pub struct ArchiveEntryReader(Stream<Arc<Archive>>);

impl Archive {
    /// A reader of `entry`'s uncompressed bytes (an entry of this archive), streamed from the
    /// archive's bytes, holding an `Arc` of the archive: it can move to another thread and
    /// outlive every other handle. Its errors are as [`SourceArchive::reader`]'s.
    ///
    /// # Errors
    /// [`ZipError::Unsupported`] for an encrypted entry or another compression method.
    pub fn owned_reader(self: &Arc<Self>, entry: &Entry) -> Result<ArchiveEntryReader, ZipError> {
        Stream::new(Arc::clone(self), entry).map(ArchiveEntryReader)
    }
}

impl Read for ArchiveEntryReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl fmt::Debug for ArchiveEntryReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.debug("ArchiveEntryReader", f)
    }
}

impl<R: ReadAt> Read for EntryReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R: ReadAt> Read for OwnedEntryReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

// Debug without asking it of the source: an archive shows its entries, a reader its entry
// and how far it has read.
impl<R: ReadAt> fmt::Debug for SourceArchive<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceArchive")
            .field("entries", &self.entries)
            .field("comment", &self.comment)
            .finish_non_exhaustive()
    }
}

impl<R: ReadAt> fmt::Debug for EntryReader<'_, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.debug("EntryReader", f)
    }
}

impl<R: ReadAt> fmt::Debug for OwnedEntryReader<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.debug("OwnedEntryReader", f)
    }
}

/// How a reader reaches the bytes of its archive: a [`SourceArchive`] by reference or by an
/// `Arc` of it, or an [`Archive`] in memory by an `Arc` of it.
trait Handle {
    /// Read into `buf` from the archive's bytes at `at`: how many bytes were read.
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize>;
}

impl<R: ReadAt> Handle for &SourceArchive<R> {
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        self.source.read_at(buf, at)
    }
}

impl<R: ReadAt> Handle for Arc<SourceArchive<R>> {
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        self.source.read_at(buf, at)
    }
}

impl Handle for Arc<Archive> {
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        InMemory(&**self.bytes()).read_at(buf, at)
    }
}

/// What both readers are: an entry's data read from the source, inflated when deflated,
/// bounded by its stated size and checked by its CRC-32 at the end.
struct Stream<H> {
    /// The entry's name (for errors), stated size and CRC-32.
    name: String,
    size: u64,
    crc32: u32,
    inner: Inner<H>,
    read: u64,
    crc: Crc,
    done: bool,
}

enum Inner<H> {
    Stored(Raw<H>),
    Deflated(Box<DeflateDecoder<BufReader<Raw<H>>>>),
}

impl<H: Handle> Read for Inner<H> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Inner::Stored(raw) => raw.read(buf),
            Inner::Deflated(d) => d.read(buf),
        }
    }
}

impl<H: Handle> Stream<H> {
    fn new(archive: H, entry: &Entry) -> Result<Self, ZipError> {
        let meta = entry.meta();
        let deflated = readable(meta)?;
        let data = entry.data();
        let raw = Raw {
            archive,
            at: data.start as u64,
            end: data.end as u64,
        };
        let inner = if deflated {
            Inner::Deflated(Box::new(DeflateDecoder::new(BufReader::with_capacity(BUFFER, raw))))
        } else {
            Inner::Stored(raw)
        };
        Ok(Stream {
            name: meta.name.clone(),
            size: meta.size,
            crc32: meta.crc32,
            inner,
            read: 0,
            crc: Crc::new(),
            done: false,
        })
    }

    fn debug(&self, kind: &str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(kind)
            .field("name", &self.name)
            .field("size", &self.size)
            .field("read", &self.read)
            .field("done", &self.done)
            .finish_non_exhaustive()
    }

    /// What [`Archive::read_entry`](crate::Archive::read_entry) says of data of another
    /// size than the stated one.
    fn wrong_size(&self) -> io::Error {
        self.corrupt(match self.inner {
            Inner::Stored(_) => "its data is not its stated size",
            Inner::Deflated(_) => "its data does not inflate to its size",
        })
    }

    /// The error for data that is not as the central directory states it.
    fn corrupt(&self, message: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            ZipError::Corrupt {
                name: self.name.clone(),
                message: message.to_owned(),
            },
        )
    }

    /// Read from the data: the source's errors as they are, inflate's (invalid or
    /// incomplete deflate data: errors with no operating-system code) as the entry's
    /// corruption.
    fn pull(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.inner.read(buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.raw_os_error().is_none() && matches!(self.inner, Inner::Deflated(_)) => {
                    return Err(self.corrupt("its data does not inflate to its size"))
                }
                other => return other,
            }
        }
    }
}

impl<H: Handle> Read for Stream<H> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        let left = self.size - self.read;
        if left == 0 {
            // the stated size is read: the data must end here, and its CRC-32 agree
            let mut probe = [0u8; 1];
            if self.pull(&mut probe)? != 0 {
                return Err(self.wrong_size());
            }
            if self.crc.sum() != self.crc32 {
                return Err(self.corrupt("bad CRC-32"));
            }
            self.done = true;
            return Ok(0);
        }
        let n = usize::try_from(left).unwrap_or(usize::MAX).min(buf.len());
        let Some(part) = buf.get_mut(..n) else { return Ok(0) };
        let got = self.pull(part)?;
        if got == 0 {
            return Err(self.wrong_size());
        }
        if let Some(read) = part.get(..got) {
            self.crc.update(read);
        }
        self.read += got as u64;
        Ok(got)
    }
}

/// An entry's stored data in the source: `at..end`, read by position.
struct Raw<H> {
    archive: H,
    at: u64,
    end: u64,
}

impl<H: Handle> Read for Raw<H> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = usize::try_from(self.end - self.at).unwrap_or(usize::MAX).min(buf.len());
        let Some(part) = buf.get_mut(..n) else { return Ok(0) };
        if part.is_empty() {
            return Ok(0);
        }
        let got = self.archive.read_at(part, self.at)?;
        self.at += got as u64;
        Ok(got)
    }
}

/// The source as a [`Source`] for reading the structure: reads served from one window of
/// [`BUFFER`] bytes, refilled where a read falls outside it (the central directory is read
/// in order; each local header is a read of its own).
struct Window<'a, R: ReadAt> {
    source: &'a R,
    len: usize,
    /// The window's offset in the source and its bytes.
    window: RefCell<(usize, Vec<u8>)>,
}

impl<R: ReadAt> Source for Window<'_, R> {
    fn len(&self) -> usize {
        self.len
    }

    fn get(&self, at: usize, n: usize) -> Result<Option<Cow<'_, [u8]>>, ZipError> {
        let Some(end) = at.checked_add(n).filter(|&end| end <= self.len) else {
            return Ok(None);
        };
        let mut window = self.window.borrow_mut();
        let (start, bytes) = &mut *window;
        if at < *start || end > *start + bytes.len() {
            // refill: from `at`, at least `n` bytes, at most to the end of the source
            let size = n.max(BUFFER).min(self.len - at);
            bytes.clear();
            bytes.resize(size, 0);
            read_exact_at(self.source, bytes, at as u64).map_err(io_error)?;
            *start = at;
        }
        Ok(bytes.get(at - *start..end - *start).map(|b| Cow::Owned(b.to_vec())))
    }
}

fn io_error(e: io::Error) -> ZipError {
    ZipError::Io(e.to_string())
}
