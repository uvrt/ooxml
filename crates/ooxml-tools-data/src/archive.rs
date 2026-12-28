//! Owns: a registered zip's members as the data tools read them ([`ZipSource`]): its
//! directory read from the file where it lies (`ooxml_zip::Archive::open_source`: positioned reads,
//! within the zip-bomb limits), each member classed as a data export (by its extension) or
//! skipped with why, and a data member streamed from the file -- inflated as it is read,
//! never whole, never past the size the directory states, its CRC-32 checked at the end.
//! Memory is a buffer's per reader, whatever the size of the zip or of a member.
//!
//! Must not: import a member (the session does), or know a tool.

use ooxml_data::Format;
use ooxml_zip::{Archive, Entry, Limits as ZipLimits, Method, ZipError};
use std::io::Read;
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

impl ArchiveError {
    /// The host's setting that bounds what was refused (ooxml-edit's `Limits`, by its field's
    /// name) and its value, where one does.
    pub(crate) fn setting(&self) -> Option<(&'static str, u64)> {
        let Self::Limit { what, limit, .. } = self else {
            return None;
        };
        let setting = match *what {
            "uncompressed size of an entry" | "uncompressed size of all entries" => "max_uncompressed_bytes",
            "compression ratio of an entry" => "max_compression_ratio",
            _ => return None,
        };
        Some((setting, *limit))
    }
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
    /// Its uncompressed bytes, as the directory states them.
    pub size: u64,
    /// Its place in the directory.
    place: usize,
}

/// A registered zip, read from its file: its directory, and its members' readers.
pub(crate) struct ZipSource {
    archive: Arc<Archive>,
    members: Vec<Member>,
}

impl ZipSource {
    /// The zip at `path`, its directory within `limits`.
    ///
    /// # Errors
    /// The file cannot be read; it is no zip, or goes past a limit.
    pub(crate) fn open(path: &Path, limits: &ZipLimits) -> Result<Self, ArchiveError> {
        let file = std::fs::File::open(path)
            .map_err(|e| ArchiveError::Unreadable(format!("the file cannot be read ({})", e.kind())))?;
        let archive = Archive::open_source(file, limits).map_err(|e| match e {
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
                size: e.meta().size,
                place,
            })
            .collect();
        Ok(Self {
            archive: Arc::new(archive),
            members,
        })
    }

    /// Its members (directories left out), in the directory's order.
    pub(crate) fn members(&self) -> &[Member] {
        &self.members
    }

    /// A reader of `member`: its bytes inflated as they are read from the file, at most the
    /// size the directory states, the CRC-32 checked at the end (its errors name the
    /// member, never a host path).
    ///
    /// # Errors
    /// The member cannot be read from the zip (encrypted, or another method).
    pub(crate) fn reader(&self, member: &Member) -> Result<impl Read + Send + '_, ArchiveError> {
        let entry = self
            .archive
            .entries()
            .get(member.place)
            .ok_or_else(|| ArchiveError::Unreadable(format!("{} is not in the zip", member.name)))?;
        self.archive
            .owned_reader(entry)
            .map_err(|e| ArchiveError::Unreadable(e.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_the_format() {
        assert_eq!(format_of("a/B.CSV"), Some(Format::Csv));
        assert_eq!(format_of("x.ndjson.zst"), Some(Format::Json));
        assert_eq!(format_of("x.tab"), Some(Format::Tsv));
        assert_eq!(format_of("readme.pdf"), None);
        assert_eq!(format_of("csv"), None);
    }
}
