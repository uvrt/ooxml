//! Owns: a line's box as PowerPoint makes it, and where in it its letters stand
//! (`powerpoint/observations/text-baselines.json` and `windows/faces.json`, decisions
//! text-baselines-2026-12-29 and text-reaches-2026-12-30; `windows/cuts.json`,
//! text-reach-cuts-2027-01-01):
//! - each text has a box 1.2 times its size, shared above and below the baseline as its face's own
//!   cut, bold or italic, reaches up and down as Windows reads it ([`split`],
//!   [`DrawingMeasure::reach`]);
//! - a line reaches as far up as the text on it that reaches furthest, and as far down as the one
//!   that does so most, which may be another; it is as high as its largest text, both reaches made
//!   smaller together where they add up to more;
//! - what ends the line counts as a text of the last text's size, in its own face: the paragraph's
//!   end on its last line ([`Paragraph::end_properties`]; where the file states none it is the last
//!   run's), a line break on the line it ends. A bullet counts for nothing;
//! - line spacing ([`LineBox::baseline`]): the letters keep what is under them on a line made lower,
//!   but stand no higher than three quarters down it, where they stand on every line made higher;
//!   ones that stand higher than that in their own box stay as far above it, except that a line made
//!   higher keeps what is under them until they are three quarters down.
//!
//! A chart's text keeps the share its layout places it by ([`LineShare::Descender`]).
//!
//! Must not: break lines, or lay out Word's text (it has rules of its own: `metrics`).

use super::metrics::{faces, size_or};
use crate::drawable::{LineShare, Paragraph, RunProperties};
use crate::units::PX_PER_PT;
use ooxml_text::{DrawingMeasure, Faces, Style, Wrapped};

/// How much of a line higher or much lower than its text stands above the baseline.
const SPACED: f64 = 0.75;

/// How far a text in `faces`, set in `style`, reaches above its baseline and below it, in ems: its line box, shared
/// as `share` says.
pub fn split(faces: Faces<'_>, style: Style, share: LineShare, m: &dyn DrawingMeasure) -> (f64, f64) {
    let line = m.line_height_ratio(faces);
    let above = match m.reach(faces, style) {
        Some((up, down)) if share == LineShare::Faces && up + down > 0.0 => line * up / (up + down),
        _ => m.ascender_ratio(faces),
    };
    (above, (line - above).max(0.0))
}

/// A line's box before `a:lnSpc`, points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LineBox {
    /// Its height: 1.2 times its largest text.
    pub height: f64,
    /// How far above the baseline it reaches.
    above: f64,
    /// How far below.
    below: f64,
}

impl LineBox {
    /// The box of `texts`, each its properties and its run's size, points.
    fn around<'p>(
        texts: impl IntoIterator<Item = (&'p RunProperties, f64)>,
        share: LineShare,
        m: &dyn DrawingMeasure,
    ) -> LineBox {
        let mut line = LineBox::default();
        for (properties, size) in texts {
            let size = properties.line_size(size);
            let (above, below) = split(faces(properties), properties.style(), share, m);
            line.height = line.height.max(size * m.line_height_ratio(faces(properties)));
            line.above = line.above.max(size * above);
            line.below = line.below.max(size * below);
        }
        let reach = line.above + line.below;
        if reach > 0.0 {
            line.above *= line.height / reach;
            line.below *= line.height / reach;
        }
        line
    }

    /// How far below its top its baseline is where `a:lnSpc` makes it `spaced` px high, px.
    #[must_use]
    pub fn baseline(&self, spaced: f64) -> f64 {
        let (own, above) = (self.height * PX_PER_PT, self.above * PX_PER_PT);
        // where what is under the letters stays, and how far above three quarters down they stand
        let kept = spaced - self.below * PX_PER_PT;
        let short = (SPACED * own - above).max(0.0);
        if (spaced - own).abs() <= own * 1e-9 {
            above
        } else if spaced < own {
            kept.max(SPACED * spaced - short)
        } else if kept <= SPACED * spaced {
            kept
        } else {
            SPACED * spaced - short
        }
    }
}

/// The boxes of a paragraph's lines, a run that states no size at `default` points, all at `scale`.
pub struct LineBoxes<'p> {
    /// The paragraph.
    pub paragraph: &'p Paragraph,
    /// The size of a run that states none, points.
    pub default: f64,
    /// What every size is multiplied by.
    pub scale: f64,
    /// Its body's share.
    pub share: LineShare,
    /// The measure.
    pub measure: &'p dyn DrawingMeasure,
}

impl<'p> LineBoxes<'p> {
    fn sized(&self, properties: &'p RunProperties) -> (&'p RunProperties, f64) {
        (properties, size_or(properties, self.default) * self.scale)
    }

    fn run(&self, run: usize) -> Option<(&'p RunProperties, f64)> {
        self.paragraph.runs.get(run).map(|r| self.sized(&r.properties))
    }

    /// A line of the text of `runs` that `ended` ends, where that is not its last text.
    fn text(&self, runs: impl Iterator<Item = usize>, ended: Option<&'p RunProperties>) -> LineBox {
        let mut texts: Vec<_> = runs.filter_map(|run| self.run(run)).collect();
        let size = texts.last().map(|(_, size)| *size);
        texts.extend(ended.filter(|_| self.share == LineShare::Faces).zip(size));
        LineBox::around(texts, self.share, self.measure)
    }

    /// A line with nothing on it but what `runs` say, else the paragraph's end, else the line break
    /// that `opened` it: as high as its own size.
    fn blank(&self, runs: &[usize], opened: Option<usize>) -> LineBox {
        let stated = runs.iter().filter_map(|run| self.run(*run));
        let line = LineBox::around(stated, self.share, self.measure);
        if line.height > 0.0 {
            return line;
        }
        let end = self.paragraph.end_properties.iter().map(|end| self.sized(end));
        let line = LineBox::around(end, self.share, self.measure);
        if line.height > 0.0 {
            return line;
        }
        let unstated = RunProperties::default();
        let own = opened.and_then(|run| self.run(run));
        let own = own.unwrap_or((&unstated, self.default * self.scale));
        LineBox::around([own], self.share, self.measure)
    }

    /// Those of its lines as `wrapped`.
    #[must_use]
    pub fn wrapped(&self, wrapped: &Wrapped) -> Vec<LineBox> {
        let last = wrapped.lines.len().saturating_sub(1);
        let lines = wrapped.lines.iter().enumerate();
        lines
            .map(|(index, segments)| {
                if segments.is_empty() {
                    let runs = wrapped.blank.iter().find(|(line, _)| *line == index);
                    return self.blank(runs.map_or(&[][..], |(_, runs)| runs.as_slice()), wrapped.opened);
                }
                let ended = match wrapped.breaks.iter().find(|(line, _)| *line == index) {
                    Some((_, run)) => self.paragraph.runs.get(*run).map(|r| &r.properties),
                    None => self.paragraph.end_properties.as_ref().filter(|_| index == last),
                };
                self.text(segments.iter().map(|s| s.run), ended)
            })
            .collect()
    }

    /// That of all its text on one line, where it does not wrap.
    #[must_use]
    pub fn single(&self) -> LineBox {
        let runs = self.paragraph.runs.iter().enumerate();
        let texts = runs.filter(|(_, r)| !r.text.is_empty()).map(|(run, _)| run);
        self.text(texts, self.paragraph.end_properties.as_ref())
    }

    /// That of its one line without text, `height` points high.
    #[must_use]
    pub fn empty(&self, height: f64) -> LineBox {
        let own = self.blank(&[], None);
        let by = if own.height > 0.0 { height / own.height } else { 0.0 };
        LineBox {
            height,
            above: own.above * by,
            below: own.below * by,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Three faces: `High` nine parts above to one below, `Short` three to two, any other three to one.
    struct Two;

    impl DrawingMeasure for Two {
        fn width(&self, text: &str, size: f64, _: Style, _: Faces<'_>) -> f64 {
            text.len() as f64 * size
        }
        fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            0.0
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            1.0
        }
        fn em_box(&self, faces: Faces<'_>) -> Option<(f64, f64)> {
            Some(match faces.latin {
                Some("High") => (1.8, 0.2),
                Some("Short") => (0.6, 0.4),
                _ => (0.75, 0.25),
            })
        }
        /// Its bold one part above to one below.
        fn reach(&self, faces: Faces<'_>, style: Style) -> Option<(f64, f64)> {
            if style.bold {
                return Some((0.5, 0.5));
            }
            self.em_box(faces)
        }
    }

    fn set(face: &str) -> RunProperties {
        RunProperties {
            font_family: Some(face.into()),
            ..RunProperties::default()
        }
    }

    fn near(found: f64, wanted: f64) {
        assert!((found - wanted).abs() < 1e-9, "{found}, not {wanted}");
    }

    #[test]
    fn two_faces_of_one_size_share_its_height() {
        let (high, low) = (set("High"), set("Low"));
        let alone = LineBox::around([(&high, 10.0)], LineShare::Faces, &Two);
        near(alone.height, 12.0);
        near(alone.above, 10.8);
        // 10.8 above and 3 below are 13.8 of the 12 there are
        let both = LineBox::around([(&high, 10.0), (&low, 10.0)], LineShare::Faces, &Two);
        near(both.height, 12.0);
        near(both.above, 10.8 * 12.0 / 13.8);
        near(both.above + both.below, 12.0);
        // a small one reaches no further than the large one
        assert_eq!(
            LineBox::around([(&high, 10.0), (&low, 2.0)], LineShare::Faces, &Two),
            alone
        );
        near(LineBox::around([(&high, 10.0)], LineShare::Descender, &Two).above, 10.0);
    }

    #[test]
    fn a_bold_word_reaches_as_its_own_cut() {
        let high = set("High");
        let bold = RunProperties {
            bold: true,
            ..set("High")
        };
        near(LineBox::around([(&bold, 10.0)], LineShare::Faces, &Two).above, 6.0);
        // 10.8 above and 6 below are 16.8 of the 12 there are, whichever comes first
        for runs in [[(&high, 10.0), (&bold, 10.0)], [(&bold, 10.0), (&high, 10.0)]] {
            near(LineBox::around(runs, LineShare::Faces, &Two).above, 10.8 * 12.0 / 16.8);
        }
    }

    #[test]
    fn spacing_keeps_what_is_under_the_letters_down_to_three_quarters() {
        let high = set("High");
        let line = LineBox::around([(&high, 10.0)], LineShare::Faces, &Two);
        let at = |percent: f64| line.baseline(12.0 * PX_PER_PT * percent) / PX_PER_PT;
        near(at(1.0), 10.8);
        near(at(0.9), 10.8 - 1.2);
        near(at(0.4), 0.75 * 4.8);
        near(at(1.01), 0.75 * 12.12);
        near(at(1.5), 0.75 * 18.0);
    }

    /// 7.2 of 12 above, 1.8 short of three quarters: as Pristina and Papyrus stand in
    /// `powerpoint/observations/windows/faces.json`.
    #[test]
    fn a_face_that_stands_high_stays_as_far_above_three_quarters() {
        let short = set("Short");
        let line = LineBox::around([(&short, 10.0)], LineShare::Faces, &Two);
        let at = |spaced: f64| line.baseline(spaced * PX_PER_PT) / PX_PER_PT;
        near(at(12.0), 7.2);
        near(at(10.0), 7.5 - 1.8);
        near(at(5.0), 3.75 - 1.8);
        // what is under it stays, until it is three quarters down at 19.2
        near(at(15.0), 7.2 + 3.0);
        near(at(19.0), 7.2 + 7.0);
        near(at(20.0), 15.0 - 1.8);
    }
}
