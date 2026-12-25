//! Owns: an entry's uncompressed bytes -- inflating deflated data with no more output than
//! the entry states (zip bombs), and checking its size and CRC-32 -- and deflating data for
//! a written entry (zlib's default level, as Python's zipfile writes).
//!
//! Must not: read the archive's structure (see `read`).

use crate::read::{Archive, Entry, EntryMeta, Method};
use crate::ZipError;
use flate2::{Compress, Compression, Crc, Decompress, FlushCompress, FlushDecompress, Status};
use std::cell::RefCell;

impl Archive {
    /// An entry's uncompressed bytes, checked against its stated size and CRC-32 (an
    /// archive read where it lies: streamed from its source, with the same errors).
    pub fn read_entry(&self, entry: &Entry) -> Result<Vec<u8>, ZipError> {
        let meta = entry.meta();
        let corrupt = |message: &str| ZipError::Corrupt {
            name: meta.name.clone(),
            message: message.to_owned(),
        };
        let deflated = readable(meta)?;
        let Some(bytes) = self.bytes() else {
            return self.read_streamed(entry);
        };
        let stored = bytes.get(entry.data()).unwrap_or_default();
        let size = usize::try_from(meta.size).map_err(|_| corrupt("its size does not fit this platform"))?;
        let data = if deflated {
            inflate(stored, size).ok_or_else(|| corrupt("its data does not inflate to its size"))?
        } else {
            stored.to_vec()
        };
        if data.len() != size {
            return Err(corrupt("its data is not its stated size"));
        }
        let mut crc = Crc::new();
        crc.update(&data);
        if crc.sum() != meta.crc32 {
            return Err(corrupt("bad CRC-32"));
        }
        Ok(data)
    }
}

/// Whether an entry's data is deflated (else stored), or why this crate cannot read it
/// (encrypted, another compression method).
pub(crate) fn readable(meta: &EntryMeta) -> Result<bool, ZipError> {
    if meta.flags & 0x1 != 0 {
        return Err(ZipError::Unsupported(format!("{}: encrypted", meta.name)));
    }
    match meta.method {
        Method::Stored => Ok(false),
        Method::Deflated => Ok(true),
        Method::Other(m) => Err(ZipError::Unsupported(format!("{}: compression method {m}", meta.name))),
    }
}

thread_local! {
    /// Each thread's inflater, reset before every entry: making one allocates its state and
    /// 32 KB window (about 48 KB, which was most of a small part's read), so a thread keeps
    /// one, about 48 KB, for as long as it lives.
    static INFLATER: RefCell<Decompress> = RefCell::new(Decompress::new(false));
}

/// Raw deflate data inflated to exactly `size` bytes, or `None` (more, less, or not
/// deflate): by the thread's inflater, reset first so that nothing of the entry before
/// carries over; by a new one where the thread's is in use (an inflate within an inflate).
fn inflate(stored: &[u8], size: usize) -> Option<Vec<u8>> {
    INFLATER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut kept) => {
            kept.reset(false);
            inflate_with(&mut kept, stored, size)
        }
        Err(_) => inflate_with(&mut Decompress::new(false), stored, size),
    })
}

/// `stored` inflated by `d` (fresh or just reset) to exactly `size` bytes, or `None`.
fn inflate_with(d: &mut Decompress, stored: &[u8], size: usize) -> Option<Vec<u8>> {
    // one byte of room past the stated size shows an entry that would inflate to more
    let mut out = Vec::with_capacity(size.saturating_add(1));
    loop {
        let consumed = usize::try_from(d.total_in()).ok()?;
        let status = d
            .decompress_vec(stored.get(consumed..)?, &mut out, FlushDecompress::Finish)
            .ok()?;
        match status {
            Status::StreamEnd => return (out.len() == size).then_some(out),
            _ if out.len() > size => return None,
            _ if out.len() == out.capacity() => out.reserve(1),
            Status::BufError if usize::try_from(d.total_in()).ok()? >= stored.len() => return None,
            _ => {}
        }
    }
}

/// `data` deflated (raw, zlib's default level 6, which zipfile's `ZIP_DEFLATED` uses).
#[cfg(test)]
pub(crate) fn deflate(data: &[u8]) -> Result<Vec<u8>, ZipError> {
    Ok(EntryBody::new(Method::Deflated)?.ended(data)?.bytes)
}

/// A written entry's data, taken in blocks as they come: compressed (raw, zlib's default
/// level 6, which zipfile's `ZIP_DEFLATED` uses) or stored, its size and CRC-32 counted on the
/// way, so no block is held past its turn.
pub struct EntryBody {
    pub(crate) method: Method,
    /// `None`: stored.
    compress: Option<Compress>,
    crc: Crc,
    pub(crate) size: u64,
    pub(crate) bytes: Vec<u8>,
}

impl std::fmt::Debug for EntryBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryBody")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl EntryBody {
    /// The data of an entry written with `method`, none yet.
    ///
    /// # Errors
    /// A method this crate does not write.
    pub fn new(method: Method) -> Result<EntryBody, ZipError> {
        let compress = match method {
            Method::Stored => None,
            Method::Deflated => Some(Compress::new(Compression::new(6), false)),
            Method::Other(m) => return Err(ZipError::Unsupported(format!("writing compression method {m}"))),
        };
        Ok(EntryBody {
            method,
            compress,
            crc: Crc::new(),
            size: 0,
            bytes: Vec::new(),
        })
    }

    /// Room for what `data` bytes come to, mostly.
    pub(crate) fn expecting(mut self, data: usize) -> EntryBody {
        self.bytes
            .reserve(if self.compress.is_some() { data / 4 + 64 } else { data });
        self
    }

    /// `data`, after what came before.
    ///
    /// # Errors
    /// The compressor's.
    pub fn write(&mut self, data: &[u8]) -> Result<(), ZipError> {
        self.push(data, FlushCompress::None)
    }

    /// All of it written, `last` after what came before.
    pub(crate) fn ended(mut self, last: &[u8]) -> Result<EntryBody, ZipError> {
        self.push(last, FlushCompress::Finish)?;
        self.compress = None; // its window let go
        Ok(self)
    }

    pub(crate) fn crc32(&self) -> u32 {
        self.crc.sum()
    }

    fn push(&mut self, mut data: &[u8], flush: FlushCompress) -> Result<(), ZipError> {
        self.crc.update(data);
        self.size += data.len() as u64;
        let Some(compress) = &mut self.compress else {
            self.bytes.extend_from_slice(data);
            return Ok(());
        };
        let ends = matches!(flush, FlushCompress::Finish);
        while ends || !data.is_empty() {
            if self.bytes.len() == self.bytes.capacity() {
                self.bytes.reserve(self.bytes.capacity().max(4096));
            }
            let before = compress.total_in();
            let status = compress.compress_vec(data, &mut self.bytes, flush);
            if matches!(status, Ok(Status::StreamEnd)) {
                break;
            }
            status.map_err(|e| ZipError::Unsupported(format!("deflate: {e}")))?;
            let taken = usize::try_from(compress.total_in() - before).unwrap_or(data.len());
            data = data.get(taken..).unwrap_or_default();
        }
        Ok(())
    }
}

/// CRC-32 of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Two made-up parts deflated: different sizes and content.
    fn parts() -> [(Vec<u8>, Vec<u8>); 2] {
        let a = b"<p:sld><p:cSld><p:spTree>Quarter one review</p:spTree></p:cSld></p:sld>".repeat(40);
        let b = b"<Relationships><Relationship Id=\"rId1\"/></Relationships>".to_vec();
        [(deflate(&a).unwrap(), a), (deflate(&b).unwrap(), b)]
    }

    #[test]
    fn the_threads_inflater_carries_nothing_from_one_entry_to_the_next() {
        let [(a_in, a), (b_in, b)] = parts();
        assert_eq!(inflate(&a_in, a.len()).unwrap(), a);
        assert_eq!(inflate(&b_in, b.len()).unwrap(), b);
        // a failed entry (cut short, then too big for its stated size) leaves nothing behind
        assert_eq!(inflate(a_in.get(..a_in.len() / 2).unwrap(), a.len()), None);
        assert_eq!(inflate(&a_in, a.len() - 1), None);
        assert_eq!(inflate(&b_in, b.len()).unwrap(), b);
        assert_eq!(inflate(&a_in, a.len()).unwrap(), a);
    }

    #[test]
    fn an_inflate_while_the_threads_inflater_is_in_use_takes_its_own() {
        let [(a_in, a), (b_in, b)] = parts();
        INFLATER.with(|cell| {
            let held = cell.borrow_mut();
            assert_eq!(inflate(&a_in, a.len()).unwrap(), a);
            drop(held);
        });
        assert_eq!(inflate(&b_in, b.len()).unwrap(), b);
    }
}
