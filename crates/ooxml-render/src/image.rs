//! Owns: what the painter reads of a picture -- its natural size in points from its pixels and stated
//! density (ooxml-common's `imagemeta.natural_size_pt`; the header is read by
//! `ooxml_drawingml::picture_header`) -- and an
//! `a:pattFill` preset's measured cell as rectangles (`pattern.cell_rectangles`).
//!
//! Must not: decode pixels, or guess a size for a format it does not read.

use ooxml_drawingml::picture_header::pixels_and_density;
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

/// A pattern cell's side, bits.
pub const PATTERN_CELL_BITS: u32 = 8;
/// A pattern cell's side, points.
pub const PATTERN_CELL_PT: f64 = 8.0;

/// A picture's size in points from its pixels and stated density, or `None` for a format
/// not read here (`ooxml_drawingml::picture_header`).
pub fn natural_size_pt(data: &[u8]) -> Option<(f64, f64)> {
    let (w, h, dx, dy) = pixels_and_density(data)?;
    if w == 0 || h == 0 {
        return None;
    }
    Some((f64::from(w) * 72.0 / dx, f64::from(h) * 72.0 / dy))
}

fn cells() -> &'static HashMap<String, [u8; 8]> {
    static CELLS: OnceLock<HashMap<String, [u8; 8]>> = OnceLock::new();
    CELLS.get_or_init(|| {
        include_str!("../data/patterns.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|line| {
                let (name, rows) = line.split_once('\t')?;
                let mut out = [0u8; 8];
                for (slot, row) in out.iter_mut().zip(rows.split(' ')) {
                    *slot = u8::from_str_radix(row, 16).ok()?;
                }
                Some((name.to_owned(), out))
            })
            .collect()
    })
}

/// `(x, y, width, height)` boxes, in bits, covering the preset's set bits -- runs along each
/// row merged down the rows -- in sorted order; `None` for an unknown preset.
pub fn cell_rectangles(preset: &str) -> Option<Vec<(u32, u32, u32, u32)>> {
    let rows = cells().get(preset)?;
    let mut out = Vec::new();
    // Open runs (start, length) and the row each opened on, in insertion order.
    let mut open: Vec<((u32, u32), u32)> = Vec::new();
    for (y, bits) in (0u32..).zip(rows.iter()) {
        let set = |x: u32| bits & (1u8 << (PATTERN_CELL_BITS - 1 - x)) != 0;
        let mut runs = BTreeSet::new();
        let mut x = 0;
        while x < PATTERN_CELL_BITS {
            if set(x) {
                let start = x;
                while x < PATTERN_CELL_BITS && set(x) {
                    x += 1;
                }
                runs.insert((start, x - start));
            } else {
                x += 1;
            }
        }
        open.retain(|(run, top)| {
            if runs.contains(run) {
                return true;
            }
            out.push((run.0, *top, run.1, y - top));
            false
        });
        for run in runs {
            if !open.iter().any(|(r, _)| *r == run) {
                open.push((run, y));
            }
        }
    }
    for (run, top) in open {
        out.push((run.0, top, run.1, PATTERN_CELL_BITS - top));
    }
    out.sort_unstable();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::cell_rectangles;

    #[test]
    fn cells_read_as_the_python_reads_them() {
        assert_eq!(cell_rectangles("horz"), Some(vec![(0, 0, 8, 1)]));
        assert_eq!(cell_rectangles("vert"), Some(vec![(0, 0, 1, 8)]));
        assert_eq!(cell_rectangles("nope"), None);
    }
}
