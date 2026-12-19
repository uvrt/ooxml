//! Owns: reading an archive's structure -- the end of central directory record (ZIP64's
//! too), the central directory, and each entry's local record -- within [`ZipLimits`], with
//! the checks Python's zipfile makes (local and central names agree, entries do not
//! overlap) and the zip-bomb limits it does not.
//!
//! The structure is read through [`Source`]: the archive's bytes in memory
//! ([`Archive::read`]) or a `ReadAt` read where needed ([`Archive::open_source`]), with the
//! same checks for both; an entry's records and data are then read from where the bytes are
//! ([`Store`]).
//!
//! Must not: inflate (see `inflate`), or write.

use crate::source::{read_exact_at, InMemory, ReadAt};
use crate::stream::Window;
use crate::{cp437, ZipError};
use ooxml_base::ZipLimits;
use std::borrow::Cow;
use std::io;
use std::ops::Range;
use std::sync::Arc;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;
const END64_SIG: u32 = 0x0606_4b50;
const END64_LOCATOR_SIG: u32 = 0x0706_4b50;
const DESCRIPTOR_SIG: u32 = 0x0807_4b50;
/// The ZIP64 extended information extra field's tag.
const ZIP64_EXTRA: u16 = 0x0001;

/// How an entry's data is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// As it is (0).
    Stored,
    /// Deflated (8).
    Deflated,
    /// Another method, by its number (raw copy only).
    Other(u16),
}

impl Method {
    /// The method's number in a header.
    pub fn code(self) -> u16 {
        match self {
            Method::Stored => 0,
            Method::Deflated => 8,
            Method::Other(c) => c,
        }
    }

    fn from_code(code: u16) -> Method {
        match code {
            0 => Method::Stored,
            8 => Method::Deflated,
            c => Method::Other(c),
        }
    }
}

/// What the central directory says about an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryMeta {
    /// The name, decoded (UTF-8 when flagged so, else code page 437).
    pub name: String,
    /// The name's bytes as stored.
    pub raw_name: Box<[u8]>,
    /// "Version made by": the creating system (high byte) and specification version.
    pub version_made_by: u16,
    /// "Version needed to extract".
    pub version_needed: u16,
    /// General-purpose flags.
    pub flags: u16,
    /// The compression method.
    pub method: Method,
    /// MS-DOS time.
    pub dos_time: u16,
    /// MS-DOS date.
    pub dos_date: u16,
    /// CRC-32 of the uncompressed data.
    pub crc32: u32,
    /// Size of the stored data.
    pub compressed_size: u64,
    /// Size of the uncompressed data.
    pub size: u64,
    /// Internal file attributes.
    pub internal_attr: u16,
    /// External file attributes.
    pub external_attr: u32,
    /// The central record's extra field.
    pub extra: Box<[u8]>,
    /// The entry's comment.
    pub comment: Box<[u8]>,
}

impl EntryMeta {
    /// Whether this is a directory entry (its name ends with `/`).
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// An entry: its metadata and where its records are in the archive.
#[derive(Debug, Clone)]
pub struct Entry {
    meta: EntryMeta,
    /// The whole local record: header, name, extra, data and any data descriptor.
    local: Range<usize>,
    /// The stored data within the archive.
    data: Range<usize>,
    /// The central directory record.
    central: Range<usize>,
}

impl Entry {
    /// The metadata.
    pub fn meta(&self) -> &EntryMeta {
        &self.meta
    }
    pub(crate) fn data(&self) -> Range<usize> {
        self.data.clone()
    }
    pub(crate) fn local(&self) -> Range<usize> {
        self.local.clone()
    }
    pub(crate) fn central(&self) -> Range<usize> {
        self.central.clone()
    }
}

/// A read archive: its entries in central-directory order, and where its bytes are -- in
/// memory (shared, never copied: [`Archive::read`]) or left where they lie, read by
/// position when an entry is read ([`Archive::open_source`]).
#[derive(Clone)]
pub struct Archive {
    store: Store,
    entries: Vec<Entry>,
    comment: Range<usize>,
}

/// Where an archive's bytes are.
#[derive(Clone)]
pub(crate) enum Store {
    /// In memory, whole.
    Bytes(Arc<[u8]>),
    /// In a source read by position: its length, and the archive comment (read at open, at
    /// most 65,535 bytes).
    At {
        source: Arc<dyn ReadAt>,
        len: usize,
        comment: Box<[u8]>,
    },
}

impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let store = match &self.store {
            Store::Bytes(bytes) => format!("{} bytes in memory", bytes.len()),
            Store::At { len, .. } => format!("{len} bytes in a source"),
        };
        f.debug_struct("Archive")
            .field("store", &store)
            .field("entries", &self.entries)
            .field("comment", &self.comment())
            .finish()
    }
}

impl Store {
    /// Read into `buf` from `at`: how many bytes were read, 0 at or past the end.
    pub(crate) fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        match self {
            Store::Bytes(bytes) => InMemory(&**bytes).read_at(buf, at),
            Store::At { source, .. } => source.read_at(buf, at),
        }
    }

    /// The bytes `range`: borrowed in memory, read from a source.
    fn range(&self, range: Range<usize>) -> Result<Cow<'_, [u8]>, ZipError> {
        self.get(range.start, range.len())?
            .ok_or_else(|| malformed("entry bounds"))
    }

    /// The bytes `range` put at the end of `out`, read straight into it from a source; on an
    /// error, `out` is as it was.
    pub(crate) fn append(&self, range: Range<usize>, out: &mut Vec<u8>) -> Result<(), ZipError> {
        match self {
            Store::Bytes(bytes) => out.extend_from_slice(bytes.get(range).ok_or_else(|| malformed("entry bounds"))?),
            Store::At { source, len, .. } => {
                if range.end > *len || range.start > range.end {
                    return Err(malformed("entry bounds"));
                }
                let start = out.len();
                out.resize(start + range.len(), 0);
                let to = out.get_mut(start..).unwrap_or_default();
                if let Err(e) = read_exact_at(&**source, to, range.start as u64) {
                    out.truncate(start);
                    return Err(io_error(e));
                }
            }
        }
        Ok(())
    }
}

impl Source for Store {
    fn len(&self) -> usize {
        match self {
            Store::Bytes(bytes) => bytes.len(),
            Store::At { len, .. } => *len,
        }
    }
    fn get(&self, at: usize, n: usize) -> Result<Option<Cow<'_, [u8]>>, ZipError> {
        match self {
            Store::Bytes(bytes) => Source::get(&**bytes, at, n),
            Store::At { source, len, .. } => {
                let Some(end) = at.checked_add(n).filter(|&end| end <= *len) else {
                    return Ok(None);
                };
                let mut bytes = vec![0; end - at];
                read_exact_at(&**source, &mut bytes, at as u64).map_err(io_error)?;
                Ok(Some(Cow::Owned(bytes)))
            }
        }
    }
}

/// A source's read error as the archive's.
pub(crate) fn io_error(e: io::Error) -> ZipError {
    ZipError::Io(e.to_string())
}

/// An archive's bytes, read by position: in memory, or from a file as they are needed.
pub(crate) trait Source {
    /// The archive's length.
    fn len(&self) -> usize;
    /// `n` bytes at `at`, or `None` where they run past the end.
    fn get(&self, at: usize, n: usize) -> Result<Option<Cow<'_, [u8]>>, ZipError>;
}

impl Source for [u8] {
    fn len(&self) -> usize {
        <[u8]>::len(self)
    }
    fn get(&self, at: usize, n: usize) -> Result<Option<Cow<'_, [u8]>>, ZipError> {
        Ok(at
            .checked_add(n)
            .and_then(|end| <[u8]>::get(self, at..end))
            .map(Cow::Borrowed))
    }
}

/// Little-endian fields read from a source, refusing to read past its end.
struct Fields<'a, S: Source + ?Sized> {
    s: &'a S,
    at: usize,
}

impl<'a, S: Source + ?Sized> Fields<'a, S> {
    fn new(s: &'a S, at: usize) -> Self {
        Fields { s, at }
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], ZipError> {
        let b = self
            .s
            .get(self.at, N)?
            .and_then(|b| <[u8; N]>::try_from(&*b).ok())
            .ok_or_else(|| malformed("a record runs past the end of the archive"))?;
        self.at += N;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16, ZipError> {
        self.take::<2>().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, ZipError> {
        self.take::<4>().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, ZipError> {
        self.take::<8>().map(u64::from_le_bytes)
    }
    fn bytes(&mut self, n: usize) -> Result<Cow<'a, [u8]>, ZipError> {
        let b = self
            .s
            .get(self.at, n)?
            .ok_or_else(|| malformed("a field runs past the end of the archive"))?;
        self.at += n;
        Ok(b)
    }
}

fn malformed(message: &str) -> ZipError {
    ZipError::Malformed(message.to_owned())
}

fn to_usize(v: u64) -> Result<usize, ZipError> {
    usize::try_from(v).map_err(|_| malformed("an offset does not fit this platform"))
}

/// Where the central directory is, and how many entries it holds.
struct Directory {
    offset: u64,
    size: u64,
    count: u64,
    comment: Range<usize>,
}

/// An archive's entries, in central-directory order, and where its comment is: read within
/// `limits`, every check made, nothing inflated.
pub(crate) fn structure<S: Source + ?Sized>(
    src: &S,
    limits: &ZipLimits,
) -> Result<(Vec<Entry>, Range<usize>), ZipError> {
    let dir = end_of_directory(src)?;
    if dir.count > limits.max_entries as u64 {
        return Err(ZipError::Limit {
            what: "entries",
            limit: limits.max_entries as u64,
        });
    }
    let mut entries = Vec::with_capacity(to_usize(dir.count)?.min(1 << 16));
    let mut at = to_usize(dir.offset)?;
    let end = at
        .checked_add(to_usize(dir.size)?)
        .ok_or_else(|| malformed("central directory size"))?;
    let mut total: u64 = 0;
    for _ in 0..dir.count {
        let entry = central_record(src, at)?;
        check_limits(&entry.meta, limits, &mut total)?;
        at = entry.central.end;
        entries.push(entry);
    }
    if at > end {
        return Err(malformed("the central directory is longer than its stated size"));
    }
    check_overlaps(&entries, dir.offset)?;
    Ok((entries, dir.comment))
}

impl Archive {
    /// Read an archive's structure within `limits`. Nothing is inflated.
    pub fn read(bytes: Arc<[u8]>, limits: &ZipLimits) -> Result<Archive, ZipError> {
        let (entries, comment) = structure(&*bytes, limits)?;
        Ok(Archive {
            store: Store::Bytes(bytes),
            entries,
            comment,
        })
    }

    /// Read the structure of the archive in `source` (a file, bytes in memory: any
    /// [`ReadAt`]) where it lies, within `limits`: the checks of [`Archive::read`] and the
    /// same errors for the same bytes; [`ZipError::Io`] where the source cannot be read.
    /// Nothing is inflated, and nothing but the structure is read: an entry's data is read
    /// from the source when the entry is ([`Archive::owned_reader`],
    /// [`Archive::read_entry`]), by position, from any thread.
    ///
    /// # Errors
    /// As [`Archive::read`], and the source's.
    pub fn open_source(source: impl ReadAt + 'static, limits: &ZipLimits) -> Result<Archive, ZipError> {
        let len = source.len().map_err(io_error)?;
        let len = usize::try_from(len).map_err(|_| malformed("an offset does not fit this platform"))?;
        let (entries, comment) = structure(&Window::new(&source, len), limits)?;
        let source: Arc<dyn ReadAt> = Arc::new(source);
        let mut store = Store::At {
            source,
            len,
            comment: Box::default(),
        };
        let text: Box<[u8]> = store.range(comment.clone())?.into();
        if let Store::At { comment, .. } = &mut store {
            *comment = text;
        }
        Ok(Archive {
            store,
            entries,
            comment,
        })
    }

    pub(crate) fn store(&self) -> &Store {
        &self.store
    }

    /// The entries, in central-directory order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The archive's bytes, where they are in memory ([`Archive::read`]); `None` for an
    /// archive read where it lies ([`Archive::open_source`]).
    pub fn bytes(&self) -> Option<&Arc<[u8]>> {
        match &self.store {
            Store::Bytes(bytes) => Some(bytes),
            Store::At { .. } => None,
        }
    }

    /// The archive comment.
    pub fn comment(&self) -> &[u8] {
        match &self.store {
            Store::Bytes(bytes) => bytes.get(self.comment.clone()).unwrap_or_default(),
            Store::At { comment, .. } => comment,
        }
    }

    /// An entry's stored (compressed) data: borrowed in memory, read from a source.
    ///
    /// # Errors
    /// The source's.
    pub fn stored_data(&self, entry: &Entry) -> Result<Cow<'_, [u8]>, ZipError> {
        self.store.range(entry.data.clone())
    }

    /// Whether `entry` (of this archive) and `theirs` (of `other`) store the same data,
    /// compared a piece at a time: neither is held whole. A source that cannot be read
    /// answers `false`.
    pub fn same_stored(&self, entry: &Entry, other: &Archive, theirs: &Entry) -> bool {
        let (mine, them) = (entry.data.clone(), theirs.data.clone());
        if mine.len() != them.len() {
            return false;
        }
        if let (Store::Bytes(a), Store::Bytes(b)) = (&self.store, &other.store) {
            return a.get(mine) == b.get(them);
        }
        const PIECE: usize = 64 << 10;
        let mut at = 0;
        while at < mine.len() {
            let n = PIECE.min(mine.len() - at);
            let (Ok(Some(a)), Ok(Some(b))) = (self.store.get(mine.start + at, n), other.store.get(them.start + at, n))
            else {
                return false;
            };
            if a != b {
                return false;
            }
            at += n;
        }
        true
    }

    /// Whether `entry`'s records may be copied as they are where its content is written
    /// again unchanged: its local header holds its sizes and CRC-32 (no data descriptor,
    /// flag bit 3, here or in the central record), the central record's, and no ZIP64 extra
    /// field where no size needs one -- what MS-FSSHTTPD's ZIP chunking reads from the
    /// header (ooxml-common 0.x's Python `zipparts.local_record`, its `copyable`: the same
    /// rule; frozen reference).
    pub fn header_copyable(&self, entry: &Entry) -> bool {
        let meta = &entry.meta;
        let mut f = Fields::new(&self.store, entry.local.start + 6);
        let read = (|| -> Result<_, ZipError> {
            let flags = f.u16()?;
            let _method_time_date = (f.u16()?, f.u16()?, f.u16()?);
            let (crc, compressed, size) = (f.u32()?, f.u32()?, f.u32()?);
            let (name_len, extra_len) = (usize::from(f.u16()?), usize::from(f.u16()?));
            let _name = f.bytes(name_len)?;
            let extra = f.bytes(extra_len)?;
            Ok((flags, crc, compressed, size, extra))
        })();
        let Ok((flags, crc, compressed, size, extra)) = read else {
            return false;
        };
        if (flags | meta.flags) & 0x8 != 0 {
            return false;
        }
        if (crc, u64::from(compressed), u64::from(size)) != (meta.crc32, meta.compressed_size, meta.size) {
            return false;
        }
        let zip64 = extra_ids(&extra).any(|tag| tag == ZIP64_EXTRA);
        !zip64
    }
}

/// The tags of an extra field's blocks.
fn extra_ids(extra: &[u8]) -> impl Iterator<Item = u16> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let tag = u16::from_le_bytes(extra.get(at..at + 2)?.try_into().ok()?);
        let len = usize::from(u16::from_le_bytes(extra.get(at + 2..at + 4)?.try_into().ok()?));
        at += 4 + len;
        Some(tag)
    })
}

fn check_limits(meta: &EntryMeta, limits: &ZipLimits, total: &mut u64) -> Result<(), ZipError> {
    if meta.size > limits.max_entry_size {
        return Err(ZipError::Limit {
            what: "uncompressed size of an entry",
            limit: limits.max_entry_size,
        });
    }
    *total = total.saturating_add(meta.size);
    if *total > limits.max_total_size {
        return Err(ZipError::Limit {
            what: "uncompressed size of all entries",
            limit: limits.max_total_size,
        });
    }
    if meta.size > limits.ratio_floor && meta.size / meta.compressed_size.max(1) > limits.max_ratio {
        return Err(ZipError::Limit {
            what: "compression ratio of an entry",
            limit: limits.max_ratio,
        });
    }
    Ok(())
}

/// Local records must not overlap one another or the central directory (zip bombs that
/// share data between entries).
fn check_overlaps(entries: &[Entry], directory: u64) -> Result<(), ZipError> {
    let mut spans: Vec<Range<usize>> = entries.iter().map(|e| e.local.clone()).collect();
    spans.sort_by_key(|r| r.start);
    let directory = to_usize(directory)?;
    for pair in spans.windows(2) {
        if let [a, b] = pair {
            if a.end > b.start {
                return Err(malformed("overlapped entries"));
            }
        }
    }
    if spans.last().is_some_and(|r| r.end > directory) {
        return Err(malformed("an entry overlaps the central directory"));
    }
    Ok(())
}

fn end_of_directory<S: Source + ?Sized>(src: &S) -> Result<Directory, ZipError> {
    // the record is 22 bytes plus a comment of at most 65,535: read that tail at once
    let len = src.len();
    let floor = len.saturating_sub(22 + 65_535);
    let tail = src.get(floor, len - floor)?.unwrap_or_default();
    let found = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| tail.get(i..i + 4) == Some(&END_SIG.to_le_bytes()[..]))
        .ok_or(ZipError::NotZip)?;
    let at = floor + found;
    let mut f = Fields::new(&*tail, found + 4);
    let (disk, dir_disk) = (f.u16()?, f.u16()?);
    let (_count_here, count) = (f.u16()?, f.u16()?);
    let (size, offset) = (f.u32()?, f.u32()?);
    let comment_len = usize::from(f.u16()?);
    let comment = at + 22..(at + 22 + comment_len).min(len);
    if disk != 0 || dir_disk != 0 {
        return Err(ZipError::Unsupported("archives split over several disks".into()));
    }
    let mut dir = Directory {
        offset: u64::from(offset),
        size: u64::from(size),
        count: u64::from(count),
        comment,
    };
    if count == 0xFFFF || size == u32::MAX || offset == u32::MAX {
        zip64_directory(src, at, &mut dir)?;
    }
    Ok(dir)
}

fn zip64_directory<S: Source + ?Sized>(src: &S, end_at: usize, dir: &mut Directory) -> Result<(), ZipError> {
    let locator = end_at.checked_sub(20).ok_or_else(|| malformed("no ZIP64 locator"))?;
    let mut f = Fields::new(src, locator);
    if f.u32()? != END64_LOCATOR_SIG {
        return Ok(());
    }
    let _disk = f.u32()?;
    let mut g = Fields::new(src, to_usize(f.u64()?)?);
    if g.u32()? != END64_SIG {
        return Err(malformed("the ZIP64 end of central directory record is missing"));
    }
    let _record_size = g.u64()?;
    let (_made_by, _needed, _disk, _dir_disk) = (g.u16()?, g.u16()?, g.u32()?, g.u32()?);
    let (_count_here, count, size, offset) = (g.u64()?, g.u64()?, g.u64()?, g.u64()?);
    *dir = Directory {
        offset,
        size,
        count,
        comment: dir.comment.clone(),
    };
    Ok(())
}

/// The central record at `at`, its local record located and checked.
fn central_record<S: Source + ?Sized>(src: &S, at: usize) -> Result<Entry, ZipError> {
    let mut f = Fields::new(src, at);
    if f.u32()? != CENTRAL_SIG {
        return Err(malformed("a central directory record has a bad signature"));
    }
    let (version_made_by, version_needed, flags, method) = (f.u16()?, f.u16()?, f.u16()?, f.u16()?);
    let (dos_time, dos_date, crc32) = (f.u16()?, f.u16()?, f.u32()?);
    let (mut compressed_size, mut size) = (u64::from(f.u32()?), u64::from(f.u32()?));
    let (name_len, extra_len, comment_len) = (usize::from(f.u16()?), usize::from(f.u16()?), usize::from(f.u16()?));
    let (_disk, internal_attr, external_attr) = (f.u16()?, f.u16()?, f.u32()?);
    let mut local_offset = u64::from(f.u32()?);
    let raw_name: Box<[u8]> = Box::from(&*f.bytes(name_len)?);
    let extra: Box<[u8]> = Box::from(&*f.bytes(extra_len)?);
    let comment: Box<[u8]> = Box::from(&*f.bytes(comment_len)?);
    zip64_extra(&extra, &mut size, &mut compressed_size, &mut local_offset)?;
    let name = if flags & 0x800 != 0 {
        String::from_utf8(raw_name.to_vec()).map_err(|_| malformed("an entry name flagged UTF-8 is not"))?
    } else {
        cp437::decode(&raw_name)
    };
    let meta = EntryMeta {
        name,
        raw_name,
        version_made_by,
        version_needed,
        flags,
        method: Method::from_code(method),
        dos_time,
        dos_date,
        crc32,
        compressed_size,
        size,
        internal_attr,
        external_attr,
        extra,
        comment,
    };
    let (local, data) = local_record(src, to_usize(local_offset)?, &meta)?;
    Ok(Entry {
        meta,
        local,
        data,
        central: at..f.at,
    })
}

/// The ZIP64 extended information extra field's values for the fields stored as 0xFFFFFFFF.
fn zip64_extra(extra: &[u8], size: &mut u64, compressed: &mut u64, offset: &mut u64) -> Result<(), ZipError> {
    let mut f = Fields::new(extra, 0);
    while f.at + 4 <= extra.len() {
        let (id, len) = (f.u16()?, usize::from(f.u16()?));
        let body = f.bytes(len)?;
        if id != 0x0001 {
            continue;
        }
        let mut g = Fields::new(&*body, 0);
        for field in [size, compressed, offset] {
            if *field == u64::from(u32::MAX) {
                *field = g.u64()?;
            }
        }
        break;
    }
    Ok(())
}

/// The local record of `meta` at `at`: its whole span and its data's span.
fn local_record<S: Source + ?Sized>(
    src: &S,
    at: usize,
    meta: &EntryMeta,
) -> Result<(Range<usize>, Range<usize>), ZipError> {
    let mut f = Fields::new(src, at);
    if f.u32()? != LOCAL_SIG {
        return Err(malformed("a local header has a bad signature"));
    }
    f.at += 22;
    let (name_len, extra_len) = (usize::from(f.u16()?), usize::from(f.u16()?));
    if *f.bytes(name_len)? != *meta.raw_name {
        return Err(malformed("an entry's local and central names differ"));
    }
    f.at += extra_len;
    let start = f.at;
    let end = start
        .checked_add(to_usize(meta.compressed_size)?)
        .ok_or_else(|| malformed("entry size"))?;
    if end > src.len() {
        return Err(malformed("an entry's data is cut short"));
    }
    let mut record_end = end;
    if meta.flags & 0x8 != 0 {
        // a data descriptor: optional signature, CRC-32, then two sizes (8 bytes each with ZIP64)
        let mut d = Fields::new(src, end);
        let signed = d.u32()? == DESCRIPTOR_SIG;
        let sizes = if meta.extra_has_zip64() { 16 } else { 8 };
        record_end = end + usize::from(signed) * 4 + 4 + sizes;
        if record_end > src.len() {
            return Err(malformed("an entry's data descriptor is cut short"));
        }
    }
    Ok((at..record_end, start..end))
}

impl EntryMeta {
    fn extra_has_zip64(&self) -> bool {
        let mut f = Fields::new(&*self.extra, 0);
        while let (Ok(id), Ok(len)) = (f.u16(), f.u16()) {
            if id == 0x0001 {
                return true;
            }
            f.at += usize::from(len);
        }
        false
    }
}
