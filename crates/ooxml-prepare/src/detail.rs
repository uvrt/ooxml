//! Owns: the detail measure, computed on rows as they pass ([`Detail`]): over a picture's
//! 8 x 8 blocks (the last row and column of blocks over the pixels there are), a block is
//! busy where its luma, shown over white, ranges over [`BUSY_RANGE`] levels or more; a tile's
//! detail is the share of busy blocks among the blocks it touches ([`DetailMap::share`]).
//!
//! Must not: hold pixels (one byte a block, and two bytes a block column for the current band
//! of rows).

use crate::plan::Region;
use ooxml_raster::reduce::Row;

/// The block side.
const BLOCK: usize = 8;

/// The luma range at which a block is busy.
pub const BUSY_RANGE: u8 = 16;

/// A premultiplied pixel's luma shown over white (BT.601 weights, integer).
#[must_use]
#[inline]
pub fn luma_over_white([r, g, b, a]: [u8; 4]) -> u8 {
    let over = |c: u8| u32::from(c) + 255 - u32::from(a.max(c));
    let luma = (299 * over(r) + 587 * over(g) + 114 * over(b) + 500) / 1000;
    u8::try_from(luma).unwrap_or(u8::MAX)
}

/// Blocks' luma ranges summed as rows of premultiplied pixels arrive.
#[derive(Debug)]
pub(crate) struct Detail {
    width: usize,
    least: Vec<u8>,
    most: Vec<u8>,
    rows: usize,
    busy: Vec<bool>,
}

impl Detail {
    pub(crate) fn new(width: u32) -> Detail {
        let blocks = (width as usize).div_ceil(BLOCK);
        Detail {
            width: width as usize,
            least: vec![u8::MAX; blocks],
            most: vec![0; blocks],
            rows: 0,
            busy: Vec::new(),
        }
    }

    /// `row` as `times` equal rows (its pixels read at most three times, whatever `times` is).
    pub(crate) fn rows(&mut self, row: Row<'_>, mut times: usize) {
        while times > 0 {
            let whole = if self.rows == 0 { times / BLOCK } else { 0 };
            let taken = times.min(BLOCK - self.rows);
            self.ranges(row);
            self.rows += taken;
            times -= taken * whole.max(1);
            if self.rows == BLOCK {
                self.band();
                // the whole bands after it are equal
                let last = self.busy.len() - self.least.len();
                for _ in 1..whole {
                    self.busy.extend_from_within(last..last + self.least.len());
                }
            }
        }
    }

    /// Each block's range widened by `row`'s pixels in it.
    fn ranges(&mut self, row: Row<'_>) {
        let blocks = self.least.iter_mut().zip(self.most.iter_mut());
        let widen = |(least, most): (&mut u8, &mut u8), luma: u8| {
            *least = (*least).min(luma);
            *most = (*most).max(luma);
        };
        match row {
            Row::Pixels(pixels) => {
                let pixels = pixels.get(..self.width).unwrap_or(pixels);
                for ((least, most), pixels) in blocks.zip(pixels.chunks(BLOCK)) {
                    for pixel in pixels {
                        widen((least, most), luma_over_white(*pixel));
                    }
                }
            }
            Row::Bits { packed, colours } => {
                let [zero, one] = colours.map(luma_over_white);
                for (i, (least, most)) in blocks.enumerate() {
                    let there = !(0xFFu32 >> (self.width - i * BLOCK).min(BLOCK)) as u8;
                    let bits = packed.get(i).copied().unwrap_or(0) & there;
                    if bits != 0 {
                        widen((least, most), one);
                    }
                    if bits != there {
                        widen((least, most), zero);
                    }
                }
            }
        }
    }

    fn band(&mut self) {
        if self.rows == 0 {
            return;
        }
        for (least, most) in self.least.iter_mut().zip(&mut self.most) {
            self.busy.push(most.saturating_sub(*least) >= BUSY_RANGE);
            (*least, *most) = (u8::MAX, 0);
        }
        self.rows = 0;
    }

    pub(crate) fn finish(mut self) -> DetailMap {
        self.band();
        DetailMap {
            across: self.least.len(),
            busy: self.busy,
        }
    }
}

/// Which of a picture's blocks are busy.
#[derive(Debug, Clone)]
pub(crate) struct DetailMap {
    across: usize,
    busy: Vec<bool>,
}

impl DetailMap {
    /// The share of busy blocks among those `region` touches (0 where it touches none).
    pub(crate) fn share(&self, region: Region) -> f64 {
        if region.width == 0 || region.height == 0 || self.across == 0 {
            return 0.0;
        }
        let blocks = |start: u32, len: u32| (start as usize / BLOCK)..=((start + len - 1) as usize / BLOCK);
        let (mut busy, mut all) = (0u32, 0u32);
        for by in blocks(region.y, region.height) {
            for bx in blocks(region.x, region.width) {
                if bx < self.across {
                    if let Some(flag) = self.busy.get(by * self.across + bx) {
                        all += 1;
                        busy += u32::from(*flag);
                    }
                }
            }
        }
        if all == 0 {
            0.0
        } else {
            f64::from(busy) / f64::from(all)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> DetailMap {
        let mut detail = Detail::new(width);
        for y in 0..height {
            let row: Vec<_> = (0..width).map(|x| pixel(x, y)).collect();
            detail.rows(Row::Pixels(&row), 1);
        }
        detail.finish()
    }

    /// Runs of equal rows and rows of bits mark the blocks that single rows of pixels do.
    #[test]
    fn runs_and_bits_are_the_single_rows() {
        let colours = [[250, 250, 250, 255], [10, 0, 60, 255]];
        for width in [1usize, 8, 13, 41] {
            let (mut single, mut runs, mut bits) = (
                Detail::new(width as u32),
                Detail::new(width as u32),
                Detail::new(width as u32),
            );
            for (i, times) in [3usize, 1, 30, 4, 9, 8, 16, 2].into_iter().enumerate() {
                // the bits past the width are set: they are no pixels
                let packed: Vec<u8> = (0..width.div_ceil(8))
                    .map(|b| if i % 3 == 0 { 0xFF } else { (b * 89 + i * 37) as u8 })
                    .collect();
                let row: Vec<_> = (0..width)
                    .map(|x| colours[usize::from(packed[x / 8] >> (7 - x % 8) & 1)])
                    .collect();
                (0..times).for_each(|_| single.rows(Row::Pixels(&row), 1));
                runs.rows(Row::Pixels(&row), times);
                let packed = &packed;
                bits.rows(Row::Bits { packed, colours }, times);
            }
            let want = single.finish().busy;
            assert_eq!(runs.finish().busy, want, "{width}");
            assert_eq!(bits.finish().busy, want, "{width}");
        }
    }

    /// Reference values: flat is 0, a 1-pixel checker is 1, left half checker is 1/2, a
    /// step of 15 levels is below the range and one of 16 at it; transparent is white.
    #[test]
    fn detail_reference_values() {
        let all = Region {
            x: 0,
            y: 0,
            width: 32,
            height: 16,
        };
        assert_eq!(map(32, 16, |_, _| [90, 90, 90, 255]).share(all), 0.0);
        let checker = |x: u32, y: u32| {
            if (x + y).is_multiple_of(2) {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        };
        assert_eq!(map(32, 16, checker).share(all), 1.0);
        assert_eq!(
            map(32, 16, |x, y| if x < 16 { checker(x, y) } else { [9, 9, 9, 255] }).share(all),
            0.5
        );
        let step = |levels: u8| {
            move |x: u32, _| {
                let v = if x % 8 < 4 { 100 } else { 100 + levels };
                [v, v, v, 255]
            }
        };
        assert_eq!(map(32, 16, step(15)).share(all), 0.0);
        assert_eq!(map(32, 16, step(16)).share(all), 1.0);
        assert_eq!(
            map(16, 8, |x, _| if x < 8 { [0, 0, 0, 0] } else { [255, 255, 255, 255] }).share(all),
            0.0
        );
        // a region touching one busy block of four: 1/4; odd edges count the blocks there are
        let one = map(
            16,
            16,
            |x, y| if x < 8 && y < 8 { checker(x, y) } else { [0, 0, 0, 255] },
        );
        assert_eq!(
            one.share(Region {
                x: 3,
                y: 3,
                width: 10,
                height: 10
            }),
            0.25
        );
        assert_eq!(
            map(13, 5, checker).share(Region {
                x: 0,
                y: 0,
                width: 13,
                height: 5
            }),
            1.0
        );
    }
}
