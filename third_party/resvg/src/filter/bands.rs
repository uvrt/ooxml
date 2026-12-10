// Copyright 2026 the ooxml authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A filter primitive's pixels worked on several threads at once (patched in for ooxml: see
//! third_party/PATCHES.md): an image split into bands of whole rows, or into strips of whole
//! columns, each worked by the same code as the whole image would be, so the pixels are the
//! same whatever the split.

use std::sync::OnceLock;

/// The threads a primitive is worked on, at most.
const MOST: usize = 4;

/// The pixels a band holds at least: a smaller image is worked on one thread.
const LEAST: usize = 1 << 15;

fn threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MOST)
    })
}

/// The bands `cells` pixels in `lines` lines are split into.
fn bands(cells: usize, lines: usize) -> usize {
    threads().min(cells / LEAST).min(lines).max(1)
}

/// `work` on `data`, rows `width` wide, split into bands of whole rows: each band with the
/// index of its first row.
pub(crate) fn rows<T: Send>(data: &mut [T], width: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    let height = data.len().checked_div(width).unwrap_or(0);
    let bands = bands(data.len(), height);
    if bands < 2 {
        work(0, data);
        return;
    }
    let per = height.div_ceil(bands);
    let work = &work;
    std::thread::scope(|scope| {
        let mut chunks = data.chunks_mut(per * width).enumerate();
        let first = chunks.next();
        for (band, chunk) in chunks {
            scope.spawn(move || work(band * per, chunk));
        }
        if let Some((_, chunk)) = first {
            work(0, chunk);
        }
    });
}

/// `work` on each pixel of `data`, split into bands.
pub(crate) fn pixels<T: Send>(data: &mut [T], work: impl Fn(&mut T) + Sync) {
    rows(data, 1, |_, band| band.iter_mut().for_each(&work));
}

/// `work` on `data`, rows `width` wide, split into strips of whole columns: each strip as its
/// rows' parts, top to bottom.
pub(crate) fn columns<T: Send>(
    data: &mut [T],
    width: usize,
    work: impl Fn(&mut [&mut [T]]) + Sync,
) {
    let height = data.len().checked_div(width).unwrap_or(0);
    let strips = bands(data.len(), width);
    let per = width.div_ceil(strips).max(1);
    let mut parts: Vec<Vec<&mut [T]>> = (0..strips).map(|_| Vec::with_capacity(height)).collect();
    for row in data.chunks_mut(width) {
        for (strip, part) in row.chunks_mut(per).enumerate() {
            parts[strip].push(part);
        }
    }
    let work = &work;
    std::thread::scope(|scope| {
        let mut parts = parts.iter_mut();
        let first = parts.next();
        for strip in parts {
            scope.spawn(move || work(strip));
        }
        if let Some(strip) = first {
            work(strip);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pixel is worked once, rows and columns in their places, whatever the image's
    /// size.
    #[test]
    fn every_pixel_is_worked_once_in_its_place() {
        for (width, height) in [(1, 1), (7, 3), (300, 200), (1000, 333), (2, 40000)] {
            let mut data = vec![0u64; width * height];
            rows(&mut data, width, |first, band| {
                for (i, p) in band.iter_mut().enumerate() {
                    *p += ((first + i / width) * width + i % width) as u64;
                }
            });
            assert!(data.iter().enumerate().all(|(i, &p)| p == i as u64));
            columns(&mut data, width, |strip| {
                let mut seen = 0;
                for part in strip.iter_mut() {
                    for p in part.iter_mut() {
                        *p += 1;
                        seen += 1;
                    }
                }
                assert_eq!(seen % height, 0);
            });
            assert!(data.iter().enumerate().all(|(i, &p)| p == i as u64 + 1));
            pixels(&mut data, |p| *p *= 2);
            assert!(
                data.iter()
                    .enumerate()
                    .all(|(i, &p)| p == 2 * (i as u64 + 1))
            );
        }
    }
}
