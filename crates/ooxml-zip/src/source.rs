//! Owns: [`ReadAt`], an archive's bytes read by position wherever they lie -- a file
//! ([`File`], positioned reads that move no shared cursor) or bytes held in memory
//! ([`InMemory`], borrowed, never copied) -- for
//! [`Archive::open_source`](crate::Archive::open_source).
//!
//! Must not: read the archive's structure or inflate.

use std::fmt;
use std::io;

/// Bytes read by position. Reads at any offsets, from any thread, at once: nothing is
/// shared but the bytes.
pub trait ReadAt: Send + Sync {
    /// The length in bytes.
    ///
    /// # Errors
    /// The source cannot say (a file whose metadata cannot be read).
    fn len(&self) -> io::Result<u64>;

    /// Whether the source holds no bytes.
    ///
    /// # Errors
    /// As [`len`](Self::len).
    fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }

    /// Read into `buf` from `at`: how many bytes were read, 0 at or past the end.
    ///
    /// # Errors
    /// The source cannot be read.
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize>;
}

/// Read into `buf` from the file at `at`, without moving a cursor that matters: `pread` on
/// unix; on windows, `seek_read` (it moves the file's cursor, which nothing here uses).
#[cfg(any(unix, windows))]
impl ReadAt for std::fs::File {
    fn len(&self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        #[cfg(unix)]
        {
            std::os::unix::fs::FileExt::read_at(self, buf, at)
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::FileExt::seek_read(self, buf, at)
        }
    }
}

/// Bytes in memory as a [`ReadAt`]: a `Vec<u8>`, an `Arc<[u8]>`, a slice, or a buffer a
/// host lends (anything that is `AsRef<[u8]>`), read where they are.
///
/// (A newtype, not an implementation for every `AsRef<[u8]>`: that would collide with the
/// one for [`File`](std::fs::File).)
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct InMemory<T>(pub T);

impl<T: AsRef<[u8]> + Send + Sync> ReadAt for InMemory<T> {
    fn len(&self) -> io::Result<u64> {
        Ok(self.0.as_ref().len() as u64)
    }

    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        let bytes = self.0.as_ref();
        let rest = usize::try_from(at)
            .ok()
            .and_then(|at| bytes.get(at..))
            .unwrap_or_default();
        let n = rest.len().min(buf.len());
        if let (Some(to), Some(from)) = (buf.get_mut(..n), rest.get(..n)) {
            to.copy_from_slice(from);
        }
        Ok(n)
    }
}

impl<T: AsRef<[u8]>> fmt::Debug for InMemory<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "InMemory({} bytes)", self.0.as_ref().len())
    }
}

/// All of `buf` from `source` at `at`; an error where the source ends first.
pub(crate) fn read_exact_at<R: ReadAt + ?Sized>(source: &R, mut buf: &mut [u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match source.read_at(buf, at) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the source is shorter than it was",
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
