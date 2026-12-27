//! Owns: a chart's names measured once, a word at a time ([`Words`]), and how many lines they take
//! in a room and how wide: what is asked for many rooms of names that may be many or long.
//!
//! Must not: draw or cut a name (`layout::text` breaks the names drawn, in the same way).

use crate::layout::text::ChartFont;
use ooxml_base::pynum::py_max;
use ooxml_base::pystr::py_space;

/// The widths of the words of `names`, points: the words of all lines on end, where each line ends
/// among them, and where each name's lines end among those.
pub(super) struct Words {
    widths: Vec<f64>,
    lines: Vec<usize>,
    names: Vec<usize>,
    space: f64,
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
                let before = widths.len();
                let words = part.split(py_space).filter(|word| !word.is_empty());
                widths.extend(words.map(|word| ruler.width(word)));
                if widths.len() == before {
                    widths.push(ruler.width(part));
                }
                lines.push(widths.len());
            }
            ends.push(lines.len());
        }
        Words {
            widths,
            lines,
            names: ends,
            space: ruler.width(" "),
        }
    }

    /// The words' widths of each line of name `index`.
    fn name(&self, index: usize) -> impl Iterator<Item = &[f64]> {
        let lines = stretch(&self.names, index);
        lines.map(|line| self.widths.get(stretch(&self.lines, line)).unwrap_or_default())
    }

    /// The widest word.
    pub fn widest(&self) -> f64 {
        self.widths.iter().copied().fold(0.0, py_max)
    }

    /// The widest name, each of its own lines whole.
    pub fn whole(&self) -> f64 {
        let line = |words: &[f64]| words.iter().map(|w| w + self.space).sum::<f64>() - self.space;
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

    /// The lines of `room` a name takes and the widest, broken as `text::wrap_label` breaks it;
    /// `None` as soon as they are more than `most`.
    fn laid(&self, index: usize, room: f64, most: usize) -> Option<(usize, f64)> {
        let (mut lines, mut widest) = (0, 0.0);
        for words in self.name(index) {
            let mut line: Option<f64> = None;
            for word in words {
                line = Some(match line {
                    Some(line) if line + self.space + word <= room => line + self.space + word,
                    before => {
                        widest = py_max(widest, before.unwrap_or(0.0));
                        lines += 1;
                        if lines > most {
                            return None;
                        }
                        *word
                    }
                });
            }
            widest = py_max(widest, line.unwrap_or(0.0));
        }
        Some((lines, widest))
    }
}
