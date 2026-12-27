//! Owns: a chart's names measured once, a word at a time ([`Words`]), and how many lines they take
//! in a room and how wide: what is asked for many rooms of names that may be many or long.
//!
//! Must not: draw or cut a name (`layout::text` breaks the names drawn, in the same way).

use crate::layout::text::ChartFont;
use ooxml_base::pynum::py_max;
use ooxml_base::pystr::py_split;

/// A name's own lines, each its words' widths.
type Name = Vec<Vec<f64>>;

/// The widths of the words of `names`, points.
pub(super) struct Words {
    names: Vec<Name>,
    space: f64,
}

impl Words {
    pub fn of(font: &ChartFont, names: &[String]) -> Words {
        let line = |part: &str| -> Vec<f64> {
            let words: Vec<f64> = py_split(part).iter().map(|word| font.width(word)).collect();
            if words.is_empty() {
                vec![font.width(part)]
            } else {
                words
            }
        };
        let name = |name: &String| name.split('\n').filter(|part| !part.is_empty()).map(line).collect();
        Words {
            names: names.iter().map(name).collect(),
            space: font.width(" "),
        }
    }

    /// The widest word.
    pub fn widest(&self) -> f64 {
        let words = self.names.iter().flatten().flatten();
        words.copied().fold(0.0, py_max)
    }

    /// The widest name, each of its own lines whole.
    pub fn whole(&self) -> f64 {
        let line = |words: &Vec<f64>| words.iter().map(|w| w + self.space).sum::<f64>() - self.space;
        self.names.iter().flatten().map(line).fold(0.0, py_max)
    }

    /// Whether no name of each `skip`-th takes more than `most` lines of `room`.
    pub fn stand_in(&self, room: f64, most: usize, skip: usize) -> bool {
        self.names
            .iter()
            .step_by(skip)
            .all(|name| self.laid(name, room, most).is_some())
    }

    /// The most lines of `room` a name takes, none told past `most`.
    pub fn most_lines(&self, room: f64, most: usize) -> Option<usize> {
        let mut lines = self.names.iter().map(|name| Some(self.laid(name, room, most)?.0));
        lines.try_fold(1, |all, own| Some(all.max(own?)))
    }

    /// The widest line of the name at `index` in lines of `room`.
    pub fn line(&self, index: usize, room: f64) -> f64 {
        let laid = self.names.get(index).and_then(|name| self.laid(name, room, usize::MAX));
        laid.map_or(0.0, |(_, widest)| widest)
    }

    /// The lines of `room` a name takes and the widest, broken as `text::wrap_label` breaks it;
    /// `None` as soon as they are more than `most`.
    fn laid(&self, name: &Name, room: f64, most: usize) -> Option<(usize, f64)> {
        let (mut lines, mut widest) = (0, 0.0);
        for words in name {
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
