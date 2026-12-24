//! Owns: [`Pieces`] -- a part's bytes held as pieces of shared buffers: a head, a run of
//! [`Piece`]s and a tail, read end to end. A writer that changes a few pieces of a large part
//! (a sheet's rows) makes its next version from the last one's, sharing every buffer and every
//! chunk of the run it did not change, so a version costs what it changed, and the part is
//! never held as a tree unless a reader asks for one ([`crate::Package::tree`], parsed once).
//! Each piece carries a key and a span its maker gives it (a row's number and the first and
//! last of its cells' columns); each chunk keeps what its pieces' keys and spans come to
//! ([`Extent`]), made when the chunk is, so a version is its next writer's index: a piece
//! found by key, and the extent of the whole run, without reading every piece. This crate
//! never reads what a key or a span means.
//!
//!
//! A piece's bytes are a range of a buffer held, or of an archive entry not held
//! ([`Piece::marked`]: read again from the entry's marks, `ooxml_zip::EntryMarks`, when they
//! are asked for), so a part read once is held as its index and its marks, not its bytes.
//! A run made with an account ([`Pieces::charged`]) charges its index to it, chunk by chunk.
//!
//! Must not: know what the pieces hold, copy a buffer it was handed, or read every piece to
//! answer by key or extent.

use crate::{OpcError, PartVersion};
use ooxml_base::held::{Account, Charge};
use ooxml_xml::Tree;
use ooxml_zip::{EntryMarks, RangeReader};
use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// Pieces in one chunk of a run made whole; the chunks an edit rebuilds hold between half
/// this many and this many (a short run aside). An edit copies the pieces of each chunk it
/// touches and every chunk's handle: 64 keeps both small for a few hundred thousand rows.
const CHUNK: usize = 64;

/// `pieces` in chunks of [`CHUNK`] or fewer, as even as they divide (none shorter than half
/// a chunk unless the run is).
fn chunked(pieces: Vec<Piece>, account: Option<&'static Account>) -> impl Iterator<Item = Arc<Chunk>> {
    let count = pieces.len().div_ceil(CHUNK);
    let (each, more) = match count {
        0 => (0, 0),
        n => (pieces.len() / n, pieces.len() % n),
    };
    let mut rest = pieces.into_iter();
    (0..count).map(move |i| Chunk::new(rest.by_ref().take(each + usize::from(i < more)).collect(), account))
}

/// The key of a piece without one ([`Piece::key`]).
pub const NO_KEY: i64 = 0;

/// A range of a shared buffer, or of an archive entry, with its maker's key and span.
#[derive(Debug, Clone)]
pub struct Piece {
    buffer: Buffer,
    range: Range<usize>,
    key: i64,
    span: Option<(u32, u32)>,
}

/// Where a piece's bytes are.
#[derive(Debug, Clone)]
enum Buffer {
    /// In a buffer held.
    Held(Arc<[u8]>),
    /// In an archive entry, read again from its marks.
    Marked(Arc<EntryMarks>),
}

impl Piece {
    /// The bytes `range` of `buffer` (clamped to it), keyed `key` ([`NO_KEY`]: none) and
    /// spanning `span` (its least and greatest; `None`: nothing).
    #[must_use]
    pub fn new(buffer: Arc<[u8]>, range: Range<usize>, key: i64, span: Option<(u32, u32)>) -> Piece {
        let end = range.end.min(buffer.len());
        let start = range.start.min(end);
        Piece {
            buffer: Buffer::Held(buffer),
            range: start..end,
            key,
            span,
        }
    }

    /// The bytes `range` of the entry `marks` reads (clamped to it), keyed and spanning as
    /// [`Piece::new`]'s: not held, read from the entry when asked for.
    #[must_use]
    pub fn marked(marks: &Arc<EntryMarks>, range: Range<usize>, key: i64, span: Option<(u32, u32)>) -> Piece {
        let end = range.end.min(usize::try_from(marks.size()).unwrap_or(usize::MAX));
        let start = range.start.min(end);
        Piece {
            buffer: Buffer::Marked(Arc::clone(marks)),
            range: start..end,
            key,
            span,
        }
    }

    /// The bytes `bytes`, all of them, keyed and spanning as [`Piece::new`]'s.
    #[must_use]
    pub fn whole(bytes: Vec<u8>, key: i64, span: Option<(u32, u32)>) -> Piece {
        let buffer: Arc<[u8]> = bytes.into();
        let range = 0..buffer.len();
        Piece {
            buffer: Buffer::Held(buffer),
            range,
            key,
            span,
        }
    }

    /// Its bytes: borrowed when held, else read from its entry's marks.
    ///
    /// # Errors
    /// Its entry's bytes not read as its marks were made ([`OpcError::Zip`]).
    pub fn bytes(&self) -> Result<Cow<'_, [u8]>, OpcError> {
        match &self.buffer {
            Buffer::Held(buffer) => Ok(Cow::Borrowed(buffer.get(self.range.clone()).unwrap_or_default())),
            Buffer::Marked(marks) => {
                let mut out = Vec::with_capacity(self.range.len());
                marks.ranges().read_into(self.offsets(), &mut out)?;
                Ok(Cow::Owned(out))
            }
        }
    }

    /// Its range of its entry, when it is not held ([`Piece::marked`]).
    #[must_use]
    pub fn marked_range(&self) -> Option<(&Arc<EntryMarks>, Range<u64>)> {
        match &self.buffer {
            Buffer::Marked(marks) => Some((marks, self.offsets())),
            Buffer::Held(_) => None,
        }
    }

    /// The length of its bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.range.len()
    }

    /// Whether it has no bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.range.is_empty()
    }

    /// Whether its bytes are held in `buffer`.
    pub(crate) fn is_in(&self, buffer: &Arc<[u8]>) -> bool {
        matches!(&self.buffer, Buffer::Held(held) if Arc::ptr_eq(held, buffer))
    }

    /// Whether it is `other`: the same bytes by identity, keyed the same.
    pub(crate) fn same(&self, other: &Piece) -> bool {
        let buffers = match (&self.buffer, &other.buffer) {
            (Buffer::Held(a), Buffer::Held(b)) => Arc::ptr_eq(a, b),
            (Buffer::Marked(a), Buffer::Marked(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        buffers && self.range == other.range && self.key == other.key
    }

    fn offsets(&self) -> Range<u64> {
        self.range.start as u64..self.range.end as u64
    }

    /// Its maker's key ([`NO_KEY`]: none).
    #[must_use]
    pub fn key(&self) -> i64 {
        self.key
    }

    /// Its maker's span: its least and greatest (`None`: nothing).
    #[must_use]
    pub fn span(&self) -> Option<(u32, u32)> {
        self.span
    }
}

/// What the spanned pieces of a run (or chunk) come to: the least and greatest key among
/// them, and the least and greatest of their spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    /// The least and greatest key of a piece with a span.
    pub keys: (i64, i64),
    /// The least start and greatest end of their spans.
    pub span: (u32, u32),
}

impl Extent {
    fn with(self, other: Option<Extent>) -> Extent {
        match other {
            None => self,
            Some(o) => Extent {
                keys: (self.keys.0.min(o.keys.0), self.keys.1.max(o.keys.1)),
                span: (self.span.0.min(o.span.0), self.span.1.max(o.span.1)),
            },
        }
    }

    fn join(a: Option<Extent>, b: Option<Extent>) -> Option<Extent> {
        match a {
            None => b,
            Some(a) => Some(a.with(b)),
        }
    }
}

/// A chunk of a run, with what its pieces come to.
#[derive(Debug)]
struct Chunk {
    pieces: Box<[Piece]>,
    /// The length of its pieces' bytes.
    len: usize,
    /// The first and last key of its keyed pieces.
    keys: Option<(i64, i64)>,
    /// How many pieces are keyed.
    keyed: usize,
    /// Whether its keyed pieces' keys ascend.
    ascending: bool,
    extent: Option<Extent>,
    /// Its index charged to its run's account, when it has one.
    _charge: Option<Charge>,
}

impl Chunk {
    fn new(pieces: Vec<Piece>, account: Option<&'static Account>) -> Arc<Chunk> {
        let (mut len, mut keys, mut keyed, mut ascending, mut extent) = (0, None::<(i64, i64)>, 0, true, None);
        for piece in &pieces {
            len += piece.range.len();
            if piece.key != NO_KEY {
                keyed += 1;
                keys = Some(match keys {
                    None => (piece.key, piece.key),
                    Some((first, last)) => {
                        ascending &= piece.key > last;
                        (first, piece.key)
                    }
                });
            }
            if let Some(span) = piece.span {
                let one = Extent {
                    keys: (piece.key, piece.key),
                    span,
                };
                extent = Some(one.with(extent));
            }
        }
        let pieces = pieces.into_boxed_slice();
        let charge = account.map(|a| Charge::new(a, size_of::<Chunk>() + pieces.len() * size_of::<Piece>()));
        Arc::new(Chunk {
            pieces,
            len,
            keys,
            keyed,
            ascending,
            extent,
            _charge: charge,
        })
    }
}

/// Keyed pieces next to each other, against the part before ([`Pieces::since`]).
#[derive(Debug, Clone)]
pub enum Stretch {
    /// `count` pieces the part before holds too, `first` and `last` their keys. More of its
    /// pieces may lie between those two keys, taken out since.
    Same {
        /// The first one's key.
        first: i64,
        /// The last one's.
        last: i64,
        /// How many.
        count: usize,
    },
    /// Pieces it does not hold.
    New(Vec<Piece>),
}

/// A part's bytes as a head, pieces and a tail; cheap to clone (see the module).
#[derive(Debug, Clone)]
pub struct Pieces(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    head: Vec<u8>,
    tail: Vec<u8>,
    run: Arc<Run>,
    /// The account its chunks are charged to (the chunks an edit makes too).
    account: Option<&'static Account>,
    tree: OnceLock<Result<Tree, OpcError>>,
}

/// The pieces between the head and the tail, and what they come to: shared by the versions
/// that differ in their head and tail alone.
#[derive(Debug)]
struct Run {
    chunks: Vec<Arc<Chunk>>,
    /// The index of each chunk's first piece.
    starts: Vec<usize>,
    /// Each chunk holding a keyed piece: its last key, and its place among the chunks.
    keyed_chunks: Vec<(i64, usize)>,
    count: usize,
    keyed: usize,
    /// The length of the pieces' bytes.
    len: usize,
    ascending: bool,
    extent: Option<Extent>,
}

impl Run {
    /// The run of `chunks`: what it comes to from what each chunk does (no piece read).
    fn of(chunks: Vec<Arc<Chunk>>) -> Run {
        let mut starts = Vec::with_capacity(chunks.len());
        let mut keyed_chunks = Vec::new();
        let (mut count, mut keyed, mut len) = (0, 0, 0);
        let (mut ascending, mut extent, mut last_key) = (true, None, None::<i64>);
        for (place, chunk) in chunks.iter().enumerate() {
            starts.push(count);
            count += chunk.pieces.len();
            keyed += chunk.keyed;
            len += chunk.len;
            extent = Extent::join(extent, chunk.extent);
            if let Some((first, last)) = chunk.keys {
                ascending &= chunk.ascending && last_key.is_none_or(|k| first > k);
                last_key = Some(last);
                keyed_chunks.push((last, place));
            }
        }
        Run {
            chunks,
            starts,
            keyed_chunks,
            count,
            keyed,
            len,
            ascending,
            extent,
        }
    }
}

impl Pieces {
    /// `head`, then `pieces`, then `tail`.
    #[must_use]
    pub fn new(head: Vec<u8>, pieces: Vec<Piece>, tail: Vec<u8>) -> Pieces {
        Pieces::of(head, Arc::new(Run::of(chunked(pieces, None).collect())), tail, None)
    }

    /// [`Pieces::new`], its index charged to `account` while it lives (and the index of
    /// every version an edit makes of it, as far as it is its own).
    #[must_use]
    pub fn charged(head: Vec<u8>, pieces: Vec<Piece>, tail: Vec<u8>, account: &'static Account) -> Pieces {
        Pieces::of(
            head,
            Arc::new(Run::of(chunked(pieces, Some(account)).collect())),
            tail,
            Some(account),
        )
    }

    fn of(head: Vec<u8>, run: Arc<Run>, tail: Vec<u8>, account: Option<&'static Account>) -> Pieces {
        Pieces(Arc::new(Inner {
            head,
            tail,
            run,
            account,
            tree: OnceLock::new(),
        }))
    }

    /// These pieces with each of `splices` (ranges of piece indices, in order and apart,
    /// each with the pieces put in its place), between a new `head` and `tail`: the chunks
    /// no splice touches shared with this version, and only the chunks made summed up.
    #[must_use]
    pub fn spliced(&self, head: Vec<u8>, splices: Vec<(Range<usize>, Vec<Piece>)>, tail: Vec<u8>) -> Pieces {
        let inner = &*self.0.run;
        let account = self.0.account;
        if splices.is_empty() {
            return Pieces::of(head, Arc::clone(&self.0.run), tail, account);
        }
        let mut splices = splices.into_iter().peekable();
        let mut chunks: Vec<Arc<Chunk>> = Vec::with_capacity(inner.chunks.len() + 1);
        let mut pending: Vec<Piece> = Vec::with_capacity(2 * CHUNK);
        let flush = |pending: &mut Vec<Piece>, chunks: &mut Vec<Arc<Chunk>>| {
            chunks.extend(chunked(std::mem::take(pending), account));
        };
        // the pieces before this index were taken (or spliced over)
        let mut next = 0;
        for (chunk, &start) in inner.chunks.iter().zip(&inner.starts) {
            let end = start + chunk.pieces.len();
            let last = end == inner.count;
            let untouched = next == start
                && splices
                    .peek()
                    .is_none_or(|(range, _)| range.start > end || (range.start == end && !last));
            if untouched {
                flush(&mut pending, &mut chunks);
                chunks.push(Arc::clone(chunk));
                next = end;
                continue;
            }
            for (i, piece) in (start..end).zip(chunk.pieces.iter()) {
                while let Some((range, put)) = splices.next_if(|(range, _)| range.start == i) {
                    pending.extend(put);
                    next = next.max(range.end);
                }
                if i >= next {
                    pending.push(piece.clone());
                    next = i + 1;
                }
            }
        }
        for (_, put) in splices {
            pending.extend(put);
        }
        flush(&mut pending, &mut chunks);
        Pieces::of(head, Arc::new(Run::of(chunks)), tail, account)
    }

    /// The head.
    #[must_use]
    pub fn head(&self) -> &[u8] {
        &self.0.head
    }

    /// The tail.
    #[must_use]
    pub fn tail(&self) -> &[u8] {
        &self.0.tail
    }

    /// How many pieces (head and tail aside).
    #[must_use]
    pub fn count(&self) -> usize {
        self.0.run.count
    }

    /// The length of the bytes, head and tail included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.head.len() + self.0.run.len + self.0.tail.len()
    }

    /// Whether there are no bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The piece at `index`.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Piece> {
        let inner = &*self.0.run;
        let chunk = inner.starts.partition_point(|&s| s <= index).checked_sub(1)?;
        inner.chunks.get(chunk)?.pieces.get(index - inner.starts.get(chunk)?)
    }

    /// The pieces, in order.
    pub fn iter(&self) -> impl Iterator<Item = &Piece> + '_ {
        self.0.run.chunks.iter().flat_map(|c| c.pieces.iter())
    }

    /// The pieces from `index` on, each with its index.
    pub fn iter_from(&self, index: usize) -> impl Iterator<Item = (usize, &Piece)> + '_ {
        let inner = &*self.0.run;
        let chunk = inner.starts.partition_point(|&s| s <= index).saturating_sub(1);
        let start = inner.starts.get(chunk).copied().unwrap_or(inner.count);
        let pieces = inner.chunks.get(chunk..).unwrap_or_default().iter();
        (start..)
            .zip(pieces.flat_map(|c| c.pieces.iter()))
            .skip(index.saturating_sub(start))
    }

    /// How many pieces are keyed.
    #[must_use]
    pub fn keyed(&self) -> usize {
        self.0.run.keyed
    }

    /// Whether the keyed pieces' keys ascend, so that a piece is found by its key
    /// ([`Pieces::first_from`]).
    #[must_use]
    pub fn ascending(&self) -> bool {
        self.0.run.ascending
    }

    /// What the spanned pieces come to (`None`: none has a span).
    #[must_use]
    pub fn extent(&self) -> Option<Extent> {
        self.0.run.extent
    }

    /// The first keyed piece whose key is `key` or more, with its index, where the keys
    /// ascend (`None` where they do not): found through the chunks' keys, one chunk read.
    #[must_use]
    pub fn first_from(&self, key: i64) -> Option<(usize, &Piece)> {
        let inner = &*self.0.run;
        if !inner.ascending {
            return None;
        }
        let at = inner.keyed_chunks.partition_point(|(last, _)| *last < key);
        let (_, chunk) = inner.keyed_chunks.get(at)?;
        let start = *inner.starts.get(*chunk)?;
        (start..)
            .zip(inner.chunks.get(*chunk)?.pieces.iter())
            .find(|(_, p)| p.key != NO_KEY && p.key >= key)
    }

    /// The last keyed piece, with its index.
    #[must_use]
    pub fn last_keyed(&self) -> Option<(usize, &Piece)> {
        let inner = &*self.0.run;
        let (_, chunk) = inner.keyed_chunks.last()?;
        let start = *inner.starts.get(*chunk)?;
        (start..)
            .zip(inner.chunks.get(*chunk)?.pieces.iter())
            .filter(|(_, p)| p.key != NO_KEY)
            .last()
    }

    /// The keyed pieces, in order, as `before` holds them or not, by identity: a chunk shared with
    /// it is not read.
    #[must_use]
    pub fn since(&self, before: &PartVersion) -> Vec<Stretch> {
        let theirs: HashSet<*const Chunk> = match before {
            PartVersion::Pieces(before) => before.0.run.chunks.iter().map(Arc::as_ptr).collect(),
            _ => HashSet::new(),
        };
        let mut out = Vec::new();
        for chunk in &self.0.run.chunks {
            if theirs.contains(&Arc::as_ptr(chunk)) {
                out.extend(chunk.keys.map(|(first, last)| Stretch::Same {
                    first,
                    last,
                    count: chunk.keyed,
                }));
                continue;
            }
            for piece in chunk.pieces.iter().filter(|p| p.key != NO_KEY) {
                match (before.holds(piece), out.last_mut()) {
                    (true, Some(Stretch::Same { last, count, .. })) if *last + 1 == piece.key => {
                        (*last, *count) = (piece.key, *count + 1);
                    }
                    (true, _) => out.push(Stretch::Same {
                        first: piece.key,
                        last: piece.key,
                        count: 1,
                    }),
                    (false, Some(Stretch::New(pieces))) => pieces.push(piece.clone()),
                    (false, _) => out.push(Stretch::New(vec![piece.clone()])),
                }
            }
        }
        out
    }

    /// How many chunks the pieces are held in.
    #[must_use]
    pub fn chunk_count(&self) -> usize {
        self.0.run.chunks.len()
    }

    /// How many chunks `self` shares with `other` (the same by identity).
    #[must_use]
    pub fn shared_chunks(&self, other: &Pieces) -> usize {
        let theirs: HashSet<usize> = other.0.run.chunks.iter().map(|c| Arc::as_ptr(c) as usize).collect();
        self.0
            .run
            .chunks
            .iter()
            .filter(|c| theirs.contains(&(Arc::as_ptr(c) as usize)))
            .count()
    }

    /// Whether `self` and `other` are the same version by identity.
    #[must_use]
    pub fn ptr_eq(&self, other: &Pieces) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn as_ptr(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    /// The bytes, end to end: the pieces not held read from their entries in order, each
    /// stretch of an entry inflated once.
    ///
    /// # Errors
    /// As [`Piece::bytes`].
    pub fn to_vec(&self) -> Result<Vec<u8>, OpcError> {
        let mut out = Vec::with_capacity(self.len());
        out.extend_from_slice(&self.0.head);
        self.append_pieces(&mut out)?;
        out.extend_from_slice(&self.0.tail);
        Ok(out)
    }

    /// The pieces' bytes (head and tail aside) appended to `out`, as [`Pieces::to_vec`]
    /// reads them.
    ///
    /// # Errors
    /// As [`Piece::bytes`].
    pub fn append_pieces(&self, out: &mut Vec<u8>) -> Result<(), OpcError> {
        let mut entries = Entries::default();
        for piece in self.iter() {
            entries.append(piece, out)?;
        }
        Ok(())
    }

    /// The tree the bytes parse as within `limits`, parsed once.
    pub(crate) fn tree(&self, parse: impl FnOnce(&[u8]) -> Result<Tree, OpcError>) -> Result<Tree, OpcError> {
        self.0.tree.get_or_init(|| parse(&self.to_vec()?)).clone()
    }

    /// Whether the tree was parsed (and is held).
    pub(crate) fn holds_tree(&self) -> bool {
        self.0.tree.get().is_some()
    }

    /// The tree, where it was parsed.
    pub(crate) fn known_tree(&self) -> Option<&Tree> {
        self.0.tree.get()?.as_ref().ok()
    }

    /// A reader of the bytes, end to end, none copied but into the caller's buffer.
    #[must_use]
    pub fn reader(&self) -> PiecesReader {
        PiecesReader {
            pieces: self.clone(),
            at: 0,
            offset: 0,
            read: None,
            entries: Entries::default(),
        }
    }
}

/// The entries pieces not held are read from, one reader kept for the entry read last, so
/// that pieces read in order read each stretch of their entry once.
#[derive(Debug, Default)]
struct Entries {
    last: Option<(Arc<EntryMarks>, RangeReader)>,
}

impl Entries {
    /// Append `piece`'s bytes to `out`.
    fn append(&mut self, piece: &Piece, out: &mut Vec<u8>) -> Result<(), OpcError> {
        let Some((marks, range)) = piece.marked_range() else {
            out.extend_from_slice(&piece.bytes()?);
            return Ok(());
        };
        let same = self.last.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, marks));
        if !same {
            self.last = Some((Arc::clone(marks), marks.ranges()));
        }
        match self.last.as_mut() {
            Some((_, reader)) => Ok(reader.read_into(range, out)?),
            None => Ok(()),
        }
    }
}

/// [`Pieces::reader`]: reads the head (segment 0), each piece, then the tail.
#[derive(Debug)]
pub struct PiecesReader {
    pieces: Pieces,
    /// The segment being read.
    at: usize,
    /// How far into it.
    offset: usize,
    /// The segment being read, when it is a piece not held: its bytes, read.
    read: Option<Vec<u8>>,
    entries: Entries,
}

impl PiecesReader {
    fn segment(&mut self) -> std::io::Result<Option<&[u8]>> {
        let p = &self.pieces;
        Ok(match self.at {
            0 => Some(p.head()),
            i if i <= p.count() => match p.get(i - 1) {
                Some(piece) if piece.marked_range().is_some() => {
                    if self.read.is_none() {
                        let mut out = Vec::with_capacity(piece.len());
                        self.entries
                            .append(piece, &mut out)
                            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
                        self.read = Some(out);
                    }
                    self.read.as_deref()
                }
                Some(Piece {
                    buffer: Buffer::Held(buffer),
                    range,
                    ..
                }) => Some(buffer.get(range.clone()).unwrap_or_default()),
                _ => None,
            },
            i if i == p.count() + 1 => Some(p.tail()),
            _ => None,
        })
    }
}

impl std::io::Read for PiecesReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let offset = self.offset;
            let Some(segment) = self.segment()? else { return Ok(0) };
            let rest = segment.get(offset..).unwrap_or_default();
            let n = rest.len().min(buf.len());
            if n == 0 && !rest.is_empty() {
                return Ok(0);
            }
            if let (Some(to), Some(from)) = (buf.get_mut(..n), rest.get(..n)) {
                to.copy_from_slice(from);
            }
            if rest.is_empty() {
                self.at += 1;
                self.offset = 0;
                self.read = None;
                continue;
            }
            self.offset += n;
            return Ok(n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Extent, Piece, Pieces, Stretch, NO_KEY};
    use crate::PartVersion;
    use std::io::Read;
    use std::sync::Arc;

    fn of(n: usize) -> Pieces {
        let buffer: Arc<[u8]> = (0..n).map(|i| b'a' + (i % 26) as u8).collect::<Vec<u8>>().into();
        let pieces = (0..n)
            .map(|i| Piece::new(Arc::clone(&buffer), i..i + 1, i as i64, None))
            .collect();
        Pieces::new(b"<".to_vec(), pieces, b">".to_vec())
    }

    #[test]
    fn splices_share_untouched_chunks() {
        let base = of(2000);
        let put = |k: i64| vec![Piece::whole(b"XY".to_vec(), k, Some((1, 1)))];
        let next = base.spliced(
            b"[".to_vec(),
            vec![(0..0, put(-1)), (600..601, put(-2)), (1500..1503, vec![])],
            b"]".to_vec(),
        );
        let mut want: Vec<u8> = b"[XY".to_vec();
        for (i, b) in base.to_vec().unwrap()[1..2001].iter().enumerate() {
            if i == 600 {
                want.extend_from_slice(b"XY");
            } else if !(1500..1503).contains(&i) {
                want.push(*b);
            }
        }
        want.extend_from_slice(b"]");
        assert_eq!(next.to_vec().unwrap(), want);
        assert_eq!(next.count(), 2000 + 1 - 3);
        assert_eq!(next.len(), want.len());
        assert_eq!(next.get(601).map(Piece::key), Some(-2));
        assert_eq!(next.get(602).map(Piece::key), Some(601));
        assert_eq!(next.get(1).map(Piece::key), Some(0));
        // the three chunks spliced are rebuilt (0, 600 and 1500 fall in), the rest shared
        assert_eq!(next.shared_chunks(&base), base.chunk_count() - 3);
        assert!(next
            .0
            .run
            .chunks
            .iter()
            .all(|c| c.pieces.len() <= super::CHUNK && c.pieces.len() >= super::CHUNK / 2));
        let mut read = Vec::new();
        next.reader().read_to_end(&mut read).unwrap();
        assert_eq!(read, want);
        let ends = next.spliced(b"{".to_vec(), Vec::new(), b"}".to_vec());
        assert!(Arc::ptr_eq(&ends.0.run, &next.0.run), "new ends alone share the run");
        assert_eq!(ends.len(), next.len());
        let at_end = base.spliced(Vec::new(), vec![(2000..2000, put(9))], Vec::new());
        assert_eq!(at_end.get(2000).map(Piece::key), Some(9));
        assert_eq!(at_end.shared_chunks(&base), base.chunk_count() - 1);
    }

    /// Rows 1..=n keyed by number, every third one a text (unkeyed), spans (key % 7 + 1, 9).
    fn rows(n: i64) -> Pieces {
        let pieces = (1..=n)
            .map(|k| match k % 3 {
                0 => Piece::whole(b"t".to_vec(), NO_KEY, None),
                _ => Piece::whole(b"r".to_vec(), k, Some((u32::try_from(k % 7).unwrap() + 1, 9))),
            })
            .collect();
        Pieces::new(Vec::new(), pieces, Vec::new())
    }

    /// What every piece read says: the keyed count and the extent.
    fn walked(p: &Pieces) -> (usize, Option<Extent>) {
        let keyed = p.iter().filter(|p| p.key() != NO_KEY).count();
        let mut extent: Option<Extent> = None;
        for piece in p.iter() {
            if let Some(span) = piece.span() {
                let one = Extent {
                    keys: (piece.key(), piece.key()),
                    span,
                };
                extent = Some(one.with(extent));
            }
        }
        (keyed, extent)
    }

    #[test]
    fn keys_and_extent_come_from_the_chunks_and_agree_with_every_piece_read() {
        let base = rows(3000);
        assert!(base.ascending());
        assert_eq!((base.keyed(), base.extent()), walked(&base));
        assert_eq!(base.first_from(1500).map(|(i, p)| (i, p.key())), Some((1500, 1501)));
        assert_eq!(base.first_from(2).map(|(i, p)| (i, p.key())), Some((1, 2)));
        assert_eq!(base.first_from(3001).map(|(i, _)| i), None);
        assert_eq!(base.last_keyed().map(|(i, p)| (i, p.key())), Some((2998, 2999)));
        assert_eq!(
            base.iter_from(1023)
                .take(2)
                .map(|(i, p)| (i, p.key()))
                .collect::<Vec<_>>(),
            [(1023, 1024), (1024, 1025)]
        );
        // a row taken out, one written wider, a text taken out: the chunks they fall in made (three
        // at most), the rest shared
        let next = base.spliced(
            Vec::new(),
            vec![
                (10..11, vec![]),
                (1999..2000, vec![Piece::whole(b"n".to_vec(), 2000, Some((1, 40)))]),
                (2000..2001, vec![]),
            ],
            Vec::new(),
        );
        assert!(next.shared_chunks(&base) + 3 >= base.chunk_count());
        assert!(next.ascending());
        assert_eq!((next.keyed(), next.extent()), walked(&next));
        assert_eq!(next.extent().map(|e| e.span), Some((1, 40)));
        assert_eq!(next.first_from(11).map(|(_, p)| p.key()), Some(13));
        // keys out of order are found by none
        let unordered = base.spliced(
            Vec::new(),
            vec![(5..5, vec![Piece::whole(b"x".to_vec(), 2500, None)])],
            Vec::new(),
        );
        assert!(!unordered.ascending());
        assert!(unordered.first_from(1).is_none());
    }

    #[test]
    fn pieces_not_held_read_from_their_entry_as_held_pieces_do_and_charge_their_index() {
        use ooxml_base::held::SHEET_ROWS;
        use ooxml_zip::{Archive, Limits, Method, NewEntry, Writer, MARK_EVERY};
        let text: Vec<u8> = (0..2 * MARK_EVERY / 10)
            .flat_map(|i| format!("<r{}/>", i * 7919 % 100_003).into_bytes())
            .collect();
        let mut w = Writer::new();
        let entry = NewEntry {
            name: "p.xml".into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        w.add(&entry, &text).unwrap();
        let archive = Arc::new(Archive::read(Arc::from(w.finish(b"").unwrap()), &Limits::default()).unwrap());
        let (mut reader, marks) = archive.marked_reader(&archive.entries()[0], &SHEET_ROWS).unwrap();
        reader.read_to_end(&mut Vec::new()).unwrap();
        let held: Arc<[u8]> = Arc::from(text.clone());
        // every 97 bytes a piece, alternately marked and held
        let cuts: Vec<usize> = (0..text.len()).step_by(97).chain([text.len()]).collect();
        let pieces: Vec<Piece> = cuts
            .windows(2)
            .enumerate()
            .map(|(i, w)| match i % 3 {
                0 => Piece::new(Arc::clone(&held), w[0]..w[1], i as i64 + 1, None),
                _ => Piece::marked(&marks, w[0]..w[1], i as i64 + 1, None),
            })
            .collect();
        let count = pieces.len();
        let before = SHEET_ROWS.bytes();
        let all = Pieces::charged(b"<".to_vec(), pieces, b">".to_vec(), &SHEET_ROWS);
        assert!(SHEET_ROWS.bytes() >= before + count * size_of::<Piece>());
        let mut want = b"<".to_vec();
        want.extend_from_slice(&text);
        want.push(b'>');
        assert_eq!(all.to_vec().unwrap(), want);
        let mut read = Vec::new();
        all.reader().read_to_end(&mut read).unwrap();
        assert_eq!(read, want);
        let piece = all.get(1000).unwrap();
        assert_eq!(&*piece.bytes().unwrap(), &text[cuts[1000]..cuts[1001]]);
        // an edit's version shares the marked pieces and charges the chunks it makes
        let next = all.spliced(
            Vec::new(),
            vec![(5..6, vec![Piece::whole(b"x".to_vec(), 6, None)])],
            Vec::new(),
        );
        assert_eq!(next.to_vec().unwrap().len(), text.len() - (cuts[6] - cuts[5]) + 1);
        drop((all, next));
        assert!(SHEET_ROWS.bytes() <= before + 1_000, "the index given back as it drops");
    }

    /// What [`Pieces::since`] tells, in short: `=first-last` and `+key`.
    fn told(now: &Pieces, before: &PartVersion) -> String {
        let one = |stretch: &Stretch| match stretch {
            Stretch::Same { first, last, count } => {
                assert!(*count > 0 && *count <= usize::try_from(last - first).unwrap() + 1);
                format!("={first}-{last}")
            }
            Stretch::New(pieces) => pieces.iter().map(|p| format!("+{}", p.key())).collect(),
        };
        now.since(before).iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn since_tells_the_pieces_two_versions_share_and_the_ones_written() {
        let buffer: Arc<[u8]> = vec![b'x'; 201].into();
        let piece = |k: usize| Piece::new(Arc::clone(&buffer), k..k + 1, i64::try_from(k).unwrap(), None);
        let new = |k| Piece::whole(b"new".to_vec(), k, None);
        let make = |pieces: Vec<Piece>| Pieces::new(b"<".to_vec(), pieces, b">".to_vec());
        let first = make((1..=200).map(piece).collect());
        let was = PartVersion::Pieces(first.clone());
        let covered = |now: &Pieces| -> usize {
            let count = |s: &Stretch| match s {
                Stretch::Same { count, .. } => *count,
                Stretch::New(pieces) => pieces.len(),
            };
            now.since(&was).iter().map(count).sum()
        };
        // the same, a piece written, one taken out, one put at the end
        assert_eq!(covered(&first), 200);
        assert!(!told(&first, &was).contains('+'));
        let mut pieces: Vec<Piece> = (1..=200).map(piece).collect();
        pieces[69] = new(70);
        pieces.remove(100);
        pieces.push(new(300));
        let now = make(pieces);
        let told_now = told(&now, &was);
        assert_eq!(covered(&now), 200);
        assert!(told_now.contains("+70") && told_now.ends_with("+300"), "{told_now}");
        assert_eq!(told_now.matches('+').count(), 2, "{told_now}");
        // equal bytes elsewhere are not the same piece; nothing is of another part's bytes
        let copy: Arc<[u8]> = vec![b'x'; 201].into();
        let other = make(vec![piece(1), Piece::new(copy, 2..3, 2, None)]);
        assert_eq!(told(&other, &was), "=1-1 +2");
        assert_eq!(told(&other, &PartVersion::Bytes(vec![b'x'; 200].into())), "+1+2");
    }
}
