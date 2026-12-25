//! Owns: the tiles made from a second read of the part ([`Tiles`]; for a progressive JPEG, a
//! read a pass): rows (at source size, or
//! box means at the grid's halvings) handed to one PNG or JPEG stream writer per tile of each band of
//! tiles the row falls in (two where bands overlap), a band's tiles yielded as soon as its
//! last row is written.
//!
//! Must not: hold more than the rows, the writers' state and the encoded tiles of the bands
//! open; make a tile the record lists as skipped.

use crate::plan::Grid;
use crate::rows::{demultiplied, Encoding, Out, Source};
use crate::{Image, PrepareError, Reopen, Tile};
use ooxml_raster::reduce::Blocks;
use std::collections::VecDeque;

/// The tiles of one grid row being written: a writer for each tile made.
struct Band {
    row: usize,
    outs: Vec<Option<Out>>,
}

/// The tiles of a prepared picture, made as the rows reach them.
pub struct Tiles<P: Reopen> {
    source: Option<Source<P>>,
    grid: Grid,
    skip: Vec<bool>,
    detail: Vec<f64>,
    encoding: Encoding,
    scaler: Option<Blocks>,
    /// The next halved row.
    y: u32,
    /// The next band to open.
    next_band: usize,
    open: Vec<Band>,
    ready: VecDeque<Tile>,
    row: Vec<u8>,
    /// The halved rows to write, straight RGBA, each with how many equal ones follow each other.
    lines: VecDeque<(Vec<u8>, usize)>,
    done: bool,
}

impl<P: Reopen> std::fmt::Debug for Tiles<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tiles")
            .field("grid", &self.grid)
            .field("y", &self.y)
            .finish_non_exhaustive()
    }
}

/// `rgba` premultiplied, made straight.
fn straight(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>().0.iter().flat_map(|p| demultiplied(*p)).collect()
}

impl<P: Reopen> Tiles<P> {
    pub(crate) fn none() -> Tiles<P> {
        Tiles {
            source: None,
            grid: Grid {
                halvings: 0,
                source: (0, 0),
                scaled: (0, 0),
                columns: Vec::new(),
                rows: Vec::new(),
            },
            skip: Vec::new(),
            detail: Vec::new(),
            encoding: Encoding::Png { alpha: false },
            scaler: None,
            y: 0,
            next_band: 0,
            open: Vec::new(),
            ready: VecDeque::new(),
            row: Vec::new(),
            lines: VecDeque::new(),
            done: true,
        }
    }

    pub(crate) fn new(
        source: Source<P>,
        grid: Grid,
        skip: Vec<bool>,
        detail: Vec<f64>,
        encoding: Encoding,
    ) -> Result<Tiles<P>, PrepareError> {
        if (source.width, source.height) != grid.source {
            return Err(PrepareError::Refused(format!(
                "the reader gives a {} x {} picture, not the {} x {} one prepared: pass a fresh reader of the same part",
                source.width, source.height, grid.source.0, grid.source.1
            )));
        }
        let scaler = (grid.halvings > 0).then(|| Blocks::new(source.width as usize, 1 << grid.halvings));
        Ok(Tiles {
            source: Some(source),
            grid,
            skip,
            detail,
            encoding,
            scaler,
            done: false,
            ..Tiles::none()
        })
    }

    /// One halved row, straight RGBA, written to every open band's tiles.
    fn feed(&mut self, line: &[u8]) -> Result<(), PrepareError> {
        let columns = self.grid.columns.len();
        while let Some(span) = self.grid.rows.get(self.next_band).filter(|s| s.start == self.y) {
            let height = span.len;
            let mut outs = Vec::with_capacity(columns);
            for (c, column) in self.grid.columns.iter().enumerate() {
                let skipped = self.skip.get(self.next_band * columns + c).copied().unwrap_or(false);
                outs.push(if skipped {
                    None
                } else {
                    Some(Out::new(column.len, height, self.encoding)?)
                });
            }
            self.open.push(Band {
                row: self.next_band,
                outs,
            });
            self.next_band += 1;
        }
        for band in &mut self.open {
            for (out, column) in band.outs.iter_mut().zip(&self.grid.columns) {
                let (from, to) = (column.start as usize * 4, column.end() as usize * 4);
                if let (Some(out), Some(pixels)) = (out, line.get(from..to)) {
                    out.straight(pixels)?;
                }
            }
        }
        self.y += 1;
        let (finished, open): (Vec<Band>, Vec<Band>) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|b| self.grid.rows.get(b.row).is_some_and(|s| s.end() == self.y));
        self.open = open;
        for band in finished {
            for (c, out) in band.outs.into_iter().enumerate() {
                let Some(out) = out else { continue };
                let (Some(region), Some(scaled)) = (
                    self.grid.source_region(band.row, c),
                    self.grid.scaled_region(band.row, c),
                ) else {
                    continue;
                };
                self.ready.push_back(Tile {
                    image: Image {
                        format: out.format(),
                        data: out.finish()?,
                        pixels: (scaled.width, scaled.height),
                        region,
                        scale: 1.0 / f64::from(1u32 << self.grid.halvings.min(31)),
                    },
                    detail: self.detail.get(band.row * columns + c).copied().unwrap_or(0.0),
                    row: u32::try_from(band.row).unwrap_or(u32::MAX),
                    col: u32::try_from(c).unwrap_or(u32::MAX),
                });
            }
        }
        Ok(())
    }

    /// Reads rows until a band is finished or the picture ends.
    fn pump(&mut self) -> Result<(), PrepareError> {
        while self.ready.is_empty() && !self.done {
            // one row at a time: a long run may end several bands
            if let Some((line, times)) = self.lines.pop_front() {
                self.feed(&line)?;
                if times > 1 {
                    self.lines.push_front((line, times - 1));
                }
                continue;
            }
            let run = match self.source.as_mut() {
                Some(source) => source.run()?.map(|times| (source, times)),
                None => None,
            };
            let lines = &mut self.lines;
            let more = run.is_some();
            match (&mut self.scaler, run) {
                (None, Some((source, times))) => {
                    let mut line = Vec::new();
                    source.straight(&mut line);
                    lines.push_back((line, times));
                }
                (Some(blocks), Some((source, times))) => {
                    blocks.rows(source.row(&mut self.row), times, |line, times| {
                        lines.push_back((straight(line), times));
                        Ok::<(), PrepareError>(())
                    })?;
                }
                (Some(blocks), None) => lines.extend(blocks.flush().map(|line| (straight(line), 1))),
                (None, None) => {}
            }
            if !more && self.lines.is_empty() {
                self.done = true;
                if self.y < self.grid.scaled.1 {
                    return Err(PrepareError::Decode {
                        format: "picture",
                        message: format!("it ends after {} of its {} rows", self.y, self.grid.scaled.1),
                    });
                }
            }
        }
        Ok(())
    }
}

impl<P: Reopen> Iterator for Tiles<P> {
    type Item = Result<Tile, PrepareError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Err(error) = self.pump() {
            self.done = true;
            self.ready.clear();
            return Some(Err(error));
        }
        self.ready.pop_front().map(Ok)
    }
}
