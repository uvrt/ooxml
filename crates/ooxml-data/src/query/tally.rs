//! Values counted with bounded memory ([`Tally`]): exactly while there are at most `cap`
//! distinct values, then as a Misra-Gries summary of `k` counters. Each value in more than
//! `n / (k + 1)` of the `n` counted is then still among the counters (its count low by at
//! most that much: a second pass counts them exactly). A summary at `2k` counters is reduced by its `(k + 1)`th largest
//! count (the reduction of mergeable summaries: Agarwal et al., 2012); the exact counts
//! past the cap are reduced the same way, so each value costs one hash look-up, amortized.

use foldhash::fast::RandomState;
use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

/// Values and their counts: exact up to `cap` distinct values, a summary past it.
#[derive(Debug)]
pub(super) struct Tally<K> {
    counts: HashMap<K, u64, RandomState>,
    cap: usize,
    /// The counters a summary keeps.
    k: usize,
    /// Past the cap: counting as a summary.
    over: bool,
}

impl<K: Hash + Eq> Tally<K> {
    /// Exact up to `cap` distinct values; past it a summary of `k` counters (at least 1).
    pub fn new(cap: usize, k: usize) -> Self {
        Self {
            counts: HashMap::default(),
            cap,
            k: k.max(1),
            over: false,
        }
    }

    /// `n` more of `key`, made owned only when new.
    pub fn add<Q>(&mut self, key: &Q, n: u64)
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ToOwned<Owned = K> + ?Sized,
    {
        if let Some(count) = self.counts.get_mut(key) {
            *count += n;
            return;
        }
        self.counts.insert(key.to_owned(), n);
        if !self.over && self.counts.len() > self.cap {
            self.over = true;
            self.reduce();
        } else if self.over && self.counts.len() >= 2 * self.k {
            self.reduce();
        }
    }

    /// The counters cut to at most `k`: each lowered by the `(k + 1)`th largest count, those
    /// left without a count dropped.
    fn reduce(&mut self) {
        if self.counts.len() <= self.k {
            return;
        }
        let mut counts: Vec<u64> = self.counts.values().copied().collect();
        let (_, &mut cut, _) = counts.select_nth_unstable_by(self.k, |a, b| b.cmp(a));
        self.counts.retain(|_, c| {
            *c = c.saturating_sub(cut);
            *c > 0
        });
        // The exact counts' room goes: a reduction visits every slot.
        self.counts.shrink_to(2 * self.k);
    }

    /// More than `cap` distinct values were met: the counts are a summary's.
    pub fn over(&self) -> bool {
        self.over
    }

    /// The values met (exact), or a summary's counters, each with its count.
    pub fn into_counts(self) -> HashMap<K, u64, RandomState> {
        self.counts
    }

    /// The distinct values met so far, while exact.
    pub fn len(&self) -> usize {
        self.counts.len()
    }
}

/// The `n` largest of `counts` (most first, then by `order`).
pub(super) fn largest<K>(
    counts: impl IntoIterator<Item = (K, u64)>,
    n: usize,
    order: impl Fn(&K, &K) -> std::cmp::Ordering,
) -> Vec<(K, u64)> {
    let mut all: Vec<(K, u64)> = counts.into_iter().collect();
    let by = |a: &(K, u64), b: &(K, u64)| b.1.cmp(&a.1).then_with(|| order(&a.0, &b.0));
    if all.len() > n && n > 0 {
        all.select_nth_unstable_by(n - 1, by);
        all.truncate(n);
    } else if n == 0 {
        all.clear();
    }
    all.sort_by(by);
    all
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn exact_up_to_the_cap() {
        let mut t: Tally<u64> = Tally::new(10, 2);
        for v in [1, 2, 2, 3, 3, 3] {
            t.add(&v, 1);
        }
        assert!(!t.over());
        let counts = t.into_counts();
        assert_eq!((counts[&1], counts[&2], counts[&3]), (1, 2, 3));
    }

    #[test]
    fn past_the_cap_the_frequent_values_stay() {
        // 1,000 values once each, and value 0 in 300 of 1,300: past n / (k + 1).
        let mut t: Tally<u64> = Tally::new(50, 4);
        for v in 1..=1000u64 {
            t.add(&v, 1);
            if v % 10 < 3 {
                t.add(&0, 1);
            }
        }
        assert!(t.over());
        let counts = t.into_counts();
        assert!(counts.len() < 8, "{}", counts.len());
        let zero = counts[&0];
        assert!(zero <= 300 && zero + 1300 / 5 >= 300, "{zero}");
    }

    #[test]
    fn text_is_made_owned_only_when_new() {
        let mut t: Tally<String> = Tally::new(10, 2);
        t.add("a", 2);
        t.add("a", 1);
        assert_eq!(t.into_counts()["a"], 3);
    }

    #[test]
    fn the_largest_most_first_then_by_value() {
        let got = largest([(3u64, 1), (1, 5), (2, 5), (4, 2)], 3, |a, b| a.cmp(b));
        assert_eq!(got, [(1, 5), (2, 5), (4, 2)]);
    }
}
