//! Owns: a chart's names measured once, a word at a time ([`Words`]), and how many lines they take
//! in a room and how wide: what is asked for many rooms of names that may be many or long.
//!
//! Must not: draw or cut a name, or say where a line may end ([`crate::layout::lines`] does).

use crate::layout::lines::pieces;
use crate::layout::text::ChartFont;
use ooxml_base::pynum::py_max;

/// The widths of the words of `names` and of the spaces after each, points: the words of all lines
/// on end, where each line ends among them, and where each name's lines end among those.
pub(super) struct Words {
    widths: Vec<(f64, f64)>,
    lines: Vec<usize>,
    names: Vec<usize>,
}

/// The stretch of `ends` number `index` is.
fn stretch(ends: &[usize], index: usize) -> std::ops::Range<usize> {
    let from = index.checked_sub(1).and_then(|before| ends.get(before));
    from.copied().unwrap_or(0)..ends.get(index).copied().unwrap_or(0)
}

impl Words {
    pub fn of(font: &ChartFont, names: &[String]) -> Words {
        let ruler = font.ruler();
        let (mut widths, mut lines) = (Vec::new(), Vec::new());
        let mut ends = Vec::with_capacity(names.len());
        for name in names {
            for part in name.split('\n').filter(|part| !part.is_empty()) {
                let words = pieces(part, false);
                widths.extend(words.map(|piece| (ruler.width(piece.word), ruler.width(piece.gap))));
                lines.push(widths.len());
            }
            // (the spaces that end a name count in its last line)
            if let Some((word, gap)) = widths.last_mut() {
                (*word, *gap) = (*word + *gap, 0.0);
            }
            ends.push(lines.len());
        }
        Words {
            widths,
            lines,
            names: ends,
        }
    }

    /// The words' widths of each line of name `index`.
    fn name(&self, index: usize) -> impl Iterator<Item = &[(f64, f64)]> {
        let lines = stretch(&self.names, index);
        lines.map(|line| self.widths.get(stretch(&self.lines, line)).unwrap_or_default())
    }

    /// The widest word.
    pub fn widest(&self) -> f64 {
        self.widths.iter().map(|(word, _)| *word).fold(0.0, py_max)
    }

    /// The widest name, each of its own lines whole.
    pub fn whole(&self) -> f64 {
        let line = |words: &[(f64, f64)]| {
            let last = words.last().map_or(0.0, |(_, gap)| *gap);
            words.iter().map(|(word, gap)| word + gap).sum::<f64>() - last
        };
        (0..self.names.len())
            .flat_map(|index| self.name(index))
            .map(line)
            .fold(0.0, py_max)
    }

    /// Whether no name of each `skip`-th takes more than `most` lines of `room`.
    pub fn stand_in(&self, room: f64, most: usize, skip: usize) -> bool {
        (0..self.names.len())
            .step_by(skip)
            .all(|index| self.laid(index, room, most).is_some())
    }

    /// The most lines of `room` a name takes, none told past `most`.
    pub fn most_lines(&self, room: f64, most: usize) -> Option<usize> {
        let mut lines = (0..self.names.len()).map(|index| Some(self.laid(index, room, most)?.0));
        lines.try_fold(1, |all, own| Some(all.max(own?)))
    }

    /// The widest line of the name at `index` in lines of `room`.
    pub fn line(&self, index: usize, room: f64) -> f64 {
        let laid = self.laid(index, room, usize::MAX);
        laid.map_or(0.0, |(_, widest)| widest)
    }

    /// The lines of `room` a name takes and the widest, broken as `lines::level_name` breaks it;
    /// `None` as soon as they are more than `most`.
    fn laid(&self, index: usize, room: f64, most: usize) -> Option<(usize, f64)> {
        let (mut lines, mut widest) = (0, 0.0);
        for words in self.name(index) {
            // a line's width, and the spaces after it
            let mut line: Option<(f64, f64)> = None;
            for (word, gap) in words {
                let longer = line.map(|(width, space)| width + space + word);
                let width = longer.filter(|longer| *longer <= room).unwrap_or_else(|| {
                    lines += 1;
                    *word
                });
                if lines > most {
                    return None;
                }
                widest = py_max(widest, width);
                line = Some((width, *gap));
            }
        }
        Some((lines, widest))
    }
}
