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
//! Must not: know what the pieces hold, copy a buffer it was handed, or read every piece to
//! answer by key or extent.

use crate::OpcError;
use ooxml_xml::Tree;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// Pieces in one chunk of a run made whole; the chunks an edit rebuilds hold between half
/// this many and this many (a short run aside). An edit copies the pieces of each chunk it
/// touches and every chunk's handle: 64 keeps both small for a few hundred thousand rows.
const CHUNK: usize = 64;

/// `pieces` in chunks of [`CHUNK`] or fewer, as even as they divide (none shorter than half
/// a chunk unless the run is).
fn chunked(pieces: Vec<Piece>) -> impl Iterator<Item = Arc<Chunk>> {
    let count = pieces.len().div_ceil(CHUNK);
    let (each, more) = match count {
        0 => (0, 0),
        n => (pieces.len() / n, pieces.len() % n),
    };
    let mut rest = pieces.into_iter();
    (0..count).map(move |i| Chunk::new(rest.by_ref().take(each + usize::from(i < more)).collect()))
}

/// The key of a piece without one ([`Piece::key`]).
pub const NO_KEY: i64 = 0;

/// A range of a shared buffer, with its maker's key and span.
#[derive(Debug, Clone)]
pub struct Piece {
    buffer: Arc<[u8]>,
    range: Range<usize>,
    key: i64,
    span: Option<(u32, u32)>,
}

impl Piece {
    /// The bytes `range` of `buffer` (clamped to it), keyed `key` ([`NO_KEY`]: none) and
    /// spanning `span` (its least and greatest; `None`: nothing).
    #[must_use]
    pub fn new(buffer: Arc<[u8]>, range: Range<usize>, key: i64, span: Option<(u32, u32)>) -> Piece {
        let end = range.end.min(buffer.len());
        let start = range.start.min(end);
        Piece {
            buffer,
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
            buffer,
            range,
            key,
            span,
        }
    }

    /// Its bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.buffer.get(self.range.clone()).unwrap_or_default()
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
}

impl Chunk {
    fn new(pieces: Vec<Piece>) -> Arc<Chunk> {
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
        Arc::new(Chunk {
            pieces: pieces.into_boxed_slice(),
            len,
            keys,
            keyed,
            ascending,
            extent,
        })
    }
}

/// A part's bytes as a head, pieces and a tail; cheap to clone (see the module).
#[derive(Debug, Clone)]
pub struct Pieces(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    head: Vec<u8>,
    tail: Vec<u8>,
    run: Arc<Run>,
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
        Pieces::of(head, Arc::new(Run::of(chunked(pieces).collect())), tail)
    }

    fn of(head: Vec<u8>, run: Arc<Run>, tail: Vec<u8>) -> Pieces {
        Pieces(Arc::new(Inner {
            head,
            tail,
            run,
            tree: OnceLock::new(),
        }))
    }

    /// These pieces with each of `splices` (ranges of piece indices, in order and apart,
    /// each with the pieces put in its place), between a new `head` and `tail`: the chunks
    /// no splice touches shared with this version, and only the chunks made summed up.
    #[must_use]
    pub fn spliced(&self, head: Vec<u8>, splices: Vec<(Range<usize>, Vec<Piece>)>, tail: Vec<u8>) -> Pieces {
        let inner = &*self.0.run;
        if splices.is_empty() {
            return Pieces::of(head, Arc::clone(&self.0.run), tail);
        }
        let mut splices = splices.into_iter().peekable();
        let mut chunks: Vec<Arc<Chunk>> = Vec::with_capacity(inner.chunks.len() + 1);
        let mut pending: Vec<Piece> = Vec::with_capacity(2 * CHUNK);
        let flush = |pending: &mut Vec<Piece>, chunks: &mut Vec<Arc<Chunk>>| {
            chunks.extend(chunked(std::mem::take(pending)));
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
        Pieces::of(head, Arc::new(Run::of(chunks)), tail)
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

    /// How many chunks the pieces are held in.
    #[must_use]
    pub fn chunk_count(&self) -> usize {
        self.0.run.chunks.len()
    }

    /// How many chunks `self` shares with `other` (the same by identity).
    #[must_use]
    pub fn shared_chunks(&self, other: &Pieces) -> usize {
        let theirs: std::collections::HashSet<usize> =
            other.0.run.chunks.iter().map(|c| Arc::as_ptr(c) as usize).collect();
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

    /// The bytes, end to end.
    #[must_use]
    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        out.extend_from_slice(&self.0.head);
        for piece in self.iter() {
            out.extend_from_slice(piece.bytes());
        }
        out.extend_from_slice(&self.0.tail);
        out
    }

    /// The tree the bytes parse as within `limits`, parsed once.
    pub(crate) fn tree(&self, parse: impl FnOnce(&[u8]) -> Result<Tree, OpcError>) -> Result<Tree, OpcError> {
        self.0.tree.get_or_init(|| parse(&self.to_vec())).clone()
    }

    /// Whether the tree was parsed (and is held).
    pub(crate) fn holds_tree(&self) -> bool {
        self.0.tree.get().is_some()
    }

    /// A reader of the bytes, end to end, none copied but into the caller's buffer.
    #[must_use]
    pub fn reader(&self) -> PiecesReader {
        PiecesReader {
            pieces: self.clone(),
            at: 0,
            offset: 0,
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
}

impl PiecesReader {
    fn segment(&self) -> Option<&[u8]> {
        let p = &self.pieces;
        match self.at {
            0 => Some(p.head()),
            i if i <= p.count() => p.get(i - 1).map(Piece::bytes),
            i if i == p.count() + 1 => Some(p.tail()),
            _ => None,
        }
    }
}

impl std::io::Read for PiecesReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let Some(segment) = self.segment() else { return Ok(0) };
            let rest = segment.get(self.offset..).unwrap_or_default();
            if rest.is_empty() {
                self.at += 1;
                self.offset = 0;
                continue;
            }
            let n = rest.len().min(buf.len());
            if let (Some(to), Some(from)) = (buf.get_mut(..n), rest.get(..n)) {
                to.copy_from_slice(from);
            }
            self.offset += n;
            return Ok(n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Extent, Piece, Pieces, NO_KEY};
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
        for (i, b) in base.to_vec()[1..2001].iter().enumerate() {
            if i == 600 {
                want.extend_from_slice(b"XY");
            } else if !(1500..1503).contains(&i) {
                want.push(*b);
            }
        }
        want.extend_from_slice(b"]");
        assert_eq!(next.to_vec(), want);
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
}
