//! Owns: how the columns of a table share its width ([`share`]), each with the widths it could do with
//! ([`Column`]), and what the cells merged over several of them add to those ([`Over`]).
//!
//! Must not: know what the widths are made of, or write anything.

/// The step a width is told and written in, EMU: a tenth of a point.
pub(super) const TENTH: i64 = 1270;

/// The widths a column could do with, EMU, none less than the one after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Column {
    /// Every text of it on one line, its header's too.
    pub whole: i64,
    /// Every text below its header on one line, no word of the header cut.
    pub body: i64,
    /// Every line ends between two words.
    pub word: i64,
    /// Or after a dash inside one.
    pub least: i64,
}

impl Column {
    /// A column that is to stay `width` wide.
    pub fn held(width: i64) -> Column {
        Column {
            whole: width,
            body: width,
            word: width,
            least: width,
        }
    }
}

/// A cell merged over several columns: the least they have to be together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Over {
    pub columns: Vec<usize>,
    pub word: i64,
    pub least: i64,
}

/// The columns' widths, and by how much they are together wider than the room they had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shared {
    pub widths: Vec<i64>,
    pub past: i64,
}

/// The width of each of `columns`, which have `room` together; `rest`: the one that takes what is left.
///
/// Where every text fits on one line, each column is as wide as its own. Where they fit but for the headers,
/// those break, and what is over goes to them, the one that lacks least first. Else the widest columns are
/// made alike, no wider than their text and with no word cut; and only where that is not enough, words end
/// after a dash. What cannot be made to fit is as wide as its words.
pub(super) fn share(mut columns: Vec<Column>, over: &[Over], rest: Option<usize>, room: i64) -> Shared {
    over.iter().for_each(|cell| widen(&mut columns, cell, rest));
    let sum = |width: fn(&Column) -> i64| columns.iter().map(width).sum::<i64>();
    let mut widths: Vec<i64>;
    if sum(|c| c.whole) <= room {
        widths = columns.iter().map(|c| c.whole).collect();
        if let Some(rest) = rest.and_then(|rest| widths.get_mut(rest)) {
            *rest += room - sum(|c| c.whole);
        }
    } else if sum(|c| c.body) <= room {
        widths = columns.iter().map(|c| c.body).collect();
        let mut left = room - sum(|c| c.body);
        let mut lacks: Vec<(i64, usize)> = columns.iter().map(|c| c.whole - c.body).zip(0..).collect();
        lacks.sort_unstable();
        for (lack, at) in lacks {
            // (a header that does not get all it lacks gains nothing from a part)
            let (more, at) = match rest {
                Some(rest) if lack > left => (left, rest),
                _ => (lack.min(left), at),
            };
            left -= more;
            if let Some(width) = widths.get_mut(at) {
                *width += more;
            }
        }
    } else if sum(|c| c.word) <= room {
        widths = alike(&columns, (|c| c.word, |c| c.body), rest, room);
    } else if sum(|c| c.least) <= room {
        widths = alike(&columns, (|c| c.least, |c| c.word), rest, room);
    } else {
        widths = columns.iter().map(|c| c.least).collect();
    }
    let past = (widths.iter().sum::<i64>() - room).max(0);
    Shared { widths, past }
}

/// One of a column's widths.
type Width = fn(&Column) -> i64;

/// Every column as wide as one width allows, the largest for which all fit the `room`, but no less than its
/// `least` and no more than its `most`; the tenths this leaves go to `rest`, else to the first with less than
/// its most.
fn alike(columns: &[Column], (least, most): (Width, Width), rest: Option<usize>, room: i64) -> Vec<i64> {
    let at = |cap: i64| columns.iter().map(move |c| cap.max(least(c)).min(most(c)));
    let (mut fits, mut past) = (0, room.max(0) / TENTH + 1);
    while past - fits > 1 {
        let cap = fits + (past - fits) / 2;
        if at(cap * TENTH).sum::<i64>() <= room {
            fits = cap;
        } else {
            past = cap;
        }
    }
    let mut widths: Vec<i64> = at(fits * TENTH).collect();
    let left = room - widths.iter().sum::<i64>();
    let short = || widths.iter().zip(columns).position(|(width, c)| *width < most(c));
    if let Some(width) = rest.or_else(short).and_then(|at| widths.get_mut(at)) {
        *width += left;
    }
    widths
}

/// `columns` with room for the words of `cell`, merged over some of them. What they lack goes to those that
/// have more in their next width, then to `rest`, where it is one of them, else to the widest.
fn widen(columns: &mut [Column], cell: &Over, rest: Option<usize>) {
    let of = |at: &usize| columns.get(*at).copied().unwrap_or(Column::held(0));
    let widest = || cell.columns.iter().copied().rev().max_by_key(|at| of(at).whole);
    let Some(last) = rest.filter(|rest| cell.columns.contains(rest)).or_else(widest) else {
        return;
    };
    let mut raise = |width: fn(&mut Column) -> &mut i64, next: Width, need: i64| {
        let own = |c: &Column| *width(&mut c.clone());
        let has = cell
            .columns
            .iter()
            .filter_map(|at| columns.get(*at))
            .map(own)
            .sum::<i64>();
        let mut lacks = (need - has).max(0);
        for at in &cell.columns {
            if let Some(column) = columns.get_mut(*at) {
                let more = (next(column) - own(column)).clamp(0, lacks);
                *width(column) += more;
                lacks -= more;
            }
        }
        if let Some(column) = columns.get_mut(last) {
            *width(column) += lacks;
        }
    };
    raise(|c| &mut c.whole, |c| c.whole, cell.word);
    raise(|c| &mut c.body, |c| c.whole, cell.word);
    raise(|c| &mut c.word, |c| c.body, cell.word);
    raise(|c| &mut c.least, |c| c.word, cell.least);
}

#[cfg(test)]
mod tests {
    use super::*;

    const PT: i64 = 12_700;

    /// Columns of these widths, points: whole, body, word, least.
    fn columns(of: &[[i64; 4]]) -> Vec<Column> {
        let column = |[whole, body, word, least]: &[i64; 4]| Column {
            whole: whole * PT,
            body: body * PT,
            word: word * PT,
            least: least * PT,
        };
        of.iter().map(column).collect()
    }

    /// The widths in points of `of` in `room` points, and by how much they are past it.
    fn shared(of: &[[i64; 4]], over: &[(&[usize], i64)], rest: Option<usize>, room: i64) -> (Vec<f64>, i64) {
        let cell = |(columns, need): &(&[usize], i64)| Over {
            columns: columns.to_vec(),
            word: need * PT,
            least: need * PT,
        };
        let over: Vec<Over> = over.iter().map(cell).collect();
        let found = share(columns(of), &over, rest, room * PT);
        // the same again changes nothing
        let room = found.widths.iter().sum();
        let again = share(columns(of), &over, rest, room);
        assert_eq!((&again.widths, again.past), (&found.widths, 0));
        let points = |width: &i64| *width as f64 / PT as f64;
        (found.widths.iter().map(points).collect(), found.past / PT)
    }

    /// A name, a level, an owner with a long header, a term.
    const LIST: [[i64; 4]; 4] = [
        [247, 247, 62, 62],
        [57, 57, 57, 57],
        [119, 80, 80, 80],
        [81, 81, 60, 40],
    ];

    #[test]
    fn what_is_over_goes_to_the_rest_or_nowhere() {
        assert_eq!(shared(&LIST, &[], Some(0), 640), (vec![383.0, 57.0, 119.0, 81.0], 0));
        assert_eq!(shared(&LIST, &[], None, 640), (vec![247.0, 57.0, 119.0, 81.0], 0));
        assert_eq!(shared(&LIST, &[], Some(3), 640), (vec![247.0, 57.0, 119.0, 217.0], 0));
    }

    #[test]
    fn a_header_breaks_before_a_text_does() {
        assert_eq!(shared(&LIST, &[], None, 480), (vec![247.0, 57.0, 95.0, 81.0], 0));
        // a part of what it lacks is of no use to it: the column that takes the rest has it
        assert_eq!(shared(&LIST, &[], Some(0), 480), (vec![262.0, 57.0, 80.0, 81.0], 0));
    }

    #[test]
    fn then_the_widest_give_down_to_their_words_and_last_a_dash_does() {
        assert_eq!(shared(&LIST, &[], None, 440), (vec![222.0, 57.0, 80.0, 81.0], 0));
        let two = [[300, 300, 50, 50], [200, 200, 50, 50], [60, 60, 40, 40]];
        assert_eq!(shared(&two, &[], None, 360), (vec![150.0, 150.0, 60.0], 0));
        assert_eq!(shared(&two, &[], Some(2), 480), (vec![220.0, 200.0, 60.0], 0));
        assert_eq!(shared(&LIST, &[], None, 260), (vec![62.0, 57.0, 80.0, 61.0], 0));
        assert_eq!(shared(&LIST, &[], None, 250), (vec![62.0, 57.0, 80.0, 51.0], 0));
        // no word is cut: the table is wider than it was
        assert_eq!(shared(&LIST, &[], None, 200), (vec![62.0, 57.0, 80.0, 40.0], 39));
    }

    #[test]
    fn a_merged_cell_has_room_for_its_words() {
        let two = [[60, 60, 40, 40], [50, 50, 30, 30], [90, 90, 90, 90]];
        // together they have it already
        assert_eq!(shared(&two, &[(&[0, 1], 100)], None, 400), (vec![60.0, 50.0, 90.0], 0));
        assert_eq!(shared(&two, &[(&[0, 1], 130)], None, 400), (vec![80.0, 50.0, 90.0], 0));
        assert_eq!(
            shared(&two, &[(&[0, 1], 130)], Some(1), 220),
            (vec![60.0, 70.0, 90.0], 0)
        );
        // and keep it where the table is narrow
        assert_eq!(shared(&two, &[(&[0, 1], 100)], None, 190), (vec![60.0, 40.0, 90.0], 0));
        assert_eq!(shared(&two, &[(&[0, 1], 100)], None, 180), (vec![60.0, 40.0, 90.0], 10));
    }
}
