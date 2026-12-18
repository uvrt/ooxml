//! Owns: [`Pieces`] -- a part's bytes held as pieces of shared buffers: a head, a run of
//! [`Piece`]s and a tail, read end to end. A writer that changes a few pieces of a large part
//! (a sheet's rows) makes its next version from the last one's, sharing every buffer and every
//! chunk of the run it did not change, so a version costs what it changed, and the part is
//! never held as a tree unless a reader asks for one ([`crate::Package::tree`], parsed once).
//! Each piece carries a key and a mark its maker gives it and reads back (a row's number and
//! columns); this crate never reads them.
//!
//! Must not: know what the pieces hold, or copy a buffer it was handed.

use crate::OpcError;
use ooxml_xml::Tree;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// Pieces in one chunk of a run made whole; a chunk an edit rebuilds may hold more or fewer.
const CHUNK: usize = 512;

/// A range of a shared buffer, with its maker's key and mark.
#[derive(Debug, Clone)]
pub struct Piece {
    buffer: Arc<[u8]>,
    range: Range<usize>,
    key: i64,
    mark: u64,
}

impl Piece {
    /// The bytes `range` of `buffer` (clamped to it).
    #[must_use]
    pub fn new(buffer: Arc<[u8]>, range: Range<usize>, key: i64, mark: u64) -> Piece {
        let end = range.end.min(buffer.len());
        let start = range.start.min(end);
        Piece {
            buffer,
            range: start..end,
            key,
            mark,
        }
    }

    /// The bytes `bytes`, all of them.
    #[must_use]
    pub fn whole(bytes: Vec<u8>, key: i64, mark: u64) -> Piece {
        let buffer: Arc<[u8]> = bytes.into();
        let range = 0..buffer.len();
        Piece {
            buffer,
            range,
            key,
            mark,
        }
    }

    /// Its bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.buffer.get(self.range.clone()).unwrap_or_default()
    }

    /// Its maker's key.
    #[must_use]
    pub fn key(&self) -> i64 {
        self.key
    }

    /// Its maker's mark.
    #[must_use]
    pub fn mark(&self) -> u64 {
        self.mark
    }
}

/// A part's bytes as a head, pieces and a tail; cheap to clone (see the module).
#[derive(Debug, Clone)]
pub struct Pieces(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    head: Vec<u8>,
    tail: Vec<u8>,
    chunks: Vec<Arc<[Piece]>>,
    /// The index of each chunk's first piece.
    starts: Vec<usize>,
    count: usize,
    len: usize,
    tree: OnceLock<Result<Tree, OpcError>>,
}

impl Pieces {
    /// `head`, then `pieces`, then `tail`.
    #[must_use]
    pub fn new(head: Vec<u8>, pieces: Vec<Piece>, tail: Vec<u8>) -> Pieces {
        let chunks = pieces.chunks(CHUNK).map(Arc::from).collect();
        Pieces::of(head, chunks, tail)
    }

    fn of(head: Vec<u8>, chunks: Vec<Arc<[Piece]>>, tail: Vec<u8>) -> Pieces {
        let mut starts = Vec::with_capacity(chunks.len());
        let (mut count, mut len) = (0, head.len() + tail.len());
        for chunk in &chunks {
            starts.push(count);
            count += chunk.len();
            len += chunk.iter().map(|p| p.range.len()).sum::<usize>();
        }
        Pieces(Arc::new(Inner {
            head,
            tail,
            chunks,
            starts,
            count,
            len,
            tree: OnceLock::new(),
        }))
    }

    /// These pieces with each of `splices` (ranges of piece indices, in order and apart,
    /// each with the pieces put in its place), between a new `head` and `tail`: the chunks
    /// no splice touches shared with this version.
    #[must_use]
    pub fn spliced(&self, head: Vec<u8>, splices: Vec<(Range<usize>, Vec<Piece>)>, tail: Vec<u8>) -> Pieces {
        let inner = &self.0;
        let mut splices = splices.into_iter().peekable();
        let mut chunks: Vec<Arc<[Piece]>> = Vec::with_capacity(inner.chunks.len() + 1);
        let mut pending: Vec<Piece> = Vec::new();
        let flush = |pending: &mut Vec<Piece>, chunks: &mut Vec<Arc<[Piece]>>| {
            chunks.extend(pending.chunks(CHUNK).map(Arc::from));
            pending.clear();
        };
        // the pieces before this index were taken (or spliced over)
        let mut next = 0;
        for (chunk, &start) in inner.chunks.iter().zip(&inner.starts) {
            let end = start + chunk.len();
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
            for (i, piece) in (start..end).zip(chunk.iter()) {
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
        Pieces::of(head, chunks, tail)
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
        self.0.count
    }

    /// The length of the bytes, head and tail included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len
    }

    /// Whether there are no bytes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.len == 0
    }

    /// The piece at `index`.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Piece> {
        let inner = &self.0;
        let chunk = inner.starts.partition_point(|&s| s <= index).checked_sub(1)?;
        inner.chunks.get(chunk)?.get(index - inner.starts.get(chunk)?)
    }

    /// The pieces, in order.
    pub fn iter(&self) -> impl Iterator<Item = &Piece> + '_ {
        self.0.chunks.iter().flat_map(|c| c.iter())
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
        let mut out = Vec::with_capacity(self.0.len);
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
    use super::{Piece, Pieces};
    use std::io::Read;
    use std::sync::Arc;

    fn of(n: usize) -> Pieces {
        let buffer: Arc<[u8]> = (0..n).map(|i| b'a' + (i % 26) as u8).collect::<Vec<u8>>().into();
        let pieces = (0..n)
            .map(|i| Piece::new(Arc::clone(&buffer), i..i + 1, i as i64, 0))
            .collect();
        Pieces::new(b"<".to_vec(), pieces, b">".to_vec())
    }

    #[test]
    fn splices_share_untouched_chunks() {
        let base = of(2000);
        let put = |k: i64| vec![Piece::whole(b"XY".to_vec(), k, 1)];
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
        // the chunks of pieces 0..1536 are rebuilt; 1536.. is shared
        let shared = next
            .0
            .chunks
            .iter()
            .filter(|c| base.0.chunks.iter().any(|b| Arc::ptr_eq(b, c)));
        assert_eq!(shared.count(), 1);
        let mut read = Vec::new();
        next.reader().read_to_end(&mut read).unwrap();
        assert_eq!(read, want);
        let at_end = base.spliced(Vec::new(), vec![(2000..2000, put(9))], Vec::new());
        assert_eq!(at_end.get(2000).map(Piece::key), Some(9));
        assert_eq!(
            at_end
                .0
                .chunks
                .iter()
                .filter(|c| base.0.chunks.iter().any(|b| Arc::ptr_eq(b, c)))
                .count(),
            3
        );
    }
}
