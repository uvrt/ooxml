//! Owns: [`FileArchive`], an archive read from a file where it lies: its structure through
//! positioned reads, with the checks and limits of [`Archive::read`](crate::Archive::read)
//! (the same code, `read::structure`), and each entry streamed by [`EntryReader`] -- inflated
//! when deflated, never past its stated size, its CRC-32 checked at the end. Memory is a
//! buffer's, whatever the size of an entry or of the archive.
//!
//! Must not: hold an entry's or the archive's bytes, or write.

use crate::inflate::readable;
use crate::read::{structure, Entry, Source};
use crate::ZipError;
use flate2::bufread::DeflateDecoder;
use flate2::Crc;
use ooxml_base::ZipLimits;
use std::borrow::Cow;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufReader, Read};

/// How much is read at once: the central directory's records in a few reads, and an
/// entry's deflated data in pieces of this size.
const BUFFER: usize = 64 << 10;

/// An archive in a file: its entries in central-directory order, read within the limits;
/// their data stays in the file until [`FileArchive::reader`] streams it.
#[derive(Debug)]
pub struct FileArchive {
    file: File,
    entries: Vec<Entry>,
    comment: Box<[u8]>,
}

impl FileArchive {
    /// Read the structure of the archive in `file` within `limits`: the same checks as
    /// [`Archive::read`](crate::Archive::read), and the same errors for the same bytes;
    /// [`ZipError::Io`] where the file cannot be read. Nothing is inflated.
    pub fn open(file: File, limits: &ZipLimits) -> Result<FileArchive, ZipError> {
        let len = file.metadata().map_err(io_error)?.len();
        let len =
            usize::try_from(len).map_err(|_| ZipError::Malformed("an offset does not fit this platform".into()))?;
        let src = FileSource {
            file: &file,
            len,
            window: RefCell::new((0, Vec::new())),
        };
        let (entries, comment) = structure(&src, limits)?;
        let comment = src
            .get(comment.start, comment.len())?
            .map(|c| Box::from(&*c))
            .unwrap_or_default();
        Ok(FileArchive { file, entries, comment })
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
    /// file: no more than its stated size, which the limits bounded, and an error at the end
    /// where the data is not that size or its CRC-32 is not the stated one. Its errors are
    /// [`io::ErrorKind::InvalidData`], holding a [`ZipError::Corrupt`].
    ///
    /// # Errors
    /// [`ZipError::Unsupported`] for an encrypted entry or another compression method.
    pub fn reader<'a>(&'a self, entry: &'a Entry) -> Result<EntryReader<'a>, ZipError> {
        let deflated = readable(entry.meta())?;
        let data = entry.data();
        let raw = Raw {
            file: &self.file,
            at: data.start as u64,
            end: data.end as u64,
        };
        let inner = if deflated {
            Inner::Deflated(Box::new(DeflateDecoder::new(BufReader::with_capacity(BUFFER, raw))))
        } else {
            Inner::Stored(raw)
        };
        Ok(EntryReader {
            entry,
            inner,
            read: 0,
            crc: Crc::new(),
            done: false,
        })
    }
}

/// An entry's uncompressed bytes, read from the archive's file ([`FileArchive::reader`]).
#[derive(Debug)]
pub struct EntryReader<'a> {
    entry: &'a Entry,
    inner: Inner<'a>,
    read: u64,
    crc: Crc,
    done: bool,
}

#[derive(Debug)]
enum Inner<'a> {
    Stored(Raw<'a>),
    Deflated(Box<DeflateDecoder<BufReader<Raw<'a>>>>),
}

impl Read for Inner<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Inner::Stored(raw) => raw.read(buf),
            Inner::Deflated(d) => d.read(buf),
        }
    }
}

impl EntryReader<'_> {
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
                name: self.entry.meta().name.clone(),
                message: message.to_owned(),
            },
        )
    }

    /// Read from the data: the file's errors as they are, inflate's (invalid or incomplete
    /// deflate data: errors with no operating-system code) as the entry's corruption.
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

impl Read for EntryReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        let meta = self.entry.meta();
        let left = meta.size - self.read;
        if left == 0 {
            // the stated size is read: the data must end here, and its CRC-32 agree
            let (crc, mut probe) = (meta.crc32, [0u8; 1]);
            if self.pull(&mut probe)? != 0 {
                return Err(self.wrong_size());
            }
            if self.crc.sum() != crc {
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

/// An entry's stored data in the file: `at..end`, read by position.
#[derive(Debug)]
struct Raw<'a> {
    file: &'a File,
    at: u64,
    end: u64,
}

impl Read for Raw<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = usize::try_from(self.end - self.at).unwrap_or(usize::MAX).min(buf.len());
        let Some(part) = buf.get_mut(..n) else { return Ok(0) };
        if part.is_empty() {
            return Ok(0);
        }
        let got = read_at(self.file, part, self.at)?;
        self.at += got as u64;
        Ok(got)
    }
}

/// The file as a [`Source`] for reading the structure: reads served from one window of
/// [`BUFFER`] bytes, refilled where a read falls outside it (the central directory is read
/// in order; each local header is a read of its own).
struct FileSource<'a> {
    file: &'a File,
    len: usize,
    /// The window's offset in the file and its bytes.
    window: RefCell<(usize, Vec<u8>)>,
}

impl Source for FileSource<'_> {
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
            // refill: from `at`, at least `n` bytes, at most to the end of the file
            let size = n.max(BUFFER).min(self.len - at);
            bytes.clear();
            bytes.resize(size, 0);
            read_exact_at(self.file, bytes, at as u64).map_err(io_error)?;
            *start = at;
        }
        Ok(bytes.get(at - *start..end - *start).map(|b| Cow::Owned(b.to_vec())))
    }
}

fn io_error(e: io::Error) -> ZipError {
    ZipError::Io(e.to_string())
}

/// Read into `buf` from the file at `at`, without moving a cursor that matters: `pread` on
/// unix; on windows, `seek_read` (it moves the file's cursor, which nothing here uses).
fn read_at(file: &File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(file, buf, at)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(file, buf, at)
    }
}

/// All of `buf` from the file at `at`; an error where the file ends first.
fn read_exact_at(file: &File, mut buf: &mut [u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match read_at(file, buf, at) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the file is shorter than it was",
                ))
            }
            Ok(n) => {
                buf = buf.get_mut(n..).unwrap_or_default();
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
