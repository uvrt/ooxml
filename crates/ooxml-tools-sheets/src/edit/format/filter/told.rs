//! Owns: an AutoFilter's criteria that find nothing: the values written in quotes its text
//! columns show only without them, read so before anything is written, and the criteria that
//! keep no row (`ooxml_tools::filters`).
//!
//! Must not: read or write the workbook.

use super::judge::Judged;
use super::{Column, Reading, Wanted};
use ooxml_sheets::filter::{bool_text, same, Condition, Letters, Op, Shown};
use ooxml_tools::filters::{unquoted, Filters, Has, Sample, Unmatched, NONE_MEETS_ALL};

/// The comparison `op` makes of a text, before any negation; `None` for one of order.
fn of_text(op: Op) -> Option<Op> {
    match op {
        Op::Eq | Op::Ne => Some(Op::Eq),
        Op::Begins | Op::NotBegins => Some(Op::Begins),
        Op::Ends | Op::NotEnds => Some(Op::Ends),
        Op::Contains | Op::NotContains => Some(Op::Contains),
        _ => None,
    }
}

/// Whether most of the cells that are not blank show text.
fn is_text(column: &Column) -> bool {
    let filled = column.cells.iter().filter(|c| !c.is_blank());
    let (texts, all) = filled.fold((0, 0), |(t, n), c| {
        (t + usize::from(matches!(c, Shown::Text(_))), n + 1)
    });
    2 * texts > all
}

/// `text`'s value without its quotes where no cell of `column` `shows` it as written, and
/// one does without. A cell not known to be alike counts as one that does.
fn read(text: &mut String, column: &Column, shows: impl Fn(&Shown, &str) -> bool) -> bool {
    let Some(inner) = unquoted(text).map(str::to_owned) else {
        return false;
    };
    let any = |t: &str| column.cells.iter().any(|c| shows(c, t));
    let bare = !any(text) && any(&inner);
    if bare {
        *text = inner;
    }
    bare
}

/// Reads the quoted values of `wanted` without their quotes, where only so their columns
/// show them.
pub(super) fn settle(wanted: &mut [Wanted], reading: &Reading, letters: Letters) -> Filters {
    let mut out = Filters::default();
    for (i, (want, column)) in wanted.iter_mut().zip(&reading.columns).enumerate() {
        if !is_text(column) {
            continue;
        }
        let mut say = |place: String, text: &str| {
            let at = format!("/filter/{i}/{place}");
            out.unquoted.push((at, Some(want.header.clone()), text.to_owned()));
        };
        let lone = want.op != "values";
        for (k, text) in want.values.iter_mut().flatten().enumerate() {
            let shows = |cell: &Shown, text: &str| match cell {
                Shown::Text(t) | Shown::Number { text: t, .. } => same(t, text) != Ok(false),
                Shown::Bool(b) => same(bool_text(*b), text) != Ok(false),
                Shown::Blank => false,
            };
            if read(text, column, shows) {
                say(if lone { "value".into() } else { format!("values/{k}") }, text);
            }
        }
        let Some((first, second, _)) = &mut want.custom else {
            continue;
        };
        for (place, one) in [("value", Some(first)), ("value2", second.as_mut())] {
            let Some((one, op)) = one.and_then(|c| of_text(c.op).map(|op| (c, op))) else {
                continue;
            };
            let shows = |cell: &Shown, text: &str| {
                let value = text.to_owned();
                Condition { op, value }.passes(cell, letters) != Ok(false)
            };
            if read(&mut one.value, column, shows) {
                say(place.to_owned(), &one.value);
            }
        }
    }
    out
}

/// Adds to `told`, where the criteria `judged` keep no row, those that keep none alone.
pub(super) fn unmatched(
    told: &mut Filters,
    (wanted, reading): (&[Wanted], &Reading),
    judged: &Judged,
    letters: Letters,
) {
    if judged.kept.is_empty() || judged.kept.contains(&true) || wanted.is_empty() {
        return;
    }
    for (i, ((want, column), (_, criterion))) in wanted.iter().zip(&reading.columns).zip(&judged.columns).enumerate() {
        if column.cells.iter().any(|c| criterion.passes(c, letters) != Ok(false)) {
            continue;
        }
        let mut sample = Sample::default();
        for cell in column.cells.iter().filter(|c| !c.is_blank()) {
            match cell {
                Shown::Text(t) | Shown::Number { text: t, .. } => sample.add(t),
                Shown::Bool(b) => sample.add(bool_text(*b)),
                Shown::Blank => {}
            }
        }
        let has = (sample != Sample::default()).then_some(Has::Texts(sample));
        told.unmatched.push(Unmatched {
            at: format!("/filter/{i}"),
            column: want.header.clone(),
            op: want.op.to_owned(),
            kind: "shown".to_owned(),
            has,
        });
    }
    if told.unmatched.is_empty() {
        told.together = Some(NONE_MEETS_ALL);
    }
}
