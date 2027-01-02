//! Owns: chart text as the layout measures it -- a face's vertical metrics at a size
//! ([`FontBox`]), a face with its East Asian partner and colour ([`ChartFont`]) and a line's
//! advance: a sum of exact advances and, where its text is kerned, of the pairs a slide's text is
//! kerned by ([`Pen`], chart-letter-pairs-2027-01-02).
//!
//! Must not: shape or place letters (the renderer draws the text), say what is kerned
//! ([`crate::rules::KerningRule`]), or break lines ([`super::lines`]).

use super::consts::{DEFAULT_LINE_HEIGHT_RATIO, FALLBACK_ASCENT, FALLBACK_DESCENT, LABEL_INK_CENTRE_EM};
use ooxml_base::pystr::py_strip;
use ooxml_base::Style;
use ooxml_drawingml::drawable::{Colour, RunProperties, TextRun};
use ooxml_drawingml::text::Kern;
use ooxml_fonts::substitutes::substitution_for;
use ooxml_fonts::{KerningSource, OfficeFace, OfficeTables};
use ooxml_text::script::is_cjk;
use ooxml_text::Advances;
use std::sync::Arc;

/// The measured table a family is measured with (`fontmap.metrics_for`).
fn metrics_for<'t>(office: &'t OfficeTables, family: Option<&str>) -> Option<&'t OfficeFace> {
    family.and_then(|f| office.own_face(f).or_else(|| office.metrics_for(f)))
}

/// The vertical metrics of one face at one size, points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontBox {
    /// The size.
    pub size: f64,
    /// The ascent.
    pub ascent: f64,
    /// The descent (positive).
    pub descent: f64,
    /// The `hhea` line gap (0 where unmeasured).
    pub gap: f64,
}

impl FontBox {
    /// One line's own box, with no leading.
    pub fn line_height(&self) -> f64 {
        self.ascent + self.descent
    }

    /// Baseline to baseline.
    pub fn pitch(&self) -> f64 {
        self.ascent + self.descent + self.gap
    }

    /// How far above its baseline a label's optical centre sits (fitted).
    pub fn ink_centre(&self) -> f64 {
        LABEL_INK_CENTRE_EM * self.size
    }

    /// Where the text engine puts the first baseline below a box's top.
    pub fn first_baseline(&self) -> f64 {
        (DEFAULT_LINE_HEIGHT_RATIO - self.descent / self.size) * self.size
    }
}

/// A face's box at `size`: its table's metrics (`office`'s), or the fallback ratios.
pub fn font_box(office: &OfficeTables, family: Option<&str>, size: f64) -> FontBox {
    let Some(metrics) = metrics_for(office, family) else {
        return FontBox {
            size,
            ascent: FALLBACK_ASCENT * size,
            descent: FALLBACK_DESCENT * size,
            gap: 0.0,
        };
    };
    let units = f64::from(metrics.units_per_em);
    FontBox {
        size,
        ascent: f64::from(metrics.ascender) / units * size,
        descent: f64::from(metrics.descender).abs() / units * size,
        gap: f64::from(metrics.line_gap.unwrap_or(0)) / units * size,
    }
}

/// The face a piece of chart text is drawn in, with its metrics and colour.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartFont {
    /// The Latin face.
    pub family: Option<String>,
    /// Its box at the size.
    pub box_: FontBox,
    /// The face East Asian characters resolve to.
    pub family_ea: Option<String>,
    /// That face's box.
    pub box_ea: Option<FontBox>,
    /// The colour its text cascade states, if any.
    pub colour: Option<Colour>,
    /// How its letters are kerned.
    pub kern: Kern,
    /// The Office tables its advances are read from.
    pub office: Arc<OfficeTables>,
}

impl ChartFont {
    /// The size, points.
    pub fn size(&self) -> f64 {
        self.box_.size
    }

    /// `text`'s advance, points.
    pub fn width(&self, text: &str) -> f64 {
        self.ruler().width(text)
    }

    /// What measures many texts in it.
    pub fn ruler(&self) -> Ruler<'_> {
        let (family, ea) = (self.family.as_deref(), self.family_ea.as_deref());
        Ruler::new(&self.office, family, self.box_.size, ea).kerned(self.kern)
    }

    /// The line box of the face that draws `texts`: the East Asian one where any is.
    pub fn box_for<'a>(&self, texts: impl IntoIterator<Item = &'a str>) -> FontBox {
        if let Some(ea) = self.box_ea {
            if texts.into_iter().any(|t| t.chars().any(is_cjk)) {
                return ea;
            }
        }
        self.box_
    }
}

#[cfg(test)]
thread_local! {
    /// The characters measured on this thread: a test's count of the work names take.
    pub(super) static MEASURED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How wide a character is that a face has no glyph for.
enum Rare {
    /// A part of an em.
    Em(f64),
    /// As wide as another of the face's.
    As(char),
}

/// The spaces and joiners Office draws from another face where the text's lacks them, as wide as
/// measured (`powerpoint/observations/chart-name-spaces.json`, `fits-`, `side-` and `two-` cases); a
/// tab is drawn as a space (Office draws the face's box for a missing glyph).
fn rare(c: char) -> Option<Rare> {
    Some(match c {
        '\t' => Rare::As(' '),
        '\u{2000}' | '\u{2002}' => Rare::Em(1.0 / 2.0),
        '\u{2001}' | '\u{2003}' => Rare::Em(1.0),
        '\u{2004}' => Rare::Em(1.0 / 3.0),
        '\u{2005}' => Rare::Em(1.0 / 4.0),
        '\u{2006}' => Rare::Em(1.0 / 6.0),
        '\u{2007}' => Rare::As('0'),
        '\u{2008}' => Rare::As('.'),
        '\u{2009}' | '\u{202F}' => Rare::Em(1.0 / 5.0),
        '\u{200A}' => Rare::Em(1.0 / 12.0),
        '\u{200B}' | '\u{2060}' => Rare::Em(0.0),
        '\u{2011}' => Rare::As('-'),
        '\u{205F}' => Rare::Em(4.0 / 18.0),
        _ => return None,
    })
}

/// One line's advance with no kerning, points: each character's upright advance from its face's table (the
/// East Asian face's for an East Asian character), half an em without a table; the tables
/// `office`'s.
#[cfg(test)]
pub fn text_width(office: &OfficeTables, text: &str, family: Option<&str>, size: f64, family_ea: Option<&str>) -> f64 {
    Ruler::new(office, family, size, family_ea).width(text)
}

/// A face's tables found once, for many texts in it.
#[derive(Clone, Copy)]
pub struct Ruler<'t> {
    metrics: Option<&'t OfficeFace>,
    ea_metrics: Option<&'t OfficeFace>,
    /// The Latin face's name.
    family: Option<&'t str>,
    size: f64,
    style: Style,
    /// Whether its letters are kerned as they are laid out.
    kerns: bool,
}

impl<'t> Ruler<'t> {
    fn new(office: &'t OfficeTables, family: Option<&'t str>, size: f64, family_ea: Option<&str>) -> Ruler<'t> {
        Ruler::styled(office, family, size, family_ea, Style::REGULAR)
    }

    /// What measures texts in `style` of the family.
    pub fn styled(
        office: &'t OfficeTables,
        family: Option<&'t str>,
        size: f64,
        family_ea: Option<&str>,
        style: Style,
    ) -> Ruler<'t> {
        let ea_metrics = family_ea
            .filter(|f| !f.is_empty())
            .and_then(|f| metrics_for(office, Some(f)));
        Ruler {
            metrics: metrics_for(office, family),
            ea_metrics,
            family,
            size,
            style,
            kerns: false,
        }
    }

    /// What measures a run that looks as `look` says, set at `size`.
    pub fn of_run(office: &'t OfficeTables, look: &'t RunProperties, size: f64) -> Ruler<'t> {
        let (family, ea) = (look.font_family.as_deref(), look.font_family_ea.as_deref());
        Ruler::styled(office, family, size, ea, look.style()).kerned(look.kern)
    }

    /// It, its letters kerned as `kern` says: what a viewer kerns by itself is not laid out.
    fn kerned(mut self, kern: Kern) -> Ruler<'t> {
        self.kerns = matches!(kern.advances(self.size), Advances::Exact { kerned: true, .. });
        self
    }

    /// The advance of `text`, a line of its own.
    pub fn width(&self, text: &str) -> f64 {
        if self.kerns {
            return Pen::default().run(self, text);
        }
        self.widened(0.0, text)
    }

    /// The advance of a line of names `width` wide with `more` after it, added up as the whole line's
    /// is: no name is kerned ([`crate::rules::ChartRules::names_kern`]), and nothing between is counted.
    pub fn widened(&self, width: f64, more: &str) -> f64 {
        #[cfg(test)]
        MEASURED.with(|count| count.set(count.get() + more.len()));
        more.chars().fold(width, |sum, c| sum + self.advance(c))
    }

    /// The table `c` is measured with.
    fn table(&self, c: char) -> Option<&'t OfficeFace> {
        self.ea_metrics.filter(|_| is_cjk(c)).or(self.metrics)
    }

    /// What kerning adds between `left`, of this run, and `right`, of the run `next` measures: over a
    /// run's edge what it adds in one run, where both are of one face, size and style and kern
    /// (text-kerning-run-edges-2027-01-01).
    fn kern(&self, left: char, next: &Ruler<'t>, right: char) -> f64 {
        let named = |r: &Ruler<'t>| r.family.unwrap_or_default();
        #[allow(clippy::float_cmp)]
        let as_one = self.kerns
            && next.kerns
            && self.size == next.size
            && self.style == next.style
            && named(self).eq_ignore_ascii_case(named(next));
        let Some(table) = self.table(left).filter(|_| as_one) else {
            return 0.0;
        };
        if !next.table(right).is_some_and(|other| std::ptr::eq(table, other)) {
            return 0.0;
        }
        let style = Style::new(self.style.bold && table.has_bold_widths(), self.style.italic);
        let units = table.kern_from(KerningSource::POWERPOINT, left, right, style);
        f64::from(units) / f64::from(table.units_per_em) * self.size
    }

    /// The advance of `c` alone.
    fn advance(&self, c: char) -> f64 {
        let east_asian = is_cjk(c);
        let Some(table) = self.table(c) else {
            return 0.5 * self.size;
        };
        let own = table.advance(c, self.style);
        let own = match own.map_or_else(|| rare(c), |_| None) {
            Some(Rare::Em(part)) => return part * self.size,
            Some(Rare::As(other)) => table.advance(other, self.style),
            None => own,
        };
        let width = own.unwrap_or(if east_asian {
            table.cjk_width(self.style)
        } else {
            table.default_width(self.style)
        });
        f64::from(width) / f64::from(table.units_per_em) * self.size
    }
}

/// A line's runs measured one character after another: what each adds, the kerning before it, in a run
/// and over the edge of two.
#[derive(Clone, Copy, Default)]
pub struct Pen<'t> {
    last: Option<(Ruler<'t>, char)>,
}

impl<'t> Pen<'t> {
    /// What kerning adds before `c`, measured by `ruler`, and the advance of `c`.
    pub fn step(&mut self, ruler: &Ruler<'t>, c: char) -> (f64, f64) {
        let before = self.last.replace((*ruler, c));
        let kern = before.map_or(0.0, |(last, left)| last.kern(left, ruler, c));
        (kern, ruler.advance(c))
    }

    /// The line ends here.
    pub fn lift(&mut self) {
        self.last = None;
    }

    fn run(&mut self, ruler: &Ruler<'t>, text: &str) -> f64 {
        text.chars().fold(0.0, |sum, c| {
            let (kern, advance) = self.step(ruler, c);
            sum + kern + advance
        })
    }
}

/// The advance of `runs`, one line, points; a run that states no size is as wide as nothing.
pub fn runs_width(office: &OfficeTables, runs: &[TextRun]) -> f64 {
    let (mut pen, mut width) = (Pen::default(), 0.0);
    for run in runs {
        let look = &run.properties;
        width += pen.run(&Ruler::of_run(office, look, look.font_size.unwrap_or(0.0)), &run.text);
    }
    width
}

/// Whether a family can draw East Asian text (its substitution row says so).
fn covers_east_asian(family: &str) -> bool {
    substitution_for(family).is_some_and(|row| row.east_asian)
}

/// The face East Asian text is drawn in, from a cascade of names in OOXML's order of
/// precedence (`east_asian_family`): the first that covers East Asian text, else the first
/// named (an empty or theme name is none).
pub fn east_asian_family(candidates: &[Option<&str>]) -> Option<String> {
    let named: Vec<&str> = candidates
        .iter()
        .flatten()
        .copied()
        .filter(|n| !py_strip(n).is_empty() && !n.starts_with('+'))
        .collect();
    named
        .iter()
        .find(|n| covers_east_asian(n))
        .or(named.first())
        .map(|n| (*n).to_owned())
}
