//! Owns: [`Rows`], a sheet's rows as a writer indexes them: each row's number and place in
//! `sheetData`, in document order, held in shared chunks so that the index a version carries
//! to the next ([`super::SheetLayout`]) and the next one's, a few rows longer, share every
//! chunk but the last (r61-append: a copy per version kept by undo cost the table's size each
//! time); a row found by number by binary search where the rows ascend, else through the
//! first place of each number.
//!
//! Must not: read a row, or know what `sheetData` holds besides the places it is given.

use std::collections::BTreeMap;
use std::sync::Arc;

/// Rows in one chunk: every chunk but the last holds this many.
const CHUNK: usize = 512;

/// A row's number and its place among `sheetData`'s children.
pub(crate) type Row = (i64, usize);

/// Each row's number and place, in document order (places ascend).
#[derive(Debug, Clone, Default)]
pub(crate) struct Rows {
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
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl Eq for Rows {}

impl Rows {
    /// The rows of `rows` (in document order).
    pub(crate) fn from_vec(rows: Vec<Row>) -> Rows {
        let ascending =
            rows.iter().zip(rows.iter().skip(1)).all(|(a, b)| b.0 > a.0) && rows.first().is_none_or(|r| r.0 > 0);
        let numbers = (!ascending).then(|| {
            let mut first = BTreeMap::new();
            for (number, place) in &rows {
                first.entry(*number).or_insert(*place);
            }
            Arc::new(first)
        });
        Rows {
            len: rows.len(),
            chunks: rows.chunks(CHUNK).map(|c| Arc::new(c.to_vec())).collect(),
            ascending,
            numbers,
        }
    }

    /// How many rows.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Whether the rows are numbered 1 and up in ascending order.
    pub(crate) fn ascending(&self) -> bool {
        self.ascending
    }

    /// The last row.
    pub(crate) fn last(&self) -> Option<Row> {
        self.chunks.last().and_then(|c| c.last()).copied()
    }

    /// The rows in document order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = Row> + '_ {
        self.chunks.iter().flat_map(|c| c.iter().copied())
    }

    /// Row `number` put last, at `place` (after every row: its place past theirs); the index
    /// built again where it would no longer ascend.
    pub(crate) fn push(&mut self, number: i64, place: usize) {
        let last = self.last();
        if !self.ascending || last.is_some_and(|(n, p)| n >= number || p >= place) || number <= 0 {
            let mut rows: Vec<Row> = self.iter().collect();
            rows.push((number, place));
            *self = Rows::from_vec(rows);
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
    pub(crate) fn place_of(&self, number: i64) -> Option<usize> {
        if let Some(numbers) = &self.numbers {
            return numbers.get(&number).copied();
        }
        self.get(self.first_index_from(number))
            .filter(|(n, _)| *n == number)
            .map(|(_, place)| place)
    }

    /// The rows numbered `number` or more, each number's first, in their numbers' order.
    pub(crate) fn numbered_from(&self, number: i64) -> Box<dyn Iterator<Item = Row> + '_> {
        match &self.numbers {
            Some(numbers) => Box::new(numbers.range(number..).map(|(n, p)| (*n, *p))),
            None => {
                let start = self.first_index_from(number);
                Box::new((start..self.len).filter_map(|i| self.get(i)))
            }
        }
    }

    /// The number of the row at `place`.
    pub(crate) fn number_at(&self, place: usize) -> Option<i64> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushes_share_every_chunk_but_the_last_and_finds_agree_with_a_scan() {
        let mut rows = Rows::from_vec((1..=1500).map(|n| (n, n as usize * 2)).collect());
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
