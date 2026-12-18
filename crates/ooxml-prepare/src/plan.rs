//! Owns: the tile grid planned before any pixel is read ([`Grid::plan`]): the halvings that
//! keep the tile count within `max_tiles`, and the tiles' spans along each side, evenly
//! spread so that every tile is at most `tile` pixels and the tiles cover the picture
//! exactly, neighbours sharing `overlap` pixels.
//!
//! Must not: read pixels.

/// The most halvings a grid takes (a side of 2^32 pixels halved to one pixel).
const MOST_HALVINGS: u8 = 32;

/// A run of pixels along one side: its first pixel and its length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The first pixel.
    pub start: u32,
    /// The pixels in it.
    pub len: u32,
}

impl Span {
    /// The pixel after its last.
    #[must_use]
    pub fn end(&self) -> u32 {
        self.start + self.len
    }
}

/// A box of pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// Its left column.
    pub x: u32,
    /// Its top row.
    pub y: u32,
    /// Its pixels across.
    pub width: u32,
    /// Its pixels down.
    pub height: u32,
}

/// A picture's tiles: made at `1 / 2^halvings` of its size, `columns` across and `rows` down
/// (spans of the halved picture).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    /// The halvings the tiles are made at (0: source resolution).
    pub halvings: u8,
    /// The source's size.
    pub source: (u32, u32),
    /// The halved picture's size: each side `ceil(side / 2^halvings)`.
    pub scaled: (u32, u32),
    /// The tiles' columns, left to right.
    pub columns: Vec<Span>,
    /// The tiles' rows, top to bottom.
    pub rows: Vec<Span>,
}

impl Grid {
    /// The grid of a `width` x `height` picture in tiles of at most `tile` pixels a side,
    /// neighbours sharing `overlap` pixels, at the fewest halvings that keep the count at most
    /// `max_tiles`. `None` where the arguments cannot make one (a zero side or tile, `overlap`
    /// not below `tile`, no tiles allowed).
    #[must_use]
    pub fn plan(width: u32, height: u32, tile: u32, overlap: u32, max_tiles: u32) -> Option<Grid> {
        if width == 0 || height == 0 || tile == 0 || overlap >= tile || max_tiles == 0 {
            return None;
        }
        (0..=MOST_HALVINGS).find_map(|halvings| {
            let side = |v: u32| u32::try_from(u64::from(v).div_ceil(1 << halvings)).ok();
            let scaled = (side(width)?, side(height)?);
            let (across, down) = (count(scaled.0, tile, overlap), count(scaled.1, tile, overlap));
            (u64::from(across) * u64::from(down) <= u64::from(max_tiles)).then(|| Grid {
                halvings,
                source: (width, height),
                scaled,
                columns: spans(scaled.0, across, overlap),
                rows: spans(scaled.1, down, overlap),
            })
        })
    }

    /// How many tiles it has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.columns.len() * self.rows.len()
    }

    /// Whether it has no tiles (never, for a planned grid).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The tile at `row`, `column` in the halved picture's pixels.
    #[must_use]
    pub fn scaled_region(&self, row: usize, column: usize) -> Option<Region> {
        let (x, y) = (self.columns.get(column)?, self.rows.get(row)?);
        Some(Region {
            x: x.start,
            y: y.start,
            width: x.len,
            height: y.len,
        })
    }

    /// The tile at `row`, `column` in the source's pixels: the source pixels its halved
    /// pixels average.
    #[must_use]
    pub fn source_region(&self, row: usize, column: usize) -> Option<Region> {
        let scaled = self.scaled_region(row, column)?;
        let up = |v: u32, most: u32| u32::try_from((u64::from(v) << self.halvings).min(u64::from(most))).ok();
        let (x, y) = (up(scaled.x, self.source.0)?, up(scaled.y, self.source.1)?);
        Some(Region {
            x,
            y,
            width: up(scaled.x + scaled.width, self.source.0)? - x,
            height: up(scaled.y + scaled.height, self.source.1)? - y,
        })
    }
}

/// The tiles along a side of `len` pixels: one where it fits, else enough that each, less the
/// overlap, takes at most `tile - overlap` new pixels.
fn count(len: u32, tile: u32, overlap: u32) -> u32 {
    if len <= tile {
        1
    } else {
        (len - overlap).div_ceil(tile - overlap)
    }
}

/// `n` spans over `len` pixels, evenly spread: span `i` from `floor(i (len - overlap) / n)` to
/// `floor((i + 1) (len - overlap) / n) + overlap`.
fn spans(len: u32, n: u32, overlap: u32) -> Vec<Span> {
    if n <= 1 {
        return vec![Span { start: 0, len }];
    }
    let inner = u64::from(len - overlap);
    let at = |i: u32| u32::try_from(inner * u64::from(i) / u64::from(n)).unwrap_or(len);
    (0..n)
        .map(|i| Span {
            start: at(i),
            len: at(i + 1) + overlap - at(i),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every planned grid covers its picture exactly: spans start at 0, end at the side,
    /// neighbours share `overlap` or more (never a gap), each within `tile`; the count within
    /// `max_tiles`, at the fewest halvings that are.
    #[test]
    fn grids_cover_exactly() {
        for (w, h) in [
            (1, 1),
            (1536, 1536),
            (1537, 9),
            (10_000, 10_000),
            (12_000, 8_000),
            (65_535, 3),
        ] {
            for (tile, overlap) in [(1536, 0), (1536, 64), (512, 511), (7, 3)] {
                for max_tiles in [1, 4, 64, 1000] {
                    let grid = Grid::plan(w, h, tile, overlap, max_tiles).unwrap();
                    assert!(grid.len() <= max_tiles as usize);
                    if grid.halvings > 0 {
                        let finer = Grid::plan(
                            w.div_ceil(1 << (grid.halvings - 1)),
                            h.div_ceil(1 << (grid.halvings - 1)),
                            tile,
                            overlap,
                            u32::MAX,
                        )
                        .unwrap();
                        assert!(finer.len() > max_tiles as usize, "{w}x{h} {tile}/{overlap} {max_tiles}");
                    }
                    for (spans, side) in [(&grid.columns, grid.scaled.0), (&grid.rows, grid.scaled.1)] {
                        assert_eq!(spans[0].start, 0);
                        assert_eq!(spans.last().unwrap().end(), side);
                        for pair in spans.windows(2) {
                            assert!(pair[1].start <= pair[0].end() && pair[1].start > pair[0].start);
                        }
                        assert!(spans.iter().all(|s| s.len <= tile && s.len > 0));
                    }
                    let last = grid.source_region(grid.rows.len() - 1, grid.columns.len() - 1).unwrap();
                    assert_eq!((last.x + last.width, last.y + last.height), (w, h));
                }
            }
        }
    }

    /// A 10,000-pixel side in 1,536-pixel tiles with no overlap: seven even tiles.
    #[test]
    fn tiles_are_even() {
        let grid = Grid::plan(10_000, 1_000, 1536, 0, 64).unwrap();
        let lens: Vec<u32> = grid.columns.iter().map(|s| s.len).collect();
        assert_eq!(lens, [1428, 1429, 1428, 1429, 1428, 1429, 1429]);
        assert_eq!(grid.rows, [Span { start: 0, len: 1000 }]);
        // 100 tiles at full size are over 64: halved once, 5 x 5
        let grid = Grid::plan(15_000, 15_000, 1536, 0, 64).unwrap();
        assert_eq!((grid.halvings, grid.columns.len(), grid.rows.len()), (1, 5, 5));
    }

    #[test]
    fn impossible_grids_are_none() {
        assert!(Grid::plan(0, 5, 10, 0, 4).is_none());
        assert!(Grid::plan(5, 5, 10, 10, 4).is_none());
        assert!(Grid::plan(5, 5, 0, 0, 4).is_none());
        assert!(Grid::plan(5, 5, 10, 0, 0).is_none());
    }
}
