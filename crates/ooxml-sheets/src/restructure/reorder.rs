//! Owns: a contiguous span of a sheet's rows or columns put in a new order in one step
//! ([`reorder`], round 63 R3.6): the order taken apart into Excel's own moves (Cut, then
//! Insert Cut Cells, of one line: [`Move`]), each done by [`restructure`] on the package the
//! one before left, so every reference follows as it follows those moves one by one in Excel.
//!
//! Every move is checked before anything is kept: the first refused refuses the whole order,
//! the caller's workbook unchanged.
//!
//! Must not: name a cell's value or a formula's text.

use super::{restructure, Line, Lines, Move, Restructured};
use crate::manage::Refused;
use crate::policy::Allowed;
use crate::{SheetsError, Workbook};
use ooxml_fonts::OfficeTables;

/// What a new order did: the moves it took, and the last move's [`Restructured`] with the
/// counts of every move summed (`formulas`: rewrites, a formula moved twice counted twice;
/// `broken` once per place).
#[derive(Debug, Clone)]
pub struct Reordered {
    /// The moves, in the order done, each numbered as the lines stood before it.
    pub moves: Vec<Move>,
    /// The package after the last move, with the counts of all.
    pub done: Restructured,
}

/// The lines `first..first + order.len()` along `axis` of the sheet at `which` put in the
/// order `order` gives (each the line, as numbered now, that goes at that place); `None` when
/// they are in that order already.
///
/// # Errors
/// [`Refused`]: an order that is not the span's lines each once (`bad_order`), or the first
/// move's refusal ([`restructure`]'s codes).
pub fn reorder(
    book: &Workbook,
    which: usize,
    axis: Line,
    order: &[u32],
    allowed: Option<&Allowed>,
    office: &OfficeTables,
) -> Result<Option<Reordered>, Refused> {
    let moves = moves(axis, order).ok_or_else(|| {
        let entry = book.sheets().get(which);
        match entry {
            Some(entry) => super::refused(
                "bad_order",
                "order lists each line of one unbroken span once".into(),
                entry,
            ),
            None => Refused::from(SheetsError::NotAWorkbook),
        }
    })?;
    if moves.is_empty() {
        return Ok(None);
    }
    let mut current: Option<Restructured> = None;
    let (mut formulas, mut broken) = (0, Vec::<String>::new());
    let mut removed = std::collections::BTreeMap::new();
    for m in &moves {
        let lines = Lines::moving(axis, m.first, m.last, m.before);
        let step = match &current {
            None => restructure(book, which, lines, allowed, office)?,
            Some(done) => {
                let next = Workbook::from_package(done.package.clone())?;
                restructure(&next, which, lines, allowed, office)?
            }
        };
        formulas += step.formulas;
        for place in &step.broken {
            if !broken.contains(place) {
                broken.push(place.clone());
            }
        }
        for (kind, n) in &step.removed {
            *removed.entry(*kind).or_insert(0) += n;
        }
        current = Some(step);
    }
    let Some(mut done) = current else {
        return Ok(None);
    };
    done.formulas = formulas;
    done.broken = broken;
    done.removed = removed;
    Ok(Some(Reordered { moves, done }))
}

/// The one-line moves that put the span in `order` (`None`: not each line of one unbroken
/// span once): at each place in turn, the line that belongs there moved before the line there
/// now; places already right take none.
fn moves(axis: Line, order: &[u32]) -> Option<Vec<Move>> {
    let first = *order.iter().min()?;
    let last = *order.iter().max()?;
    let count = u32::try_from(order.len()).ok()?;
    if last - first + 1 != count || last > axis.limit() {
        return None;
    }
    let mut seen = vec![false; order.len()];
    for &n in order {
        let at = usize::try_from(n - first).ok()?;
        if std::mem::replace(seen.get_mut(at)?, true) {
            return None;
        }
    }
    let mut now: Vec<u32> = (first..=last).collect();
    let mut out = Vec::new();
    for (i, &wanted) in order.iter().enumerate() {
        let j = now.iter().position(|&n| n == wanted)?;
        if j != i {
            let place = |k: usize| first + u32::try_from(k).unwrap_or(0);
            out.push(Move {
                first: place(j),
                last: place(j),
                before: place(i),
            });
            let line = now.remove(j);
            now.insert(i, line);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_is_taken_apart_into_moves_before_each_place() {
        // C, A, B over A:C: C before A, then nothing else
        let got = moves(Line::Column, &[3, 1, 2]).unwrap();
        assert_eq!(
            got,
            [Move {
                first: 3,
                last: 3,
                before: 1
            }]
        );
        // B, C, A: C before A after B before A
        let got = moves(Line::Column, &[2, 3, 1]).unwrap();
        assert_eq!(
            got,
            [
                Move {
                    first: 2,
                    last: 2,
                    before: 1
                },
                Move {
                    first: 3,
                    last: 3,
                    before: 2
                }
            ]
        );
        assert!(moves(Line::Row, &[5, 6, 7]).unwrap().is_empty());
    }

    #[test]
    fn an_order_with_a_gap_or_a_line_twice_is_none() {
        assert!(moves(Line::Column, &[1, 3]).is_none());
        assert!(moves(Line::Column, &[1, 1, 2]).is_none());
        assert!(moves(Line::Column, &[]).is_none());
    }
}
