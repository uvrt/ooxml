//! Owns: which columns runs of cells hold ([`Columns`]), so that the next cell of an area is
//! found without passing over the cells beside it: the columns of each set of cells as runs,
//! of each [`FAN`] of those together, and so on up to one of all. A search looks at `FAN` sets
//! of a level at most on its way up and down, however far the next cell is.
//!
//! Must not: hold a cell, or know a row.

/// How many sets of a level one set of the level above holds.
const FAN: usize = 16;
/// How many cells one of a block's lowest sets holds.
pub(crate) const CELLS: usize = 64;

/// Columns, first to last.
pub(crate) type Run = (u16, u16);

#[cfg(test)]
thread_local! {
    /// The sets this thread's searches looked at.
    pub(crate) static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The columns of sets of cells, in order; see the module.
#[derive(Debug, Default)]
pub(crate) struct Columns {
    /// The sets given, then those of `FAN` of them each, up to one (none for no set).
    levels: Vec<Level>,
}

/// Sets of columns: each its runs, in order and apart.
#[derive(Debug, Default)]
struct Level {
    /// Where each set's runs end; they start where those of the one before end.
    ends: Vec<u32>,
    runs: Vec<Run>,
}

impl Level {
    fn push(&mut self, runs: &mut Vec<Run>) {
        self.runs.append(runs);
        self.ends.push(u32::try_from(self.runs.len()).unwrap_or(u32::MAX));
    }

    fn set(&self, at: usize) -> &[Run] {
        let end = |at: usize| self.ends.get(at).map_or(self.runs.len(), |end| *end as usize);
        let from = at.checked_sub(1).map_or(0, end);
        self.runs.get(from..end(at)).unwrap_or_default()
    }

    /// The first set of `from..to` that holds a column of `columns`.
    fn first(&self, from: usize, to: usize, columns: Run) -> Option<usize> {
        (from..to.min(self.ends.len())).find(|at| {
            #[cfg(test)]
            LOOKS.with(|looks| looks.set(looks.get() + 1));
            let runs = self.set(*at);
            let near = runs.partition_point(|run| run.1 < columns.0);
            runs.get(near).is_some_and(|run| run.0 <= columns.1)
        })
    }
}

/// `run` put among `runs`, those it meets or touches made one with it.
fn add(runs: &mut Vec<Run>, run: Run) {
    let from = runs.partition_point(|r| r.1.saturating_add(1) < run.0);
    let to = runs.partition_point(|r| r.0 <= run.1.saturating_add(1));
    match runs.get(from..to) {
        Some([]) | None => runs.insert(from, run),
        Some([one]) if one.0 <= run.0 && run.1 <= one.1 => {}
        Some(met) => {
            let first = met.first().map_or(run.0, |r| r.0.min(run.0));
            let last = met.last().map_or(run.1, |r| r.1.max(run.1));
            runs.splice(from..to, [(first, last)]);
        }
    }
}

impl Columns {
    /// Those of `sets`, each given as runs in any order.
    pub(crate) fn of<S: IntoIterator<Item = Run>>(sets: impl Iterator<Item = S>) -> Columns {
        let (mut level, mut runs) = (Level::default(), Vec::new());
        for set in sets {
            set.into_iter().for_each(|run| add(&mut runs, run));
            level.push(&mut runs);
        }
        let mut levels = Vec::new();
        while level.ends.len() > 1 {
            let mut above = Level::default();
            for first in (0..level.ends.len()).step_by(FAN) {
                let below = (first..level.ends.len().min(first + FAN)).flat_map(|at| level.set(at));
                below.for_each(|run| add(&mut runs, *run));
                above.push(&mut runs);
            }
            levels.push(std::mem::replace(&mut level, above));
        }
        levels.push(level);
        Columns { levels }
    }

    /// Those of cells in these `columns`, a set for each [`CELLS`] of them.
    pub(crate) fn of_cells(columns: &mut dyn Iterator<Item = u32>) -> Columns {
        let run = |column: u32| {
            let column = u16::try_from(column).unwrap_or(u16::MAX);
            (column, column)
        };
        let mut columns = columns.map(run).peekable();
        Columns::of(std::iter::from_fn(|| {
            columns.peek()?;
            Some(columns.by_ref().take(CELLS).collect::<Vec<_>>())
        }))
    }

    /// The columns of all.
    pub(crate) fn all(&self) -> &[Run] {
        self.levels.last().map_or(&[], |level| level.set(0))
    }

    /// The first set at `from` or after it that holds a column of `columns`.
    pub(crate) fn next(&self, from: usize, columns: Run) -> Option<usize> {
        let (mut at, mut height) = (from, 0);
        let found = loop {
            let end = (at / FAN + 1) * FAN;
            if let Some(found) = self.levels.get(height)?.first(at, end, columns) {
                break found;
            }
            (at, height) = (end / FAN, height + 1);
        };
        // what a set holds, one of those below it does
        self.levels
            .get(..height)?
            .iter()
            .rev()
            .try_fold(found, |at, level| level.first(at * FAN, (at + 1) * FAN, columns))
    }

    /// The bytes it takes.
    pub(crate) fn bytes(&self) -> usize {
        let level = |l: &Level| size_of::<Level>() + l.ends.capacity() * 4 + l.runs.capacity() * size_of::<Run>();
        self.levels.iter().map(level).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_set_is_the_one_a_look_at_each_finds() {
        let mut state = 7_u64;
        let mut below = |n: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % n
        };
        for count in [0, 1, 15, 16, 17, 256, 257, 700] {
            // few sets hold much: a search goes far
            let sets: Vec<Vec<Run>> = (0..count)
                .map(|_| {
                    let runs = if below(20) == 0 { 1 + below(4) } else { below(8) / 7 };
                    let run = |first: u64, more: u64| (first as u16, (first + more) as u16);
                    (0..runs).map(|_| run(1 + below(40), below(3))).collect()
                })
                .collect();
            let made = Columns::of(sets.iter().cloned());
            for from in 0..=count {
                for columns in [(1, 1), (3, 5), (20, 20), (44, 60), (1, 16_384)] {
                    let meets = |set: &Vec<Run>| set.iter().any(|r| r.0 <= columns.1 && columns.0 <= r.1);
                    let looked = (from..count).find(|at| meets(&sets[*at]));
                    assert_eq!(made.next(from, columns), looked, "{count} from {from}: {columns:?}");
                }
            }
            assert!(
                made.all().windows(2).all(|w| w[0].1 + 1 < w[1].0),
                "apart: {:?}",
                made.all()
            );
        }
    }
}
