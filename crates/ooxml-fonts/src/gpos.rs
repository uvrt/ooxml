//! Owns: `GPOS`'s `kern` feature, pair adjustments only -- the first glyph's advance change
//! (`PairPos` formats 1 and 2, through `Extension` lookups; each lookup's first subtable
//! that covers the pair) -- which Word applies to a watermark's letters. A port of
//! docx2svg's `outlines.PairKerning`.
//!
//! Must not: shape text, or apply any other lookup or feature (Word's body text is kerned
//! by the legacy `kern` table: [`crate::kern`]).

use crate::be::{i16_at, u16_at, u32_at};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// A coverage table as read (`_coverage`): a glyph's coverage index, where a glyph stated
/// twice takes its last statement. A range is kept as a range, never spread out glyph by
/// glyph: a malformed table's ranges may claim every glyph many times over.
enum Coverage {
    /// Format 1: the glyphs listed.
    Glyphs(HashMap<u16, usize>),
    /// Format 2: `(start, end, the start's index)`, in order.
    Ranges(Vec<(u16, u16, usize)>),
}

impl Coverage {
    fn get(&self, glyph: u16) -> Option<usize> {
        match self {
            Coverage::Glyphs(map) => map.get(&glyph).copied(),
            Coverage::Ranges(ranges) => ranges
                .iter()
                .rev()
                .find(|(start, end, _)| *start <= glyph && glyph <= *end)
                .map(|(start, _, index)| index + usize::from(glyph - start)),
        }
    }
}

/// A class definition as read (`_class_def`): a glyph's class, 0 where none is stated, a
/// glyph stated twice taking its last non-zero class. Ranges are kept as ranges.
enum ClassDef {
    /// Format 1: the glyphs from the first, with a class.
    Glyphs(HashMap<u16, u16>),
    /// Format 2: `(start, end, class)` of the ranges with a class, in order.
    Ranges(Vec<(u16, u16, u16)>),
}

impl ClassDef {
    fn get(&self, glyph: u16) -> u16 {
        match self {
            ClassDef::Glyphs(map) => map.get(&glyph).copied().unwrap_or(0),
            ClassDef::Ranges(ranges) => ranges
                .iter()
                .rev()
                .find(|(start, end, _)| *start <= glyph && glyph <= *end)
                .map_or(0, |(_, _, class)| *class),
        }
    }
}

/// A format 2 subtable's classes: the first glyph's, the second's, and their counts.
type Classes = (Arc<ClassDef>, Arc<ClassDef>, u16, u16);

/// One `PairPos` subtable read.
struct PairPos {
    format: u16,
    coverage: Arc<Coverage>,
    first_value: u16,
    second_value: u16,
    classes: Option<Classes>,
}

/// A `GPOS` table's `kern` pair adjustments.
pub(crate) struct PairKerning {
    table: Vec<u8>,
    /// Per lookup, its pair subtables (a subtable two lookups share, read once).
    lookups: Vec<Vec<(usize, Arc<PairPos>)>>,
}

/// A `GPOS` table's parts, each read once however many offsets lead to it.
///
/// A well-formed table states each part in bytes of its own, so the distinct parts read
/// come to no more bytes than the table has. More can only be parts laid over each other
/// (subtables a few bytes apart, each naming tens of thousands of the same ranges), and
/// such a table is refused before the part that passes its size is read.
struct Parts<'a> {
    table: &'a [u8],
    /// The table's bytes no part read so far has claimed.
    unclaimed: usize,
    pairs: HashMap<usize, Arc<PairPos>>,
    coverages: HashMap<usize, Arc<Coverage>>,
    class_defs: HashMap<usize, Arc<ClassDef>>,
}

impl<'a> Parts<'a> {
    fn new(table: &'a [u8]) -> Parts<'a> {
        Parts {
            table,
            unclaimed: table.len(),
            pairs: HashMap::new(),
            coverages: HashMap::new(),
            class_defs: HashMap::new(),
        }
    }

    /// Claim a part's bytes: a header of `header` and `count` records of `record`; `None`
    /// where the table has not that many left.
    fn claim(&mut self, header: usize, count: usize, record: usize) -> Option<()> {
        self.unclaimed = self.unclaimed.checked_sub(header + count * record)?;
        Some(())
    }

    /// The lookups the feature table at `at` lists.
    fn feature(&mut self, at: usize) -> Option<Vec<u16>> {
        let count = usize::from(u16_at(self.table, at + 2)?);
        self.claim(4, count, 2)?;
        (0..count).map(|k| u16_at(self.table, at + 4 + 2 * k)).collect()
    }

    fn coverage(&mut self, at: usize) -> Option<Arc<Coverage>> {
        if let Some(read) = self.coverages.get(&at) {
            return Some(Arc::clone(read));
        }
        let table = self.table;
        let format = u16_at(table, at)?;
        let count = usize::from(u16_at(table, at + 2)?);
        let read = if format == 1 {
            self.claim(4, count, 2)?;
            let glyph = |i: usize| Some((u16_at(table, at + 4 + 2 * i)?, i));
            Coverage::Glyphs((0..count).map(glyph).collect::<Option<_>>()?)
        } else {
            self.claim(4, count, 6)?;
            let range = |i: usize| {
                let start = u16_at(table, at + 4 + 6 * i)?;
                let end = u16_at(table, at + 6 + 6 * i)?;
                Some((start, end, usize::from(u16_at(table, at + 8 + 6 * i)?)))
            };
            Coverage::Ranges((0..count).map(range).collect::<Option<_>>()?)
        };
        let read = Arc::new(read);
        self.coverages.insert(at, Arc::clone(&read));
        Some(read)
    }

    fn class_def(&mut self, at: usize) -> Option<Arc<ClassDef>> {
        if let Some(read) = self.class_defs.get(&at) {
            return Some(Arc::clone(read));
        }
        let table = self.table;
        let read = if u16_at(table, at)? == 1 {
            let first = u16_at(table, at + 2)?;
            let count = u16_at(table, at + 4)?;
            self.claim(6, usize::from(count), 2)?;
            let mut out = HashMap::new();
            for i in 0..count {
                let class = u16_at(table, at + 6 + 2 * usize::from(i))?;
                if class != 0 {
                    out.insert(first.wrapping_add(i), class);
                }
            }
            ClassDef::Glyphs(out)
        } else {
            let count = usize::from(u16_at(table, at + 2)?);
            self.claim(4, count, 6)?;
            let mut out = Vec::new();
            for i in 0..count {
                let start = u16_at(table, at + 4 + 6 * i)?;
                let end = u16_at(table, at + 6 + 6 * i)?;
                let class = u16_at(table, at + 8 + 6 * i)?;
                if class != 0 {
                    out.push((start, end, class));
                }
            }
            ClassDef::Ranges(out)
        };
        let read = Arc::new(read);
        self.class_defs.insert(at, Arc::clone(&read));
        Some(read)
    }

    fn pair_pos(&mut self, at: usize) -> Option<Arc<PairPos>> {
        if let Some(read) = self.pairs.get(&at) {
            return Some(Arc::clone(read));
        }
        let table = self.table;
        let format = u16_at(table, at)?;
        // Its fields before the pair sets' offsets (format 1) or the class records.
        self.claim(if format == 1 { 10 } else { 16 }, 0, 0)?;
        let coverage = self.coverage(at + usize::from(u16_at(table, at + 2)?))?;
        let (first_value, second_value) = (u16_at(table, at + 4)?, u16_at(table, at + 6)?);
        let classes = if format == 1 {
            None
        } else {
            let first = self.class_def(at + usize::from(u16_at(table, at + 8)?))?;
            let second = self.class_def(at + usize::from(u16_at(table, at + 10)?))?;
            Some((first, second, u16_at(table, at + 12)?, u16_at(table, at + 14)?))
        };
        let read = Arc::new(PairPos {
            format,
            coverage,
            first_value,
            second_value,
            classes,
        });
        self.pairs.insert(at, Arc::clone(&read));
        Some(read)
    }
}

/// A ValueRecord's size in bytes.
fn value_size(format: u16) -> usize {
    2 * (format & 0xFF).count_ones() as usize
}

/// A ValueRecord's XAdvance (0 where it states none).
fn x_advance(table: &[u8], at: usize, format: u16) -> i64 {
    if format & 4 == 0 {
        return 0;
    }
    i16_at(table, at + 2 * (format & 3).count_ones() as usize).map_or(0, i64::from)
}

/// Two are the same pairs where their tables are.
impl PartialEq for PairKerning {
    fn eq(&self, other: &PairKerning) -> bool {
        self.table == other.table
    }
}

impl std::fmt::Debug for PairKerning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairKerning")
            .field("table_bytes", &self.table.len())
            .field("lookups", &self.lookups.len())
            .finish()
    }
}

impl PairKerning {
    /// The `kern` feature's pair lookups of `table`; `None` where it has none or cannot be
    /// read.
    pub fn new(table: &[u8]) -> Option<PairKerning> {
        let mut parts = Parts::new(table);
        // Each reference to a subtable is stated in two bytes: more references than the
        // table has pairs of bytes can only be the same bytes read again and again
        // (lookups pointing at one list), and such a table is refused.
        let budget = table.len() / 2;
        let features = usize::from(u16_at(table, 6)?);
        let lookups_at = usize::from(u16_at(table, 8)?);
        let count = usize::from(u16_at(table, features)?);
        let mut indices: BTreeSet<u16> = BTreeSet::new();
        let mut read: BTreeSet<usize> = BTreeSet::new();
        for i in 0..count {
            let record = features + 2 + 6 * i;
            let tag = table.get(record..record + 4)?;
            let offset = usize::from(u16_at(table, record + 4)?);
            // Two records of one feature table give the same lookups: read it once.
            if tag == b"kern" && read.insert(offset) {
                indices.extend(parts.feature(features + offset)?);
            }
        }
        let lookup_count = u16_at(table, lookups_at)?;
        let mut references = 0_usize;
        let mut lookups = Vec::new();
        for index in indices {
            if index >= lookup_count {
                continue;
            }
            let at = lookups_at + usize::from(u16_at(table, lookups_at + 2 + 2 * usize::from(index))?);
            let kind = u16_at(table, at)?;
            let n = usize::from(u16_at(table, at + 4)?);
            references += n;
            if references > budget {
                return None;
            }
            let mut found = Vec::new();
            for j in 0..n {
                let mut sub = at + usize::from(u16_at(table, at + 6 + 2 * j)?);
                let mut sub_kind = kind;
                if kind == 9 {
                    sub_kind = u16_at(table, sub + 2)?;
                    sub += usize::try_from(u32_at(table, sub + 4)?).ok()?;
                }
                if sub_kind == 2 {
                    found.push((sub, parts.pair_pos(sub)?));
                }
            }
            if !found.is_empty() {
                lookups.push(found);
            }
        }
        if lookups.is_empty() {
            return None;
        }
        Some(PairKerning {
            table: table.to_vec(),
            lookups,
        })
    }

    /// The kerning between glyphs `left` and `right`, font units.
    pub fn pair(&self, left: u16, right: u16) -> i64 {
        let t = &self.table;
        let mut total = 0;
        for lookup in &self.lookups {
            for (at, sub) in lookup {
                let Some(index) = sub.coverage.get(left) else {
                    continue;
                };
                let record = value_size(sub.first_value) + value_size(sub.second_value);
                match &sub.classes {
                    None if sub.format == 1 => {
                        let Some(hit) = pair_set_hit(t, *at, index, record, right) else {
                            continue;
                        };
                        total += x_advance(t, hit, sub.first_value);
                    }
                    Some((first, second, count1, count2)) => {
                        let (c1, c2) = (first.get(left), second.get(right));
                        if c1 < *count1 && c2 < *count2 {
                            let cell = usize::from(c1) * usize::from(*count2) + usize::from(c2);
                            total += x_advance(t, at + 16 + cell * record, sub.first_value);
                        }
                    }
                    None => {}
                }
                break;
            }
        }
        total
    }
}

/// Where a format 1 subtable's pair set holds `right`'s value records (the first's).
fn pair_set_hit(t: &[u8], at: usize, index: usize, record: usize, right: u16) -> Option<usize> {
    let sets = at + usize::from(u16_at(t, at + 10 + 2 * index)?);
    let n = i64::from(u16_at(t, sets)?);
    let (mut lo, mut hi) = (0_i64, n - 1);
    while lo <= hi {
        let mid = (lo + hi).div_euclid(2);
        let offset = sets + 2 + usize::try_from(mid).ok()? * (2 + record);
        let second = u16_at(t, offset)?;
        if second == right {
            return Some(offset + 2);
        }
        if second < right {
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(out: &mut Vec<u8>, values: &[u16]) {
        for v in values {
            out.extend_from_slice(&v.to_be_bytes());
        }
    }

    /// A `GPOS` table: a `kern` feature, one pair lookup of one format 1 subtable whose
    /// coverage is `ranges` ranges each claiming every glyph, glyph 0 kerned -50 before 5.
    fn table(ranges: u16) -> Vec<u8> {
        let mut t = Vec::new();
        put(&mut t, &[1, 0, 0, 10, 24]); // version, script list, feature list, lookup list
        put(&mut t, &[1]); // feature list at 10: one record
        t.extend_from_slice(b"kern");
        put(&mut t, &[8, 0, 1, 0]); // its offset (18 - 10), feature: no params, one lookup: 0
        put(&mut t, &[1, 4]); // lookup list at 24: one lookup, at 28
        put(&mut t, &[2, 0, 1, 8]); // lookup at 28: pair, no flags, one subtable, at 36
        put(&mut t, &[1, 18, 4, 0, 1, 12]); // pair pos at 36: format 1, coverage at 54, XAdvance
        put(&mut t, &[1, 5, (-50_i16).cast_unsigned()]); // pair set at 48: glyph 5, -50
        put(&mut t, &[2, ranges]); // coverage at 54: ranges
        for _ in 0..ranges {
            put(&mut t, &[0, u16::MAX, 0]);
        }
        t
    }

    #[test]
    fn a_coverage_of_ranges_claiming_every_glyph_again_and_again_is_read_quickly() {
        // The fuzzer's `glyph_ink` timeout: ranges spread out glyph by glyph were billions of
        // insertions; kept as ranges, the table reads in a moment and answers the same.
        let started = std::time::Instant::now();
        let kerning = PairKerning::new(&table(4000)).expect("a pair lookup");
        assert_eq!(kerning.pair(0, 5), -50);
        assert_eq!(kerning.pair(0, 6), 0);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_feature_read_from_more_references_than_the_table_holds_is_refused() {
        let mut t = table(1);
        // The lookup states 40,000 subtables, all the same offset: more references than
        // the table has pairs of bytes.
        let at = 28 + 4;
        t.splice(at..at + 2, 40_000_u16.to_be_bytes());
        assert!(PairKerning::new(&t).is_none());
    }

    /// A `GPOS` table: a `kern` feature, one pair lookup of the subtables at `subtables`
    /// (offsets from the first byte after the lookup), then `rest`.
    fn table_of(subtables: &[u16], rest: &[u16]) -> Vec<u8> {
        let mut t = Vec::new();
        put(&mut t, &[1, 0, 0, 10, 24]);
        put(&mut t, &[1]);
        t.extend_from_slice(b"kern");
        put(&mut t, &[8, 0, 1, 0]);
        put(&mut t, &[1, 4]);
        let count = u16::try_from(subtables.len()).unwrap();
        put(&mut t, &[2, 0, count]);
        for at in subtables {
            put(&mut t, &[6 + 2 * count + at]);
        }
        put(&mut t, rest);
        t
    }

    #[test]
    fn subtables_laid_over_each_other_are_refused() {
        // The fuzzer's `glyph_ink` out of memory: 29,978 subtables a few bytes apart, their
        // coverages and classes 5.8 GB of a 755 KB table. Here every word is 512: at any
        // of them a subtable whose coverage and classes, 512 bytes on, state 512 ranges.
        let subtables: Vec<u16> = (0..40).map(|k| 2 * k).collect();
        assert!(PairKerning::new(&table_of(&subtables, &[512; 4000])).is_none());
        assert!(PairKerning::new(&table_of(&subtables[..1], &[512; 4000])).is_some());
    }

    #[test]
    fn a_coverage_many_subtables_share_is_read_once() {
        // 40 subtables of 12 bytes, then their one pair set and their one coverage of 100
        // ranges: 604 bytes, more than the table holds were it counted for each.
        let mut rest = Vec::new();
        for k in 0..40_u16 {
            let to_set = 12 * (40 - k);
            rest.extend([1, to_set + 6, 4, 0, 1, to_set]);
        }
        rest.extend([1, 5, (-50_i16).cast_unsigned(), 2, 100]);
        for glyph in 0..100 {
            rest.extend([glyph, glyph, 0]);
        }
        let subtables: Vec<u16> = (0..40).map(|k| 12 * k).collect();
        let kerning = PairKerning::new(&table_of(&subtables, &rest)).expect("a pair lookup");
        assert_eq!((kerning.pair(99, 5), kerning.pair(100, 5)), (-50, 0));
    }
}
