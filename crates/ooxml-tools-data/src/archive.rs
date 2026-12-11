//! Owns: a registered zip's members as the data tools read them ([`ArchiveSource`]): its
//! directory checked within the zip-bomb limits, each member classed as a data export (by its
//! extension) or skipped with why, and a data member streamed -- inflated as it is read, never
//! whole -- through a reader that refuses more bytes than the directory states and checks the
//! CRC-32 at its end ([`Checked`]).
//!
//! **Temporary:** the one source today, [`InMemory`], reads the archive's (compressed) bytes
//! whole, capped by `DataLimits::max_archive_bytes`, and drops them once the call's imports are
//! done. A file-backed source (positioned reads of the directory and of each member) replaces
//! it behind [`ArchiveSource`] alone.
//!
//! Must not: import a member (the session does), or know a tool.

use flate2::read::DeflateDecoder;
use flate2::Crc;
use ooxml_data::Format;
use ooxml_zip::{Archive, Entry, Limits as ZipLimits, Method, ZipError};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;

/// The extensions a data export is known by, after a final `.zst`.
pub(crate) const DATA_EXTENSIONS: [&str; 6] = ["csv", "tsv", "tab", "json", "ndjson", "jsonl"];

/// The format a name's extension says (a final `.zst` passed over: the importer reads
/// zstd); `None` for any other name.
#[must_use]
pub(crate) fn format_of(name: &str) -> Option<Format> {
    let lower = name.to_ascii_lowercase();
    let lower = lower.strip_suffix(".zst").unwrap_or(&lower);
    let (_, extension) = lower.rsplit_once('.')?;
    Some(match extension {
        "csv" => Format::Csv,
        "tsv" | "tab" => Format::Tsv,
        "json" | "ndjson" | "jsonl" => Format::Json,
        _ => return None,
    })
}

/// Why a registered zip was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ArchiveError {
    /// Past a limit: its name, its value, and what the zip has where known.
    Limit {
        /// The limit's name.
        what: &'static str,
        /// Its value.
        limit: u64,
        /// What the zip has.
        found: Option<u64>,
    },
    /// Not readable as a zip: why (never a host path).
    Unreadable(String),
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Limit {
                what,
                limit,
                found: Some(found),
            } => write!(f, "{what} is {limit}, and the zip has {found}"),
            Self::Limit {
                what,
                limit,
                found: None,
            } => write!(f, "{what} is {limit}, and the zip goes past it"),
            Self::Unreadable(why) => f.write_str(why),
        }
    }
}

/// One member of a registered zip, as the tools list it.
#[derive(Debug, Clone)]
pub(crate) struct Member {
    /// Its path in the zip.
    pub name: String,
    /// What it is: a data export of a format, or skipped with why.
    pub kind: Result<Format, String>,
    /// Its place in the source's directory.
    place: usize,
}

/// Where a registered zip's members come from: its directory listed, then a member opened
/// as a reader. Shaped as a file-backed reader offers it (entries, then one entry's reader
/// that streams its bytes and checks its size and CRC-32 at the end), so that reader replaces
/// [`InMemory`] with one impl.
pub(crate) trait ArchiveSource {
    /// Its members (directories left out), in the directory's order.
    fn members(&self) -> &[Member];

    /// A reader of the member `member`: its bytes inflated as they are read, at most the
    /// size the directory states, the CRC-32 checked at the end.
    ///
    /// # Errors
    /// The member cannot be read from the zip.
    fn open(&self, member: &Member) -> Result<Box<dyn Read + Send + '_>, ArchiveError>;
}

/// A zip read into memory whole (temporary: see the module's notes).
pub(crate) struct InMemory {
    archive: Archive,
    members: Vec<Member>,
}

impl InMemory {
    /// The zip at `path`, at most `max_bytes` long, its directory within `limits`.
    ///
    /// # Errors
    /// The file cannot be read; it is longer than `max_bytes` (`max_archive_bytes`); it is
    /// no zip, or goes past a limit.
    pub(crate) fn read(path: &Path, max_bytes: u64, limits: &ZipLimits) -> Result<Self, ArchiveError> {
        let io = |e: io::Error| ArchiveError::Unreadable(format!("the file cannot be read ({})", e.kind()));
        let size = std::fs::metadata(path).map_err(io)?.len();
        if size > max_bytes {
            return Err(ArchiveError::Limit {
                what: "max_archive_bytes",
                limit: max_bytes,
                found: Some(size),
            });
        }
        let bytes: Arc<[u8]> = std::fs::read(path).map_err(io)?.into();
        let archive = Archive::read(bytes, limits).map_err(|e| match e {
            ZipError::Limit { what, limit } => ArchiveError::Limit {
                what,
                limit,
                found: None,
            },
            other => ArchiveError::Unreadable(other.to_string()),
        })?;
        let members = archive
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.meta().is_dir())
            .map(|(place, e)| Member {
                name: e.meta().name.clone(),
                kind: classify(e),
                place,
            })
            .collect();
        Ok(Self { archive, members })
    }

    fn entry(&self, member: &Member) -> Option<&Entry> {
        self.archive.entries().get(member.place)
    }
}

/// A member's kind: a data export's format, or why it is skipped.
fn classify(entry: &Entry) -> Result<Format, String> {
    let meta = entry.meta();
    let lower = meta.name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        return Err("a zip inside the zip: register it on its own".into());
    }
    let format = format_of(&meta.name).ok_or_else(|| {
        format!(
            "not a data export (the data tools read .{})",
            DATA_EXTENSIONS.join(", .")
        )
    })?;
    if meta.flags & 1 != 0 {
        return Err("encrypted".into());
    }
    match meta.method {
        Method::Stored | Method::Deflated => Ok(format),
        Method::Other(code) => Err(format!(
            "compressed with method {code}: only stored and deflate are read"
        )),
    }
}

impl ArchiveSource for InMemory {
    fn members(&self) -> &[Member] {
        &self.members
    }

    fn open(&self, member: &Member) -> Result<Box<dyn Read + Send + '_>, ArchiveError> {
        let entry = self
            .entry(member)
            .ok_or_else(|| ArchiveError::Unreadable(format!("{} is not in the zip", member.name)))?;
        let meta = entry.meta();
        let stored = self.archive.stored_data(entry);
        let inner: Box<dyn Read + Send + '_> = match meta.method {
            Method::Deflated => Box::new(DeflateDecoder::new(stored)),
            _ => Box::new(stored),
        };
        Ok(Box::new(Checked::new(inner, &meta.name, meta.size, meta.crc32)))
    }
}

/// A member's bytes as stated: more than its stated size refused as it is read (a zip bomb
/// stops there, not when memory runs out), fewer or a wrong CRC-32 refused at the end.
pub(crate) struct Checked<R> {
    inner: R,
    name: String,
    left: u64,
    crc: Crc,
    want: u32,
}

impl<R: Read> Checked<R> {
    /// `inner`, the member `name` of `size` bytes and CRC-32 `crc32`.
    pub(crate) fn new(inner: R, name: &str, size: u64, crc32: u32) -> Self {
        Self {
            inner,
            name: name.to_owned(),
            left: size,
            crc: Crc::new(),
            want: crc32,
        }
    }

    fn bad(&self, why: &str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, format!("zip member {}: {why}", self.name))
    }
}

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        // One byte more than is left is asked for, so a member longer than stated is seen.
        let room = usize::try_from(self.left.saturating_add(1))
            .unwrap_or(usize::MAX)
            .min(buf.len());
        let n = self.inner.read(buf.get_mut(..room).unwrap_or_default())?;
        if n == 0 {
            if self.left != 0 {
                return Err(self.bad("shorter than its stated size"));
            }
            if self.crc.sum() != self.want {
                return Err(self.bad("its CRC-32 does not match"));
            }
            return Ok(0);
        }
        if n as u64 > self.left {
            return Err(self.bad("inflates past its stated size"));
        }
        self.left -= n as u64;
        self.crc.update(buf.get(..n).unwrap_or_default());
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(r: impl Read) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut r = r;
        r.read_to_end(&mut out)?;
        Ok(out)
    }

    #[test]
    fn a_member_is_refused_past_its_stated_size_short_of_it_or_with_a_wrong_crc() {
        let data = b"id,n\n1,2\n".to_vec();
        let crc = ooxml_zip::crc32(&data);
        let ok = read_all(Checked::new(&data[..], "a.csv", data.len() as u64, crc));
        assert_eq!(ok.ok(), Some(data.clone()));
        let long = read_all(Checked::new(&data[..], "a.csv", 3, crc)).unwrap_err();
        assert!(long.to_string().contains("past its stated size"), "{long}");
        let short = read_all(Checked::new(&data[..], "a.csv", 99, crc)).unwrap_err();
        assert!(short.to_string().contains("shorter"), "{short}");
        let wrong = read_all(Checked::new(&data[..], "a.csv", data.len() as u64, crc ^ 1)).unwrap_err();
        assert!(wrong.to_string().contains("CRC-32"), "{wrong}");
    }

    #[test]
    fn names_say_the_format() {
        assert_eq!(format_of("a/B.CSV"), Some(Format::Csv));
        assert_eq!(format_of("x.ndjson.zst"), Some(Format::Json));
        assert_eq!(format_of("x.tab"), Some(Format::Tsv));
        assert_eq!(format_of("readme.pdf"), None);
        assert_eq!(format_of("csv"), None);
    }
}
