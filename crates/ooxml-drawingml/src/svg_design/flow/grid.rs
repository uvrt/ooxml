//! Owns: the columns and rows of a grid: how wide and tall they are, which cell stands in which
//! (they fill it row by row), and how a cell stands in its own.
//!
//! Must not: size what is in a cell (`solve` does).

use super::solve::{shared, Cell, Group, Sharing};
use super::style::{Size, Track};

impl Group {
    /// How wide the columns `stated` are together, each as wide as its cells are at their widest
    /// (`most`), or narrowest.
    pub(super) fn columns_wide(&self, columns: &[Track], most: bool) -> f64 {
        let wide = |c: &Cell| c.wide(most) + c.margins(false);
        let all = self.tracks(columns, 0.0);
        let parts = |t: &Track| if let Track::Parts(parts) = t { *parts } else { 0.0 };
        let one = |s: &Sharing| if most { s.base } else { s.floor };
        let cell = |n: usize| self.in_track(n, all.len()).map(wide).fold(0.0, f64::max);
        // (parts are as wide as makes the widest of them fit)
        let part = columns.iter().enumerate().filter(|(_, t)| parts(t) > 0.0);
        let part = part.map(|(n, t)| cell(n) / parts(t)).fold(0.0, f64::max);
        let sizes = all
            .iter()
            .enumerate()
            .map(|(n, s)| match columns.get(n).map_or(0.0, parts) {
                parts if parts > 0.0 && most => part * parts,
                _ => one(s),
            });
        sizes.sum::<f64>() + Self::gaps(self.placing.gaps.0, all.len())
    }

    /// Gives the columns their widths in `room`, and the cells theirs.
    pub(super) fn set_columns(&mut self, columns: &[Track], room: f64) {
        let gap = self.placing.gaps.0;
        let items = self.placing.items;
        let all = self.tracks(columns, room);
        let sizes = shared(&all, room - Self::gaps(gap, all.len()));
        let places = self.grid(sizes.len());
        for (cell, (_, column)) in self.placed_mut().zip(places) {
            let span = cell.child.span.min(sizes.len());
            let own: f64 = sizes.iter().skip(column).take(span).sum();
            cell.set_width(cell.width_in(own + Self::gaps(gap, span), items));
        }
    }

    /// How tall the rows are together, of a grid with `columns` columns.
    pub(super) fn rows_tall(&self, columns: usize, rows: &[Track]) -> f64 {
        let places = self.grid(columns.max(1));
        let rows = self.rows(rows, &places, 0.0);
        // (parts of a height nothing states are as tall as the tallest)
        let most = rows
            .iter()
            .filter(|r| r.shrink == 0.0 && r.base == 0.0)
            .map(|r| r.floor)
            .fold(0.0, f64::max);
        let sizes = rows
            .iter()
            .map(|r| if r.shrink == 0.0 && r.base == 0.0 { most } else { r.base });
        sizes.sum::<f64>() + Self::gaps(self.placing.gaps.1, rows.len())
    }

    /// Gives the rows their heights in `room`, which begins at `from`, and the cells theirs and
    /// their places.
    pub(super) fn set_rows(&mut self, (columns, rows): (&[Track], &[Track]), from: (f64, f64), room: (f64, f64)) {
        let align = self.placing.align;
        let gaps = self.placing.gaps;
        let columns = self.tracks(columns, room.0);
        let columns = shared(&columns, room.0 - Self::gaps(gaps.0, columns.len()));
        let places = self.grid(columns.len());
        let rows = self.rows(rows, &places, room.1);
        let rows = shared(&rows, room.1 - Self::gaps(gaps.1, rows.len()));
        let begins = |sizes: &[f64], n: usize, gap: f64| sizes.iter().take(n).map(|s| s + gap).sum::<f64>();
        let items = self.placing.items;
        for (cell, (row, column)) in self.placed_mut().zip(places) {
            let span = cell.child.span.min(columns.len());
            let wide = begins(&columns, column + span, gaps.0) - begins(&columns, column, gaps.0) - gaps.0;
            let tall = rows.get(row).copied().unwrap_or(0.0);
            let align = cell.child.align.unwrap_or(align);
            cell.fill_height(tall, align);
            let corner = (
                from.0 + begins(&columns, column, gaps.0),
                from.1 + begins(&rows, row, gaps.1),
            );
            cell.at = (
                cell.stand(false, (corner.0, wide), items),
                cell.stand(true, (corner.1, tall), align),
            );
        }
    }

    /// The row and column of each cell of a grid of `columns`.
    fn grid(&self, columns: usize) -> Vec<(usize, usize)> {
        let (mut row, mut next) = (0, 0);
        let place = |cell: &Cell| {
            let span = cell.child.span.min(columns);
            if next + span > columns {
                (row, next) = (row + 1, 0);
            }
            next += span;
            (row, next - span)
        };
        self.placed().map(place).collect()
    }

    /// The cells that lie in column `n` of `columns` alone.
    fn in_track(&self, n: usize, columns: usize) -> impl Iterator<Item = &Cell> {
        let places = self.grid(columns).into_iter();
        let own = self
            .placed()
            .zip(places)
            .filter(move |(c, (_, at))| *at == n && c.child.span == 1);
        own.map(|(cell, _)| cell)
    }

    /// How the columns `stated` share the width of a grid.
    fn tracks(&self, stated: &[Track], room: f64) -> Vec<Sharing> {
        let one = [Track::Size(Size::Auto)];
        let stated = if stated.is_empty() { &one } else { stated };
        let parts = stated.iter().any(|t| matches!(t, Track::Parts(_)));
        let sharing = |(n, track): (usize, &Track)| {
            let wide = |most: bool| {
                let all = self.in_track(n, stated.len()).map(|c| c.wide(most) + c.margins(false));
                all.fold(0.0, f64::max)
            };
            track.sharing(room, parts, wide)
        };
        stated.iter().enumerate().map(sharing).collect()
    }

    /// How the rows `stated` share the height of a grid whose cells are at `places`.
    fn rows(&self, stated: &[Track], places: &[(usize, usize)], room: f64) -> Vec<Sharing> {
        let count = places.last().map_or(0, |(row, _)| row + 1);
        let parts = stated.iter().any(|t| matches!(t, Track::Parts(_)));
        let auto = Track::Size(Size::Auto);
        let sharing = |n: usize| {
            let own = self.placed().zip(places).filter(|(_, (row, _))| *row == n);
            let tall = own.map(|(c, _)| c.tall() + c.margins(true)).fold(0.0, f64::max);
            let mut row = stated.get(n).unwrap_or(&auto).sharing(room, parts, |_| tall);
            // (a table in a row of a stated height is no lower than its text)
            let own = self.placed().zip(places).filter(|(_, (row, _))| *row == n);
            let least = own.filter_map(|(c, _)| Some(c.rows()? + c.margins(true)));
            if let Some(least) = least.reduce(f64::max).filter(|_| row.base > 0.0) {
                (row.base, row.floor) = (row.base.max(least), row.floor.max(least));
            }
            row
        };
        (0..count).map(sharing).collect()
    }
}

impl Track {
    /// Its part in the width (or height) of a grid with `room`, one of whose tracks has `parts`,
    /// `wide` what the cells in it take at their widest or narrowest.
    fn sharing(&self, room: f64, parts: bool, wide: impl Fn(bool) -> f64) -> Sharing {
        match self {
            Track::Parts(grow) => Sharing {
                base: 0.0,
                floor: wide(false),
                grow: *grow,
                shrink: 0.0,
            },
            Track::Size(size) => match size.of(room).filter(|s| *s > 0.0) {
                Some(stated) => Sharing {
                    base: stated,
                    floor: stated,
                    grow: 0.0,
                    shrink: 0.0,
                },
                None => Sharing {
                    base: wide(true),
                    floor: wide(false),
                    grow: if parts { 0.0 } else { 1.0 },
                    shrink: 1.0,
                },
            },
        }
    }
}
