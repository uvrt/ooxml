//! Owns: [`Rows`], a sheet's rows as a writer indexes them: each row's number and place in
//! `sheetData`, in document order, held in shared chunks so that the index a version carries
//! to the next ([`super::SheetLayout`]) and the next one's, a few rows longer, share every
//! chunk but the last (r61-append: a copy per version kept by undo cost the table's size each
//! time); a row found by number by binary search where the rows ascend, else through the
//! first place of each number. A sheet held as its rows' bytes is indexed by its pieces
//! themselves ([`Rows::Held`]: a row's number is its piece's key, its place the piece's
//! index), carried from version to version with them, so a writer opening a held version
//! lists no row.
//!
//! Must not: read a row, know what `sheetData` holds besides the places it is given, or
//! list a held sheet's rows to find one.

use ooxml_opc::{Pieces, NO_KEY};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Rows in one chunk: every chunk but the last holds this many.
const CHUNK: usize = 512;

/// A row's number and its place among `sheetData`'s children.
pub(crate) type Row = (i64, usize);

/// Each row's number and place, in document order (places ascend): listed, or a held
/// sheet's pieces.
#[derive(Debug, Clone)]
pub(crate) enum Rows {
    /// The rows listed ([`Rows::from_vec`]).
    Listed(Listed),
    /// A held sheet's pieces, whose keyed pieces are its rows and ascend.
    Held(Pieces),
}

impl Default for Rows {
    fn default() -> Rows {
        Rows::Listed(Listed::default())
    }
}

/// Every time a held sheet's rows were listed one by one (for tests: a write to a held
/// version must not).
#[cfg(test)]
pub(crate) mod walks {
    use std::cell::Cell;

    thread_local! {
        static WALKS: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn count() {
        WALKS.with(|w| w.set(w.get() + 1));
    }

    /// How many so far on this thread.
    pub(crate) fn so_far() -> usize {
        WALKS.with(Cell::get)
    }
}

/// The rows listed: see [`Rows`].
#[derive(Debug, Clone, Default)]
pub(crate) struct Listed {
    /// The rows, [`CHUNK`] to a chunk, the last one possibly short; chunks are shared
    /// between copies and copied only where one is pushed to.
    chunks: Vec<Arc<Vec<Row>>>,
    len: usize,
    /// Whether the rows are numbered 1 and up in ascending order.
    ascending: bool,
    /// The place of the first row of each number, where the rows do not ascend.
    numbers: Option<Arc<BTreeMap<i64, usize>>>,
}

impl PartialEq for Rows {
    fn eq(&self, other: &Rows) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl Eq for Rows {}

impl Listed {
    /// The rows of `rows` (in document order).
    fn from_vec(rows: Vec<Row>) -> Listed {
        let ascending =
            rows.iter().zip(rows.iter().skip(1)).all(|(a, b)| b.0 > a.0) && rows.first().is_none_or(|r| r.0 > 0);
        let numbers = (!ascending).then(|| {
            let mut first = BTreeMap::new();
            for (number, place) in &rows {
                first.entry(*number).or_insert(*place);
            }
            Arc::new(first)
        });
        Listed {
            len: rows.len(),
            chunks: rows.chunks(CHUNK).map(|c| Arc::new(c.to_vec())).collect(),
            ascending,
            numbers,
        }
    }

    /// How many rows.
    fn len(&self) -> usize {
        self.len
    }

    /// Whether the rows are numbered 1 and up in ascending order.
    fn ascending(&self) -> bool {
        self.ascending
    }

    /// The last row.
    fn last(&self) -> Option<Row> {
        self.chunks.last().and_then(|c| c.last()).copied()
    }

    /// The rows in document order.
    fn iter(&self) -> impl Iterator<Item = Row> + '_ {
        self.chunks.iter().flat_map(|c| c.iter().copied())
    }

    /// Row `number` put last, at `place` (after every row: its place past theirs); the index
    /// built again where it would no longer ascend.
    fn push(&mut self, number: i64, place: usize) {
        let last = self.last();
        if !self.ascending || last.is_some_and(|(n, p)| n >= number || p >= place) || number <= 0 {
            let mut rows: Vec<Row> = self.iter().collect();
            rows.push((number, place));
            *self = Listed::from_vec(rows);
            return;
        }
        match self.chunks.last_mut().filter(|c| c.len() < CHUNK) {
            Some(chunk) => Arc::make_mut(chunk).push((number, place)),
            None => self.chunks.push(Arc::new(vec![(number, place)])),
        }
        self.len += 1;
    }

    /// The row at index `i` (in document order).
    fn get(&self, i: usize) -> Option<Row> {
        self.chunks.get(i / CHUNK).and_then(|c| c.get(i % CHUNK)).copied()
    }

    /// The index of the first row numbered `number` or more, where the rows ascend.
    fn first_index_from(&self, number: i64) -> usize {
        let (mut low, mut high) = (0, self.len);
        while low < high {
            let mid = low + (high - low) / 2;
            match self.get(mid) {
                Some((n, _)) if n < number => low = mid + 1,
                _ => high = mid,
            }
        }
        low
    }

    /// The place of the first row numbered `number`.
    fn place_of(&self, number: i64) -> Option<usize> {
        if let Some(numbers) = &self.numbers {
            return numbers.get(&number).copied();
        }
        self.get(self.first_index_from(number))
            .filter(|(n, _)| *n == number)
            .map(|(_, place)| place)
    }

    /// The rows numbered `number` or more, each number's first, in their numbers' order.
    fn numbered_from(&self, number: i64) -> Box<dyn Iterator<Item = Row> + '_> {
        match &self.numbers {
            Some(numbers) => Box::new(numbers.range(number..).map(|(n, p)| (*n, *p))),
            None => {
                let start = self.first_index_from(number);
                Box::new((start..self.len).filter_map(|i| self.get(i)))
            }
        }
    }

    /// The number of the row at `place`.
    fn number_at(&self, place: usize) -> Option<i64> {
        let (mut low, mut high) = (0, self.len);
        while low < high {
            let mid = low + (high - low) / 2;
            match self.get(mid) {
                Some((n, p)) if p == place => return Some(n),
                Some((_, p)) if p < place => low = mid + 1,
                _ => high = mid,
            }
        }
        None
    }
}

impl Rows {
    /// The rows of `rows` (in document order).
    pub(crate) fn from_vec(rows: Vec<Row>) -> Rows {
        Rows::Listed(Listed::from_vec(rows))
    }

    /// A held sheet's rows: its pieces' keyed ones (which must ascend), none listed.
    pub(crate) fn held(pieces: Pieces) -> Rows {
        Rows::Held(pieces)
    }

    /// How many rows.
    pub(crate) fn len(&self) -> usize {
        match self {
            Rows::Listed(l) => l.len(),
            Rows::Held(p) => p.keyed(),
        }
    }

    /// Whether the rows are numbered 1 and up in ascending order.
    pub(crate) fn ascending(&self) -> bool {
        match self {
            Rows::Listed(l) => l.ascending(),
            Rows::Held(p) => p.ascending() && p.first_from(i64::MIN).is_none_or(|(_, first)| first.key() > 0),
        }
    }

    /// The last row.
    pub(crate) fn last(&self) -> Option<Row> {
        match self {
            Rows::Listed(l) => l.last(),
            Rows::Held(p) => p.last_keyed().map(|(place, piece)| (piece.key(), place)),
        }
    }

    /// The rows in document order (a held sheet's listed one by one).
    pub(crate) fn iter(&self) -> Box<dyn Iterator<Item = Row> + '_> {
        match self {
            Rows::Listed(l) => Box::new(l.iter()),
            Rows::Held(p) => {
                #[cfg(test)]
                walks::count();
                Box::new(
                    p.iter()
                        .enumerate()
                        .filter(|(_, piece)| piece.key() != NO_KEY)
                        .map(|(place, piece)| (piece.key(), place)),
                )
            }
        }
    }

    /// Row `number` put last, at `place` (after every row: its place past theirs); a held
    /// sheet's rows listed first.
    pub(crate) fn push(&mut self, number: i64, place: usize) {
        if let Rows::Held(_) = self {
            *self = Rows::Listed(Listed::from_vec(self.iter().collect()));
        }
        if let Rows::Listed(l) = self {
            l.push(number, place);
        }
    }

    /// The place of the first row numbered `number`.
    pub(crate) fn place_of(&self, number: i64) -> Option<usize> {
        match self {
            Rows::Listed(l) => l.place_of(number),
            Rows::Held(p) => p
                .first_from(number)
                .filter(|(_, piece)| piece.key() == number)
                .map(|(place, _)| place),
        }
    }

    /// The rows numbered `number` or more, each number's first, in their numbers' order.
    pub(crate) fn numbered_from(&self, number: i64) -> Box<dyn Iterator<Item = Row> + '_> {
        match self {
            Rows::Listed(l) => l.numbered_from(number),
            Rows::Held(p) => match p.first_from(number) {
                None => Box::new(std::iter::empty()),
                Some((start, _)) => Box::new(
                    p.iter_from(start)
                        .filter(|(_, piece)| piece.key() != NO_KEY)
                        .map(|(place, piece)| (piece.key(), place)),
                ),
            },
        }
    }

    /// The number of the row at `place`.
    pub(crate) fn number_at(&self, place: usize) -> Option<i64> {
        match self {
            Rows::Listed(l) => l.number_at(place),
            Rows::Held(p) => p.get(place).map(ooxml_opc::Piece::key).filter(|k| *k != NO_KEY),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushes_share_every_chunk_but_the_last_and_finds_agree_with_a_scan() {
        let mut rows = Listed::from_vec((1..=1500).map(|n| (n, n as usize * 2)).collect());
        let before = rows.clone();
        rows.push(1501, 3002);
        assert_eq!(rows.len(), 1501);
        assert!(Arc::ptr_eq(&rows.chunks[0], &before.chunks[0]));
        assert!(Arc::ptr_eq(&rows.chunks[1], &before.chunks[1]));
        assert_eq!(before.len(), 1500, "the copy is as it was");
        for number in [1, 2, 700, 1500, 1501] {
            assert_eq!(rows.place_of(number), Some(number as usize * 2));
            assert_eq!(rows.number_at(number as usize * 2), Some(number));
        }
        assert_eq!(rows.place_of(1502), None);
        assert_eq!(rows.number_at(3), None);
        assert_eq!(
            rows.numbered_from(1499).collect::<Vec<_>>(),
            [(1499, 2998), (1500, 3000), (1501, 3002)]
        );
    }

    #[test]
    fn rows_out_of_order_or_repeated_are_found_by_their_first_place() {
        let rows = Rows::from_vec(vec![(3, 0), (1, 1), (3, 2), (5, 4)]);
        assert!(!rows.ascending());
        assert_eq!(rows.place_of(3), Some(0));
        assert_eq!(rows.numbered_from(2).collect::<Vec<_>>(), [(3, 0), (5, 4)]);
        let mut pushed = rows.clone();
        pushed.push(4, 6);
        assert_eq!(pushed.place_of(4), Some(6));
        let mut ascending = Rows::from_vec(vec![(1, 0), (2, 1)]);
        ascending.push(2, 2);
        assert!(!ascending.ascending());
        assert_eq!(ascending.place_of(2), Some(1));
    }
}
