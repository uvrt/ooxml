//! Owns: the `snake` algorithm: children laid in a grid of equal cells, line after line
//! (`flowDir`) from a corner (`grDir`), each line the same way or turning back (`contDir`), a
//! short last line centred or not (`off`), the grid scaled to the frame and centred in it.
//!
//! Measured from PowerPoint 16.106's saves of the `default` layout (the repository's fixture,
//! T6d's edited decks and R3c-4b-2b's probe P1):
//! - the cells keep the size the constraints give the children, and the spacing is the
//!   node's `sp`; the line length is the one whose grid scales least, and the grid is scaled
//!   by a whole number of 1/4096 parts (as `lin` scales an overrun: 3 nodes 1476/4096, 2
//!   nodes 1950/4096), spacing with it;
//! - sibling transitions take no cell: they space the cells (`sp`) and get no box.
//!
//! Must not: measure text ([`super::fit`]); the font sizes are the rules' (a cell's text
//! that does not fit lowers its font, its box stays).

use super::super::points::PointKind;
use super::{Engine, Mm, SCALE_STEPS};

/// How a snake's grid runs, from its parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Snake {
    /// Lines are columns (`flowDir` `col`), not rows.
    pub columns: bool,
    /// Every other line turns back (`contDir` `revDir`).
    pub turns: bool,
    /// The grid starts at the right (`grDir` `tR`, `bR`).
    pub from_right: bool,
    /// The grid starts at the bottom (`grDir` `bL`, `bR`).
    pub from_bottom: bool,
    /// A short last line is centred (`off` `ctr`, the default).
    pub centred: bool,
}

/// A cell of the grid: `(across, down)`, in cells from the grid's top left corner.
pub(super) type Cell = (f64, f64);

impl Snake {
    /// The grid's shape for `n` cells of `cell` (w, h) spaced `space` in a `room` (w, h): the
    /// cells per line and the scale.
    pub(super) fn grid(self, n: usize, cell: (f64, f64), space: f64, room: (f64, f64)) -> (usize, f64) {
        let mut best = (n.max(1), 0.0);
        for per_line in 1..=n {
            let lines = n.div_ceil(per_line);
            let (across, down) = if self.columns {
                (lines, per_line)
            } else {
                (per_line, lines)
            };
            let extent = |count: usize, size: f64| count as f64 * size + count.saturating_sub(1) as f64 * space;
            let (w, h) = (extent(across, cell.0), extent(down, cell.1));
            let scale = (room.0 / w).min(room.1 / h).min(1.0);
            if scale > best.1 * (1.0 + 1e-12) {
                best = (per_line, scale);
            }
        }
        (best.0, (best.1 * SCALE_STEPS).floor() / SCALE_STEPS)
    }

    /// The cell of the `index`th of `n` cells, `per_line` to a line, and the grid's size in
    /// cells `(across, down)`.
    pub(super) fn cell(self, index: usize, n: usize, per_line: usize) -> (Cell, (usize, usize)) {
        let per_line = per_line.max(1);
        let lines = n.div_ceil(per_line);
        let (line, at) = (index / per_line, index % per_line);
        let in_line = if line + 1 == lines {
            n - line * per_line
        } else {
            per_line
        };
        let shift = if self.centred {
            (per_line - in_line) as f64 / 2.0
        } else {
            0.0
        };
        let mut along = at as f64 + shift;
        if self.turns && line % 2 == 1 {
            along = (per_line - 1) as f64 - along;
        }
        let (mut x, mut y, size) = if self.columns {
            (line as f64, along, (lines, per_line))
        } else {
            (along, line as f64, (per_line, lines))
        };
        if self.from_right {
            x = (size.0 - 1) as f64 - x;
        }
        if self.from_bottom {
            y = (size.1 - 1) as f64 - y;
        }
        ((x, y), size)
    }
}

impl<'d> Engine<'_, 'd, '_, '_> {
    fn snake_params(&self, node: usize) -> Snake {
        let corner = self.param(node, "grDir").unwrap_or("tL");
        Snake {
            columns: self.param(node, "flowDir") == Some("col"),
            turns: self.param(node, "contDir") == Some("revDir"),
            from_right: matches!(corner, "tR" | "bR"),
            from_bottom: matches!(corner, "bL" | "bR"),
            centred: self.param(node, "off").is_none_or(|o| o == "ctr"),
        }
    }

    pub(super) fn snake(&mut self, node: usize, frame: Mm) {
        let snake = self.snake_params(node);
        let cells: Vec<usize> = self
            .children(node)
            .to_vec()
            .into_iter()
            .filter(|&c| {
                let point = self.p.resolved.get(c).and_then(|r| self.data.point(r.point));
                !point.is_some_and(|p| matches!(p.kind, PointKind::SiblingTransition | PointKind::ParentTransition))
            })
            .collect();
        let sizes: Vec<(f64, f64)> = cells
            .iter()
            .map(|&c| self.size(c, (frame.w, frame.h), (false, false)))
            .collect();
        let cell = sizes
            .iter()
            .fold((0.0_f64, 0.0_f64), |(w, h), s| (w.max(s.0), h.max(s.1)));
        if cells.is_empty() || cell.0 <= 0.0 || cell.1 <= 0.0 {
            return;
        }
        let space = self.value_set(node, "sp").unwrap_or(0.0).max(0.0);
        let n = cells.len();
        let (per_line, scale) = snake.grid(n, cell, space, (frame.w, frame.h));
        let (cw, ch, sp) = (cell.0 * scale, cell.1 * scale, space * scale);
        for (index, (&c, &(w, h))) in cells.iter().zip(&sizes).enumerate() {
            let ((x, y), (across, down)) = snake.cell(index, n, per_line);
            let width = across as f64 * cw + across.saturating_sub(1) as f64 * sp;
            let height = down as f64 * ch + down.saturating_sub(1) as f64 * sp;
            let (w, h) = (w * scale, h * scale);
            self.lay(
                c,
                Mm {
                    x: frame.x + (frame.w - width) / 2.0 + x * (cw + sp) + (cw - w) / 2.0,
                    y: frame.y + (frame.h - height) / 2.0 + y * (ch + sp) + (ch - h) / 2.0,
                    w,
                    h,
                },
            );
        }
    }
}
