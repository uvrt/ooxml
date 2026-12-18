//! Owns: [`StreamedPackage`], an OPC package read where it lies (any [`ReadAt`]: a file,
//! bytes in memory) for reading only: its part names as [`Package`](crate::Package) names
//! them, its content types (`[Content_Types].xml` read alone, at open), a part's
//! relationships read when asked, a part streamed by an owned entry reader, small parts
//! whole, media descriptors (format and pixel size from an inflated prefix), a part's
//! SHA-256 digest (inflated once through a small buffer, kept per part); the
//! refusals before any of it ([`StreamError`]: an encrypted package, a legacy binary file,
//! no OPC package), typed.
//!
//! Must not: inflate a part nobody asked for, hold a part beyond the call that read it
//! (a digest keeps 32 bytes of it),
//! cap the package's size beyond the limits it is given, or write.

use crate::compound::{compound_file, CompoundFile};
use crate::media::{image_info_from, ImageFormat, MEDIA_PREFIX};
use crate::name::{normalize, rels_for};
use crate::{ContentTypes, Relationship, Relationships, CONTENT_TYPES_PART};
use ooxml_base::Limits;
use ooxml_xml::{parse, Tree, XmlError};
use ooxml_zip::{EntryMeta, OwnedEntryReader, ReadAt, SourceArchive, ZipError};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, Read};
use std::sync::{Arc, Mutex, PoisonError};
use thiserror::Error;

/// The relationship types of a picture (transitional and strict).
const IMAGE_TYPES: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
    "http://purl.oclc.org/ooxml/officeDocument/relationships/image",
];

/// Why a package cannot be read as a streamed package, or a part of it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StreamError {
    /// An encrypted (password-protected) package: a compound file holding an
    /// `EncryptedPackage` stream.
    #[error("an encrypted (password-protected) file; remove the password and save it again")]
    Encrypted,
    /// A compound file holding no encrypted package: a legacy binary document (`.doc`,
    /// `.xls`, `.ppt`).
    #[error("a legacy binary file (a compound file, not an OPC package); save it in the current format")]
    LegacyBinary,
    /// Not an OPC package: no ZIP archive, or one without `[Content_Types].xml`.
    #[error("not an OPC package: {0}")]
    NotOpc(String),
    /// A limit on untrusted input was exceeded.
    #[error("limit exceeded: {what} (limit {limit})")]
    Limit {
        /// Which limit.
        what: &'static str,
        /// Its value.
        limit: u64,
    },
    /// The file, or a part's data, is damaged.
    #[error("damaged: {}{message}", part.as_ref().map(|p| format!("{p}: ")).unwrap_or_default())]
    Corrupt {
        /// The part, where one is.
        part: Option<String>,
        /// What is wrong.
        message: String,
    },
    /// A ZIP feature not read (an encrypted entry, a compression method other than stored
    /// and deflate).
    #[error("not supported: {0}")]
    Unsupported(String),
    /// The source could not be read.
    #[error("the file could not be read: {0}")]
    Io(String),
    /// Two entries name one part.
    #[error("two entries name the part {0:?}")]
    DuplicatePart(String),
    /// No part of that name.
    #[error("no part {0:?}")]
    NoPart(String),
    /// A part's XML.
    #[error("{part}: {error}")]
    Xml {
        /// The part.
        part: String,
        /// What its parser said.
        error: XmlError,
    },
}

impl StreamError {
    /// The error a part's reader ([`StreamedPackage::reader`]) gave, typed: a damaged entry
    /// as [`StreamError::Corrupt`], the source's as [`StreamError::Io`].
    #[must_use]
    pub fn read_error(error: io::Error) -> StreamError {
        match error.get_ref().and_then(|e| e.downcast_ref::<ZipError>()) {
            Some(zip) => zip.clone().into(),
            None => StreamError::Io(error.to_string()),
        }
    }
}

impl From<ZipError> for StreamError {
    fn from(error: ZipError) -> StreamError {
        match error {
            ZipError::NotZip => StreamError::NotOpc("not a ZIP archive".into()),
            ZipError::Malformed(message) => StreamError::Corrupt { part: None, message },
            ZipError::Limit { what, limit } => StreamError::Limit { what, limit },
            ZipError::Corrupt { name, message } => StreamError::Corrupt {
                part: Some(name),
                message,
            },
            ZipError::Unsupported(message) => StreamError::Unsupported(message),
            ZipError::Io(message) => StreamError::Io(message),
            other @ ZipError::Signature { .. } => StreamError::Corrupt {
                part: None,
                message: other.to_string(),
            },
        }
    }
}

/// What a picture part is, read without decoding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    /// Its part name.
    pub part: String,
    /// Its content type, as the package declares it.
    pub content_type: Option<String>,
    /// Its size in the archive.
    pub compressed_size: u64,
    /// Its size.
    pub size: u64,
    /// Its format, from its first bytes.
    pub format: Option<ImageFormat>,
    /// Its width and height in pixels, from its header (PNG, JPEG, GIF, BMP, WebP), where
    /// found within [`MEDIA_PREFIX`] bytes.
    pub pixels: Option<(u64, u64)>,
    /// The SHA-256 digest of its bytes (uncompressed), where asked for.
    pub sha256: Option<[u8; 32]>,
}

/// The buffer a digest inflates a part through.
const DIGEST_BUFFER: usize = 64 << 10;

/// An OPC package read where it lies, for reading: parts stay in the source until a reader
/// streams them. Shareable across threads where its source is.
pub struct StreamedPackage<R: ReadAt> {
    archive: Arc<SourceArchive<R>>,
    /// Each part's entry (directory entries too, under their names as stored).
    entries: HashMap<String, usize>,
    /// The part names, in archive order, directory entries left out.
    names: Vec<String>,
    content_types: ContentTypes,
    limits: Limits,
    /// The digests computed so far, by entry: 32 bytes a part hashed, dropped with the
    /// package.
    digests: Mutex<HashMap<usize, [u8; 32]>>,
}

impl<R: ReadAt> std::fmt::Debug for StreamedPackage<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamedPackage")
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

impl<R: ReadAt> StreamedPackage<R> {
    /// Open the package in `source` within `limits` (its archive's and its XML's; no other
    /// bound on the package's size): refused when it is encrypted, a legacy binary file or
    /// no OPC package; reads the archive's structure and `[Content_Types].xml`, nothing else.
    ///
    /// # Errors
    /// [`StreamError::Encrypted`], [`StreamError::LegacyBinary`], [`StreamError::NotOpc`],
    /// the archive's errors, two entries naming one part, `[Content_Types].xml`'s XML.
    pub fn open(source: R, limits: &Limits) -> Result<StreamedPackage<R>, StreamError> {
        match compound_file(&source).map_err(|e| StreamError::Io(e.to_string()))? {
            None => {}
            Some(CompoundFile::Encrypted) => return Err(StreamError::Encrypted),
            Some(CompoundFile::Streams(_)) => return Err(StreamError::LegacyBinary),
            Some(CompoundFile::Damaged) => {
                return Err(StreamError::Corrupt {
                    part: None,
                    message: "a compound file whose directory cannot be read".into(),
                })
            }
        }
        let archive = Arc::new(SourceArchive::open(source, &limits.zip)?);
        let mut entries = HashMap::with_capacity(archive.entries().len());
        let mut names = Vec::with_capacity(archive.entries().len());
        for (index, entry) in archive.entries().iter().enumerate() {
            let meta = entry.meta();
            // as the in-memory package names its slots
            let name = if meta.is_dir() {
                meta.name.clone()
            } else {
                normalize(&meta.name)
            };
            if entries.insert(name.clone(), index).is_some() {
                return Err(StreamError::DuplicatePart(name));
            }
            if !meta.is_dir() {
                names.push(name);
            }
        }
        let mut package = StreamedPackage {
            archive,
            entries,
            names,
            content_types: ContentTypes::default(),
            limits: *limits,
            digests: Mutex::new(HashMap::new()),
        };
        let Some(types) = package.tree(CONTENT_TYPES_PART)? else {
            return Err(StreamError::NotOpc(format!("the archive has no {CONTENT_TYPES_PART}")));
        };
        package.content_types = ContentTypes::from_element(types.root());
        Ok(package)
    }

    /// The limits the package reads within.
    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The part names, in archive order (directory entries left out), as
    /// [`Package::part_names`](crate::Package::part_names) gives them.
    #[must_use]
    pub fn part_names(&self) -> &[String] {
        &self.names
    }

    /// Whether the package has the part `name` (any spelling of it).
    #[must_use]
    pub fn has_part(&self, name: &str) -> bool {
        self.entries.contains_key(&normalize(name))
    }

    /// The package's content types.
    #[must_use]
    pub fn content_types(&self) -> &ContentTypes {
        &self.content_types
    }

    /// The content type of `part`, as the package declares it.
    #[must_use]
    pub fn content_type(&self, part: &str) -> Option<&str> {
        self.content_types.of(part)
    }

    /// The archive entry of `part` (its sizes, compressed and not, and its CRC-32).
    #[must_use]
    pub fn entry(&self, part: &str) -> Option<&EntryMeta> {
        let index = *self.entries.get(&normalize(part))?;
        self.archive.entries().get(index).map(|e| e.meta())
    }

    /// A reader of `part`'s bytes, streamed from the source and inflated as read (no more
    /// than its stated size, its CRC-32 checked at the end), holding the package's archive:
    /// it can outlive the package and move to another thread. Its errors are
    /// [`io::Error`]s; [`StreamError::read_error`] types them.
    ///
    /// # Errors
    /// [`StreamError::NoPart`], [`StreamError::Unsupported`] for an encrypted entry or another
    /// compression method.
    pub fn reader(&self, part: &str) -> Result<OwnedEntryReader<R>, StreamError> {
        let name = normalize(part);
        let entry = self
            .entries
            .get(&name)
            .and_then(|i| self.archive.entries().get(*i))
            .ok_or(StreamError::NoPart(name))?;
        Ok(self.archive.owned_reader(entry)?)
    }

    /// `part`'s bytes, whole (for small parts: content types, relationships, styles);
    /// `None` when there is no such part.
    ///
    /// # Errors
    /// The archive's or the source's.
    pub fn read(&self, part: &str) -> Result<Option<Vec<u8>>, StreamError> {
        let Some(size) = self.entry(part).map(|m| m.size) else {
            return Ok(None);
        };
        let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        self.reader(part)?
            .read_to_end(&mut bytes)
            .map_err(StreamError::read_error)?;
        Ok(Some(bytes))
    }

    /// `part` parsed whole within the XML limits; `None` when there is no such part.
    ///
    /// # Errors
    /// As [`read`](Self::read), and the part's XML.
    pub fn tree(&self, part: &str) -> Result<Option<Tree>, StreamError> {
        let Some(bytes) = self.read(part)? else {
            return Ok(None);
        };
        parse(&bytes, &self.limits.xml)
            .map(Some)
            .map_err(|error| StreamError::Xml {
                part: normalize(part),
                error,
            })
    }

    /// The relationships of the part `source` (`""` for the package's own), read from its
    /// relationships part now, as [`Package::relationships`](crate::Package::relationships)
    /// reads them; none where it has no relationships part.
    ///
    /// # Errors
    /// As [`tree`](Self::tree) of the relationships part.
    pub fn relationships(&self, source: &str) -> Result<Relationships, StreamError> {
        let source = if source.is_empty() {
            String::new()
        } else {
            normalize(source)
        };
        let Some(tree) = self.tree(&rels_for(&source))? else {
            return Ok(Relationships::default());
        };
        Ok(Relationships::of(&source, tree.root()))
    }

    /// The picture relationships of the part `source`, in document order: an internal one's
    /// part in [`Relationship::target_part`], an external one ([`Relationship::external`],
    /// `TargetMode="External"`) by its URI, never fetched.
    ///
    /// # Errors
    /// As [`relationships`](Self::relationships).
    pub fn image_links(&self, source: &str) -> Result<Vec<Relationship>, StreamError> {
        Ok(self
            .relationships(source)?
            .iter()
            .filter(|r| IMAGE_TYPES.contains(&r.rel_type.as_str()))
            .cloned()
            .collect())
    }

    /// The picture part `part` described: sizes from the archive, format and pixel size from
    /// at most [`MEDIA_PREFIX`] bytes of it inflated (no other part is read, nothing is
    /// decoded), no digest; `None` when there is no such part.
    ///
    /// # Errors
    /// The archive's or the source's, reading that prefix.
    pub fn media(&self, part: &str) -> Result<Option<Media>, StreamError> {
        let Some(meta) = self.entry(part) else {
            return Ok(None);
        };
        let (compressed_size, size) = (meta.compressed_size, meta.size);
        let info = image_info_from(self.reader(part)?, MEDIA_PREFIX).map_err(StreamError::read_error)?;
        let part = normalize(part);
        Ok(Some(Media {
            content_type: self.content_type(&part).map(str::to_owned),
            part,
            compressed_size,
            size,
            format: info.format,
            pixels: info.pixels,
            sha256: None,
        }))
    }

    /// Every part declared an image (a content type `image/...`), described as
    /// [`media`](Self::media) describes it, in archive order; with `hash`, each with its
    /// [`digest`](Self::digest).
    ///
    /// # Errors
    /// As [`media`](Self::media) and [`digest`](Self::digest).
    pub fn media_parts(&self, hash: bool) -> Result<Vec<Media>, StreamError> {
        let images = self
            .names
            .iter()
            .filter(|n| self.content_type(n).is_some_and(|t| t.starts_with("image/")));
        self.described(images.map(String::as_str), hash)
    }

    /// The parts `parts` (each once, any spelling; those the package lacks left out)
    /// described as [`media`](Self::media) describes them, in archive order, so a file is
    /// read forward; with `hash`, each with its [`digest`](Self::digest).
    ///
    /// # Errors
    /// As [`media`](Self::media) and [`digest`](Self::digest).
    pub fn describe<'a>(
        &self,
        parts: impl IntoIterator<Item = &'a str>,
        hash: bool,
    ) -> Result<Vec<Media>, StreamError> {
        let mut found: Vec<(usize, &str)> = parts
            .into_iter()
            .filter_map(|p| Some((*self.entries.get(&normalize(p))?, p)))
            .collect();
        found.sort_unstable_by_key(|(index, _)| *index);
        found.dedup_by_key(|(index, _)| *index);
        self.described(found.into_iter().map(|(_, p)| p), hash)
    }

    fn described<'a>(&self, parts: impl Iterator<Item = &'a str>, hash: bool) -> Result<Vec<Media>, StreamError> {
        let mut out = Vec::new();
        for part in parts {
            let Some(mut media) = self.media(part)? else { continue };
            if hash {
                media.sha256 = self.digest(part)?;
            }
            out.push(media);
        }
        Ok(out)
    }

    /// The SHA-256 digest of `part`'s bytes, uncompressed (so the same bytes give the same
    /// digest in any package): the part inflated once, through a 64 KiB buffer, on the first
    /// call; later calls give the one kept. `None` when there is no such part.
    ///
    /// # Errors
    /// The archive's or the source's, reading the part.
    pub fn digest(&self, part: &str) -> Result<Option<[u8; 32]>, StreamError> {
        let Some(index) = self.entries.get(&normalize(part)).copied() else {
            return Ok(None);
        };
        if let Some(digest) = self.kept(index) {
            return Ok(Some(digest));
        }
        // hashed without the lock: two threads asking at once both hash it, alike
        let mut reader = self.reader(part)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; DIGEST_BUFFER];
        loop {
            let read = reader.read(&mut buffer).map_err(StreamError::read_error)?;
            let Some(bytes) = buffer.get(..read).filter(|b| !b.is_empty()) else {
                break;
            };
            hasher.update(bytes);
        }
        let digest: [u8; 32] = hasher.finalize().into();
        self.digests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(index, digest);
        Ok(Some(digest))
    }

    /// The digest of `part` where one was computed already (no part is read).
    #[must_use]
    pub fn digest_kept(&self, part: &str) -> Option<[u8; 32]> {
        self.kept(*self.entries.get(&normalize(part))?)
    }

    fn kept(&self, index: usize) -> Option<[u8; 32]> {
        self.digests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&index)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compound::tests::compound;
    use ooxml_zip::{InMemory, Method, NewEntry, Writer};

    fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = Writer::new();
        for (name, data) in parts {
            let entry = NewEntry {
                name: (*name).into(),
                method: Method::Deflated,
                dos_time: 0,
                dos_date: 33,
                external_attr: 0,
                create_system: 0,
            };
            w.add(&entry, data).unwrap();
        }
        w.finish(b"").unwrap()
    }

    fn open(bytes: &[u8]) -> Result<StreamedPackage<InMemory<&[u8]>>, StreamError> {
        StreamedPackage::open(InMemory(bytes), &Limits::default())
    }

    #[test]
    fn what_is_no_opc_package_is_refused_by_kind() {
        let encrypted = compound(&["EncryptionInfo", "EncryptedPackage"]);
        assert_eq!(open(&encrypted).unwrap_err(), StreamError::Encrypted);
        let legacy = compound(&["WordDocument", "1Table"]);
        assert_eq!(open(&legacy).unwrap_err(), StreamError::LegacyBinary);
        let mut damaged = compound(&["WordDocument"]);
        damaged.truncate(600);
        assert!(matches!(
            open(&damaged).unwrap_err(),
            StreamError::Corrupt { part: None, .. }
        ));
        assert!(matches!(
            open(b"plain text, no archive").unwrap_err(),
            StreamError::NotOpc(_)
        ));
        assert!(matches!(open(b"").unwrap_err(), StreamError::NotOpc(_)));
        let no_types = zip(&[("word/document.xml", b"<a/>")]);
        assert!(matches!(open(&no_types).unwrap_err(), StreamError::NotOpc(m) if m.contains("[Content_Types].xml")));
        let bad_types = zip(&[("[Content_Types].xml", b"<Types")]);
        assert!(
            matches!(open(&bad_types).unwrap_err(), StreamError::Xml { part, .. } if part == "[Content_Types].xml")
        );
        let twice = zip(&[
            ("[Content_Types].xml", b"<Types/>"),
            ("a.xml", b"<a/>"),
            ("/a.xml", b"<b/>"),
        ]);
        assert_eq!(open(&twice).unwrap_err(), StreamError::DuplicatePart("a.xml".into()));
    }

    #[test]
    fn archive_errors_map_by_kind() {
        let bytes = zip(&[("[Content_Types].xml", b"<Types/>"), ("a.xml", &[b'a'; 5000])]);
        let mut limits = Limits::default();
        limits.zip.max_entries = 1;
        assert!(matches!(
            StreamedPackage::open(InMemory(&bytes[..]), &limits).unwrap_err(),
            StreamError::Limit { what: _, limit: 1 }
        ));
        let mut cut = bytes.clone();
        cut.truncate(bytes.len() - 10);
        assert!(matches!(
            open(&cut).unwrap_err(),
            StreamError::Corrupt { part: None, .. } | StreamError::NotOpc(_)
        ));
        // a part whose data is damaged: its reader says so, typed
        let package = open(&bytes).unwrap();
        assert_eq!(package.read("nothing.xml").unwrap(), None);
        assert_eq!(
            package.reader("nothing.xml").unwrap_err(),
            StreamError::NoPart("nothing.xml".into())
        );
        let read = io::Error::new(
            io::ErrorKind::InvalidData,
            ZipError::Corrupt {
                name: "a.xml".into(),
                message: "bad CRC-32".into(),
            },
        );
        assert_eq!(
            StreamError::read_error(read),
            StreamError::Corrupt {
                part: Some("a.xml".into()),
                message: "bad CRC-32".into()
            }
        );
    }
}
