//! Owns: how a run of DrawingML text is set -- its size, style, faces and character spacing
//! ([`Setting`]) -- and the one definition of what its text takes of a line: the measure's
//! advances and kerning, and `a:rPr@spc` after every letter
//! (`powerpoint/observations/text-spacing.json`, decision text-spacing-2026-12-25):
//! - each letter ([`letters`]: a base with its marks, a space too) gains the spacing, the last
//!   of a line as well: it counts where a line breaks and in where an aligned line stands;
//! - kerning stays, and the left letter's run says what lies between two runs;
//! - a negative spacing takes a letter's advance to 0 at the least.
//!
//! Must not: find a face or a glyph (it reads widths through [`DrawingMeasure`]), or know what
//! a run's properties are (the caller resolves the spacing).

use crate::drawing::{DrawingMeasure, Faces};
use crate::script::{clusters, joins_next, takes_no_space, Clusters};
use ooxml_base::Style;

/// How a run's text is set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting<'a> {
    /// The size it is measured at, points.
    pub size: f64,
    /// Bold and italic.
    pub style: Style,
    /// Its faces.
    pub faces: Faces<'a>,
    /// What each letter gains, px.
    pub spacing: f64,
}

impl Setting<'_> {
    /// What `text` takes of a line, px: its letters' advances, the kerning between them and the
    /// spacing after each, the last included.
    pub fn width(&self, text: &str, m: &dyn DrawingMeasure) -> f64 {
        let width = m.width(text, self.size, self.style, self.faces);
        if self.spacing == 0.0 {
            return width;
        }
        width + self.gains(text, m).sum::<f64>()
    }

    /// What kerning takes off the join of `left` and `right`, both of this run, px.
    pub fn kern(&self, left: &str, right: &str, m: &dyn DrawingMeasure) -> f64 {
        m.kern_between(left, right, self.size, self.style, self.faces)
    }

    /// Whether the spacing takes the whole advance of a letter of `text`, or more: drawing it
    /// as a distance between letters then draws them otherwise than laid out.
    pub fn swallows(&self, text: &str, m: &dyn DrawingMeasure) -> bool {
        self.spacing < 0.0 && {
            let mut previous: Option<&str> = None;
            letters(text).any(|letter| {
                let kern = previous.map_or(0.0, |p| self.kern(p, letter, m));
                previous = Some(letter);
                m.width(letter, self.size, self.style, self.faces) + kern.min(0.0) + self.spacing <= 0.0
            })
        }
    }

    /// What each letter of `text` gains, px.
    fn gains<'t>(&'t self, text: &'t str, m: &'t dyn DrawingMeasure) -> impl Iterator<Item = f64> + 't {
        letters(text)
            .skip_while(|letter| letter.chars().next().is_some_and(takes_no_space))
            .map(|letter| {
                if self.spacing < 0.0 {
                    self.spacing.max(-m.width(letter, self.size, self.style, self.faces))
                } else {
                    self.spacing
                }
            })
    }
}

/// The letters of `text`, what spacing is put between: a character with the marks on it, an
/// Indic syllable, an emoji sequence.
pub fn letters(text: &str) -> Letters<'_> {
    Letters {
        text,
        clusters: clusters(text),
        next: None,
        at: 0,
    }
}

/// [`letters`]' iterator.
#[derive(Debug, Clone)]
pub struct Letters<'a> {
    text: &'a str,
    clusters: Clusters<'a>,
    /// The cluster read past the last letter's end.
    next: Option<&'a str>,
    /// Where the next letter starts.
    at: usize,
}

impl<'a> Iterator for Letters<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let mut last = self.next.take().or_else(|| self.clusters.next())?;
        let start = self.at;
        self.at += last.len();
        for cluster in self.clusters.by_ref() {
            let marks = cluster.chars().next().is_some_and(takes_no_space);
            if !(marks || last.chars().next_back().is_some_and(joins_next)) {
                self.next = Some(cluster);
                break;
            }
            self.at += cluster.len();
            last = cluster;
        }
        self.text.get(start..self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character 10 px, an `i` 2 px, `AV` kerned by 3.
    struct Plain;

    impl DrawingMeasure for Plain {
        fn width(&self, text: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            let kerned = text.matches("AV").count() as f64 * 3.0;
            text.chars().map(|c| if c == 'i' { 2.0 } else { 10.0 }).sum::<f64>() - kerned
        }
        fn kern_between(&self, left: &str, right: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            if left.ends_with('A') && right.starts_with('V') {
                -3.0
            } else {
                0.0
            }
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            1.0
        }
    }

    fn width(text: &str, spacing: f64) -> f64 {
        let setting = Setting {
            size: 10.0,
            style: Style::REGULAR,
            faces: Faces::default(),
            spacing,
        };
        setting.width(text, &Plain)
    }

    /// end-l-plain, tiny@-600: each letter gains it, the last and the spaces too; no advance
    /// under 0; kerning stays.
    #[test]
    fn every_letter_gains_the_spacing() {
        assert_eq!(width("ab c", 6.0), 40.0 + 24.0);
        assert_eq!(width("AVA", 6.0), 27.0 + 18.0);
        assert_eq!(width("aia", -4.0), 22.0 - 4.0 - 2.0 - 4.0);
        assert_eq!(width("", 6.0), 0.0);
        // the pieces of a run take what the run takes
        assert_eq!(width("ab ", 6.0) + width("c", 6.0), width("ab c", 6.0));
        assert_eq!(width("aia", 0.0), 22.0);
    }

    /// thai@300, devanagari@300, combining@300: a mark, and what a virama joins, is its letter's.
    #[test]
    fn letters_are_what_spacing_goes_between() {
        let count = |text: &str| letters(text).count();
        assert_eq!(count("ภาษาที่ไม่มี"), 8);
        assert_eq!(count("नमस्ते किताब"), 7);
        assert_eq!(count("e\u{301}a\u{308}o"), 3);
        assert_eq!(count("مرحبا بكم"), 9);
        assert_eq!(count("a👩‍💻b"), 3);
        assert_eq!(letters("e\u{301}ao").collect::<String>(), "e\u{301}ao");
        // a mark a run begins with is on the letter before
        assert_eq!(width("\u{301}a", 6.0), 20.0 + 6.0);
    }
}
