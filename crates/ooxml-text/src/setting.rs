//! Owns: how a run of DrawingML text is set -- its size, style, faces and character spacing
//! ([`Setting`]) -- and the one definition of what its text takes of a line: the measure's
//! advances and kerning, and `a:rPr@spc` after every letter
//! (`powerpoint/observations/text-spacing.json`, decision text-spacing-2026-12-25):
//! - each letter ([`letters`]: a base with its marks, a space too) gains the spacing, the last
//!   of a line as well: it counts where a line breaks and in where an aligned line stands;
//! - kerning stays, and the left letter's run says what lies between two runs: its spacing, and, on
//!   a slide, the kerning of the two letters at the edge where both runs are of one face, style and
//!   stated size ([`Setting::kern_over`], decision text-kerning-run-edges-2027-01-01);
//! - a negative spacing takes a letter's advance to 0 at the least;
//! - a slide's letters advance by whole eighths of a point ([`Advances::Eighths`], decision
//!   text-eighths-2026-12-29), its charts' by what their face says ([`Advances::Exact`], decision
//!   chart-letter-pairs-2027-01-02), and both are kerned only from the size the run states.
//!
//! Must not: find a face or a glyph (it reads widths through [`DrawingMeasure`]), or know what
//! a run's properties are (the caller resolves the spacing).

use crate::drawing::{DrawingMeasure, Faces};
use crate::script::{clusters, is_cjk, joins_next, takes_no_space, Clusters};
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
    /// Each as wide as its face has it at the size, always kerned: Word's text, its charts', and
    /// a diagram's we size.
    #[default]
    Fluid,
    /// A slide's: each a whole number of eighths of a point at the size it is set at (a
    /// superscript's two thirds, a small capital's four fifths, an autofit's whole points).
    /// Kerning is added as it is, not rounded.
    Eighths {
        /// Whether its letters are kerned at all.
        kerned: bool,
        /// The size its run states, an autofit's scale counted, points: a superscript's and a small
        /// capital's too, which are set smaller.
        stated: f64,
    },
    /// A slide's chart's: each as wide as its face has it at the size, kerned or not as
    /// [`Advances::Eighths`] says.
    Exact {
        /// Whether its letters are kerned at all.
        kerned: bool,
        /// The size its run states, points.
        stated: f64,
    },
}

impl Advances {
    /// Whether the letters are kerned.
    #[must_use]
    pub fn kerned(self) -> bool {
        match self {
            Advances::Fluid => true,
            Advances::Eighths { kerned, .. } | Advances::Exact { kerned, .. } => kerned,
        }
    }

    /// What a letter `advance` px wide in its face takes of a line.
    #[must_use]
    pub fn step(self, advance: f64) -> f64 {
        match self {
            Advances::Eighths { .. } => whole_eighths(advance),
            Advances::Fluid | Advances::Exact { .. } => advance,
        }
    }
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
            set => m.width_set(text, self.size, self.style, self.faces, set),
        }
    }

    /// Whether its letters are kerned.
    #[must_use]
    pub fn kerned(&self) -> bool {
        self.advances.kerned()
    }

    /// What kerning takes off the join of `left` and `right`, both of this run, px.
    pub fn kern(&self, left: &str, right: &str, m: &dyn DrawingMeasure) -> f64 {
        if !self.kerned() {
            return 0.0;
        }
        m.kern_between(left, right, self.size, self.style, self.faces)
    }

    /// What kerning takes off the join of `left`, this run's, and `right`, which the run set as
    /// `next` goes on with, px: what it would in one run where the two are of one face, style and
    /// stated size and both kern -- they may be spaced, raised, coloured or written in small
    /// capitals otherwise -- at the size the left letter is set at; else nothing
    /// (`powerpoint/observations/windows/kerning-edges.json`).
    pub fn kern_over(&self, left: &str, next: &Setting<'_>, right: &str, m: &dyn DrawingMeasure) -> f64 {
        if self.advances == Advances::Fluid || self.advances != next.advances || self.style != next.style {
            return 0.0;
        }
        let same = |a: Option<&str>, b: Option<&str>| match (a, b) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        };
        let (own, other) = (self.faces, next.faces);
        // (the other faces set no Latin letter)
        let east_asian = [left.chars().next_back(), right.chars().next()]
            .into_iter()
            .flatten()
            .any(is_cjk);
        if !same(own.latin, other.latin) || (east_asian && !same(own.east_asian, other.east_asian)) {
            return 0.0;
        }
        self.kern(left, right, m)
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

/// The kerning over the edge that follows each of `pieces`, the texts one after another on a line, px
/// ([`Setting::kern_over`]); a piece without text lies between the two beside it unseen.
pub fn kerning_on_line<'t>(
    pieces: impl IntoIterator<Item = (Setting<'t>, &'t str)>,
    m: &dyn DrawingMeasure,
) -> Vec<f64> {
    let mut kerning: Vec<f64> = Vec::new();
    let mut before: Option<(usize, Setting<'t>, &'t str)> = None;
    for (at, (set, text)) in pieces.into_iter().enumerate() {
        kerning.push(0.0);
        if text.is_empty() {
            continue;
        }
        if let Some((left, last, its)) = before {
            if let Some(kern) = kerning.get_mut(left) {
                *kern = last.kern_over(its, &set, text, m);
            }
        }
        before = Some((at, set, text));
    }
    kerning
}

/// What each of `pieces`, the texts one after another on a line, takes of it, px: its own width and
/// the kerning that follows it ([`kerning_on_line`]), so that the next starts where the widths before
/// it add up to.
pub fn widths_on_line<'t>(
    pieces: impl IntoIterator<Item = (Setting<'t>, &'t str)> + Clone,
    m: &dyn DrawingMeasure,
) -> Vec<f64> {
    let kerning = kerning_on_line(pieces.clone(), m);
    let widths = pieces.into_iter().map(|(set, text)| set.width(text, m));
    widths.zip(kerning).map(|(width, kern)| width + kern).collect()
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

    /// text-eighths-2026-12-29: each advance alone is rounded, halves up; the kerning is not.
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
        let set = |kerned| Setting {
            size: 11.0,
            style: Style::REGULAR,
            faces: Faces::default(),
            spacing: 0.0,
            advances: Advances::Eighths { kerned, stated: 11.0 },
        };
        // Plain's letters are 10 px: whole eighths already; its AV is kerned by 3
        assert!((set(true).width("AVA", &Plain) - 27.0).abs() < 1e-9);
        assert!((set(false).width("AVA", &Plain) - 30.0).abs() < 1e-9);
        assert_eq!(
            (set(true).kern("A", "V", &Plain), set(false).kern("A", "V", &Plain)),
            (-3.0, 0.0)
        );
        // a piece is as wide alone as in its run
        let whole = set(false).width("ai a", &Plain);
        let parts: f64 = ["a", "i", " ", "a"].iter().map(|t| set(false).width(t, &Plain)).sum();
        assert!((whole - parts).abs() < 1e-9);
    }

    /// kerning-edges.json: one face, style and stated size, both kerned; spacing and the size a letter
    /// is set at may differ, and the left letter's count.
    #[test]
    fn two_runs_kern_over_their_edge_as_one_run_does() {
        let set = |stated, size| Setting {
            size,
            style: Style::REGULAR,
            faces: Faces {
                latin: Some("Calibri"),
                ..Faces::default()
            },
            spacing: 0.0,
            advances: Advances::Eighths { kerned: true, stated },
        };
        let plain = set(24.0, 24.0);
        let over = |next: Setting<'_>| plain.kern_over("A", &next, "V", &Plain);
        let faces = |latin, east_asian| Faces {
            latin: Some(latin),
            east_asian,
            ..Faces::default()
        };
        for next in [
            plain,
            set(24.0, 16.0),
            Setting { spacing: 2.0, ..plain },
            Setting {
                faces: faces("CALIBRI", Some("MS Gothic")),
                ..plain
            },
        ] {
            assert_eq!(over(next), -3.0, "{next:?}");
        }
        for next in [
            set(36.0, 24.0),
            Setting {
                style: Style::new(true, false),
                ..plain
            },
            Setting {
                faces: faces("Arial", None),
                ..plain
            },
            Setting {
                advances: Advances::Eighths {
                    kerned: false,
                    stated: 24.0,
                },
                ..plain
            },
            Setting {
                advances: Advances::Fluid,
                ..plain
            },
        ] {
            assert_eq!(over(next), 0.0, "{next:?}");
        }
        // text that is no slide's is not
        let fluid = Setting {
            advances: Advances::Fluid,
            ..plain
        };
        assert_eq!(fluid.kern_over("A", &fluid, "V", &Plain), 0.0);
        // a piece without text lies between the two unseen; the spacing is the left letter's
        let spaced = Setting { spacing: 2.0, ..plain };
        let pieces = [(spaced, "A"), (set(40.0, 40.0), ""), (plain, "V"), (plain, "A")];
        assert_eq!(widths_on_line(pieces, &Plain), [10.0 + 2.0 - 3.0, 0.0, 10.0, 10.0]);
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
        for text in [
            "",
            "a",
            "ab",
            "a b",
            "e\u{301}",
            "ae\u{301}",
            "\u{e9}a",
            "a\u{1F469}\u{200D}\u{1F4BB}",
            "1\u{20E3}",
        ] {
            assert_eq!(crate::script::last_cluster(text), clusters(text).last(), "{text}");
        }
        // a mark a run begins with is on the letter before
        assert_eq!(width("\u{301}a", 6.0), 20.0 + 6.0);
    }
}
