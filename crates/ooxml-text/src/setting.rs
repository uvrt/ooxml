//! Owns: how a run of DrawingML text is set -- its size, style, faces and character spacing
//! ([`Setting`]) -- and the one definition of what its text takes of a line: the measure's
//! advances and kerning, and `a:rPr@spc` after every letter
//! (`powerpoint/observations/text-spacing.json`, decision text-spacing-2026-12-25):
//! - each letter ([`letters`]: a base with its marks, a space too) gains the spacing, the last
//!   of a line as well: it counts where a line breaks and in where an aligned line stands;
//! - kerning stays, and the left letter's run says what lies between two runs;
//! - a negative spacing takes a letter's advance to 0 at the least;
//! - a slide's letters advance by whole eighths of a point, and are kerned only from the size
//!   the run states ([`Advances::Eighths`], decision text-eighths-2026-12-29).
//!
//! Must not: find a face or a glyph (it reads widths through [`DrawingMeasure`]), or know what
//! a run's properties are (the caller resolves the spacing).

use crate::drawing::{DrawingMeasure, Faces};
use crate::script::{clusters, joins_next, takes_no_space, Clusters};
use ooxml_base::Style;

/// An eighth of a point, px.
const EIGHTH: f64 = 1.0 / 6.0;

/// `advance`, px, as a whole number of eighths of a point, halves up.
#[must_use]
pub fn whole_eighths(advance: f64) -> f64 {
    // the sliver: a half computed a rounding error low is still a half. An advance is never
    // negative, so the cast is `floor`, without its call where a processor has no instruction
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let eighths = (advance / EIGHTH + 0.5 + 1e-9) as i64 as f64;
    eighths * EIGHTH
}

/// How the advances of a run's letters add up.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Advances {
    /// Each as wide as its face has it at the size, always kerned: Word's text, a chart's, and
    /// a diagram's we size.
    #[default]
    Fluid,
    /// A slide's: each a whole number of eighths of a point at the size it is set at (a
    /// superscript's two thirds, a small capital's four fifths, an autofit's whole points).
    /// Kerning is added as it is, not rounded.
    Eighths {
        /// The size, points, letters are kerned from (`a:rPr@kern`, inherited as the size is):
        /// the size they are set at, an autofit's scale counted. `None` and 0: never.
        kern_from: Option<f64>,
    },
}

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
    /// How its letters' advances add up.
    pub advances: Advances,
}

impl Setting<'_> {
    /// What `text` takes of a line, px: its letters' advances, the kerning between them and the
    /// spacing after each, the last included.
    pub fn width(&self, text: &str, m: &dyn DrawingMeasure) -> f64 {
        let width = self.unspaced(text, m);
        if self.spacing == 0.0 {
            return width;
        }
        width + self.gains(text, m).sum::<f64>()
    }

    /// [`Self::width`] without the spacing.
    pub fn unspaced(&self, text: &str, m: &dyn DrawingMeasure) -> f64 {
        match self.advances {
            Advances::Fluid => m.width(text, self.size, self.style, self.faces),
            Advances::Eighths { .. } => m.width_in_eighths(text, self.size, self.style, self.faces, self.kerned()),
        }
    }

    /// Whether its letters are kerned.
    #[must_use]
    pub fn kerned(&self) -> bool {
        match self.advances {
            Advances::Fluid => true,
            // (a sliver: two thirds of 18 are 12)
            Advances::Eighths { kern_from } => kern_from.is_some_and(|from| from > 0.0 && self.size >= from - 1e-6),
        }
    }

    /// How much wider the layout sets `text` than a viewer that draws it in the same face, its
    /// letters kerned or not as here: what rounding the advances adds, px.
    pub fn drift(&self, text: &str, m: &dyn DrawingMeasure) -> f64 {
        if self.advances == Advances::Fluid {
            return 0.0;
        }
        let mut flowing = m.width(text, self.size, self.style, self.faces);
        if !self.kerned() {
            let mut previous: Option<&str> = None;
            for letter in clusters(text) {
                flowing -= previous.map_or(0.0, |p| m.kern_between(p, letter, self.size, self.style, self.faces));
                previous = Some(letter);
            }
        }
        self.unspaced(text, m) - flowing
    }

    /// What kerning takes off the join of `left` and `right`, both of this run, px.
    pub fn kern(&self, left: &str, right: &str, m: &dyn DrawingMeasure) -> f64 {
        if !self.kerned() {
            return 0.0;
        }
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
                self.unspaced(letter, m) + kern.min(0.0) + self.spacing <= 0.0
            })
        }
    }

    /// What each letter of `text` gains, px.
    fn gains<'t>(&'t self, text: &'t str, m: &'t dyn DrawingMeasure) -> impl Iterator<Item = f64> + 't {
        letters(text)
            .skip_while(|letter| letter.chars().next().is_some_and(takes_no_space))
            .map(|letter| {
                if self.spacing < 0.0 {
                    self.spacing.max(-self.unspaced(letter, m))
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
            advances: Advances::Fluid,
        };
        setting.width(text, &Plain)
    }

    /// text-eighths-2026-12-29: each advance alone is rounded, halves up; the kerning is not;
    /// below the size it starts from, or with none or 0 stated, there is none.
    #[test]
    fn a_slides_letters_advance_by_whole_eighths_of_a_point() {
        // (an eighth of a point is a sixth of a pixel)
        let eighths = |advance: f64| whole_eighths(advance) * 6.0;
        for (advance, want) in [
            (0.0, 0.0),
            (1.0, 6.0),
            (0.5 / 6.0, 1.0),
            (0.49 / 6.0, 0.0),
            (2.51 / 6.0, 3.0),
        ] {
            assert!((eighths(advance) - want).abs() < 1e-12, "{advance}");
        }
        let set = |size, kern_from| Setting {
            size,
            style: Style::REGULAR,
            faces: Faces::default(),
            spacing: 0.0,
            advances: Advances::Eighths { kern_from },
        };
        let kerned = |size, from| set(size, from).kerned();
        assert_eq!([kerned(12.0, Some(12.0)), kerned(11.0, Some(12.0))], [true, false]);
        assert_eq!([kerned(40.0, None), kerned(40.0, Some(0.0))], [false, false]);
        assert!(kerned(18.0 * 2.0 / 3.0, Some(12.0)));
        // Plain's letters are 10 px: whole eighths already; its AV is kerned by 3
        assert!((set(12.0, Some(12.0)).width("AVA", &Plain) - 27.0).abs() < 1e-9);
        assert!((set(11.0, Some(12.0)).width("AVA", &Plain) - 30.0).abs() < 1e-9);
        assert_eq!(set(11.0, Some(12.0)).kern("A", "V", &Plain), 0.0);
        assert!(set(11.0, Some(12.0)).drift("AVA", &Plain).abs() < 1e-9);
        // a piece is as wide alone as in its run
        let whole = set(11.0, None).width("ai a", &Plain);
        let parts: f64 = ["a", "i", " ", "a"]
            .iter()
            .map(|t| set(11.0, None).width(t, &Plain))
            .sum();
        assert!((whole - parts).abs() < 1e-9);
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
