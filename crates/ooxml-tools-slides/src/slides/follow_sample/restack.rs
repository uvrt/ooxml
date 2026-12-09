//! Owns: which of a copy's matched shapes a restack moves (main's ruling
//! `follow-restack-reported-2026-12-09`): 0.1 puts the matched shapes in the sample's
//! stacking order in the places they hold (`_restack`) and reports nothing; the reply reports
//! the shapes that had to move, the fewest: those outside the longest run of matched shapes
//! already in the sample's order. Of equally long runs, the one keeping the shapes the
//! matching reaches first (in its order, the reply's) is kept.
//!
//! Must not: change a slide, or word the reply.

use std::collections::BTreeSet;

/// The matched shapes that move: `matched` lists each matched pair in the matching's order as
/// (its place in the sample's stacking order, its place in the copy's); the places in the
/// matching's order of those that move (none where the copy's are in the sample's order).
pub(super) fn moved(matched: &[(usize, usize)]) -> BTreeSet<usize> {
    // the pairs in the copy's stacking order: (sample place, matching place)
    let mut order: Vec<(usize, usize, usize)> = matched.iter().enumerate().map(|(i, (t, m))| (*m, *t, i)).collect();
    order.sort_unstable();
    let stack: Vec<(usize, usize)> = order.into_iter().map(|(_, t, i)| (t, i)).collect();
    let best = longest(&stack, &BTreeSet::new());
    // greedily, in the matching's order: keep a shape where a longest run still holds it
    let mut kept = BTreeSet::new();
    for index in 0..matched.len() {
        kept.insert(index);
        if longest(&stack, &kept) < best {
            kept.remove(&index);
        }
    }
    (0..matched.len()).filter(|i| !kept.contains(i)).collect()
}

/// The longest run of `stack` (each `(sample place, matching place)`, in the copy's order)
/// rising in the sample's places that holds every one of `kept` (by matching place); 0 where
/// none does.
fn longest(stack: &[(usize, usize)], kept: &BTreeSet<usize>) -> usize {
    let required: Vec<bool> = stack.iter().map(|(_, i)| kept.contains(i)).collect();
    // ends[i]: the longest run ending at i holding every required one before i; 0: none
    let mut ends = vec![0usize; stack.len()];
    for (i, (t, _)) in stack.iter().enumerate() {
        let none_before = !required.iter().take(i).any(|r| *r);
        let mut best = usize::from(none_before);
        for j in (0..i).rev() {
            let (Some((u, _)), Some(end)) = (stack.get(j), ends.get(j)) else {
                continue;
            };
            if *end > 0 && u < t {
                best = best.max(end + 1);
            }
            // a required one between j and i would be skipped further back
            if required.get(j).copied().unwrap_or(false) {
                break;
            }
        }
        if let Some(end) = ends.get_mut(i) {
            *end = best;
        }
    }
    let last = required.iter().rposition(|r| *r);
    ends.iter()
        .enumerate()
        .filter(|(i, _)| last.is_none_or(|l| *i >= l))
        .map(|(_, e)| *e)
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn the_fewest_shapes_move() {
        // one shape brought to the front: it alone moves
        assert_eq!(moved(&[(0, 0), (1, 1), (2, 4), (3, 2), (4, 3)]), [2].into());
        // in the sample's order already: none
        assert!(moved(&[(0, 0), (1, 1), (2, 2)]).is_empty());
        // two swapped: of the equally long runs, the one keeping the first matched
        assert_eq!(moved(&[(0, 1), (1, 0)]), [1].into());
        assert!(moved(&[]).is_empty());
    }
}
