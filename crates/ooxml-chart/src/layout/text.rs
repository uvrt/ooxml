//! Owns: chart text as the layout measures it -- a face's vertical metrics at a size
//! ([`FontBox`]), a face with its East Asian partner and colour ([`ChartFont`]), a line's
//! advance (a sum of upright advances with no kerning, GDI's `GetTextExtent`, measured), and
//! the breaks the chart engine makes: category labels at white space, legend entries at
//! spaces and between East Asian characters, and a name cut with an ellipsis.
//!
//! Must not: shape or kern (the renderer draws the text), or lay out a paragraph.

use super::consts::{
    DEFAULT_LINE_HEIGHT_RATIO, FALLBACK_ASCENT, FALLBACK_DESCENT, LABEL_ELLIPSIS, LABEL_INK_CENTRE_EM,
};
use ooxml_base::pystr::{py_space, py_split, py_strip};
use ooxml_base::Style;
use ooxml_drawingml::drawable::Colour;
use ooxml_fonts::substitutes::substitution_for;
use ooxml_fonts::{OfficeFace, OfficeTables};
use ooxml_text::script::is_cjk;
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
        text_width(
            &self.office,
            text,
            self.family.as_deref(),
            self.box_.size,
            self.family_ea.as_deref(),
        )
    }

    /// What measures many texts in it.
    pub fn ruler(&self) -> Ruler<'_> {
        Ruler::new(
            &self.office,
            self.family.as_deref(),
            self.box_.size,
            self.family_ea.as_deref(),
        )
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

/// One line's advance, points: each character's upright advance from its face's table (the
/// East Asian face's for an East Asian character), half an em without a table; the tables
/// `office`'s.
pub fn text_width(office: &OfficeTables, text: &str, family: Option<&str>, size: f64, family_ea: Option<&str>) -> f64 {
    Ruler::new(office, family, size, family_ea).width(text)
}

/// A face's tables found once, for many texts in it.
#[derive(Clone, Copy)]
pub struct Ruler<'t> {
    metrics: Option<&'t OfficeFace>,
    ea_metrics: Option<&'t OfficeFace>,
    size: f64,
}

impl<'t> Ruler<'t> {
    fn new(office: &'t OfficeTables, family: Option<&str>, size: f64, family_ea: Option<&str>) -> Ruler<'t> {
        let ea_metrics = family_ea
            .filter(|f| !f.is_empty())
            .and_then(|f| metrics_for(office, Some(f)));
        Ruler {
            metrics: metrics_for(office, family),
            ea_metrics,
            size,
        }
    }

    /// [`text_width`] of `text`.
    pub fn width(&self, text: &str) -> f64 {
        self.widened(0.0, text)
    }

    /// The advance of a line `width` wide with `more` after it, added up as the whole line's is.
    pub fn widened(&self, width: f64, more: &str) -> f64 {
        #[cfg(test)]
        MEASURED.with(|count| count.set(count.get() + more.len()));
        more.chars().fold(width, |sum, c| sum + self.advance(c))
    }

    fn advance(&self, c: char) -> f64 {
        let east_asian = is_cjk(c);
        let table = if east_asian && self.ea_metrics.is_some() {
            self.ea_metrics
        } else {
            self.metrics
        };
        let Some(table) = table else {
            return 0.5 * self.size;
        };
        let width = table.advance(c, Style::REGULAR).unwrap_or(if east_asian {
            table.cjk_width(Style::REGULAR)
        } else {
            table.default_width(Style::REGULAR)
        });
        f64::from(width) / f64::from(table.units_per_em) * self.size
    }
}

/// One category label broken to its band at white space, greedily, and at its own line breaks.
pub fn wrap_label(text: &str, font: &ChartFont, band: f64) -> Vec<String> {
    let ruler = font.ruler();
    let mut lines = Vec::new();
    for part in text.split('\n') {
        let tokens = py_split(part);
        let Some((first, rest)) = tokens.split_first().filter(|_| band > 0.0) else {
            if !part.is_empty() {
                lines.push(part.to_owned());
            }
            continue;
        };
        let mut current = (*first).to_owned();
        let mut width = ruler.width(first);
        for token in rest {
            let longer = ruler.widened(ruler.widened(width, " "), token);
            if longer <= band {
                current.push(' ');
                current.push_str(token);
                width = longer;
            } else {
                lines.push(std::mem::replace(&mut current, (*token).to_owned()));
                width = ruler.width(token);
            }
        }
        lines.push(current);
    }
    lines
}

/// One line of a name beside an axis.
#[derive(Debug, Clone, PartialEq)]
pub struct NameLine {
    /// What is drawn.
    pub text: String,
    /// Its advance without the ellipsis of a cut one, points.
    pub width: f64,
    /// Whether the name was cut here.
    pub cut: bool,
    /// Whether it ends inside a word, which goes on in the next line.
    pub broken: bool,
}

impl NameLine {
    /// A line that is not cut.
    pub fn whole(text: String, font: &ChartFont) -> NameLine {
        NameLine {
            width: font.width(&text),
            text,
            cut: false,
            broken: false,
        }
    }
}

/// Where the longest start of `text` that is at most `room` wide ends, at least a character on.
fn start_in(text: &str, font: &ChartFont, room: f64) -> usize {
    let ruler = font.ruler();
    let (mut kept, mut width) = (0, 0.0);
    for (at, c) in text.char_indices() {
        width = ruler.widened(width, c.encode_utf8(&mut [0; 4]));
        if kept > 0 && width > room {
            break;
        }
        kept = at + c.len_utf8();
    }
    kept
}

/// Whether `text` is at most `room` wide; no more of it is measured than the room holds.
fn fits_in(text: &str, font: &ChartFont, room: f64) -> bool {
    let (ruler, mut width) = (font.ruler(), 0.0);
    text.chars().all(|c| {
        width = ruler.widened(width, c.encode_utf8(&mut [0; 4]));
        width <= room
    })
}

/// `text` cut to `room` with an ellipsis: after the last word that fits, else in the first.
fn cut_name(text: &str, font: &ChartFont, room: f64) -> NameLine {
    let room = room - font.width(LABEL_ELLIPSIS);
    let words = py_split(text);
    let mut kept = String::new();
    for word in &words {
        let longer = if kept.is_empty() {
            (*word).to_owned()
        } else {
            format!("{kept} {word}")
        };
        if font.width(&longer) > room {
            break;
        }
        kept = longer;
    }
    if kept.is_empty() {
        let word = words.first().copied().unwrap_or_default();
        kept = word.get(..start_in(word, font, room)).unwrap_or(word).to_owned();
    }
    NameLine {
        width: font.width(&kept),
        text: format!("{kept}{LABEL_ELLIPSIS}"),
        cut: true,
        broken: false,
    }
}

/// A name in at most `most` lines of `room`: broken at white space and at its own line breaks, a
/// word wider than the room broken inside, and what is left cut in the last line.
pub fn fill_name(text: &str, font: &ChartFont, room: f64, most: usize) -> Vec<NameLine> {
    let mut lines = Vec::new();
    let mut parts = text.split('\n').filter(|p| !p.is_empty()).peekable();
    while let Some(part) = parts.next() {
        let mut rest = part;
        while !rest.is_empty() {
            if fits_in(rest, font, room) {
                if lines.len() + 1 >= most && parts.peek().is_some() {
                    lines.push(cut_name(&format!("{rest} {}", parts.next().unwrap_or("")), font, room));
                    return lines;
                }
                lines.push(NameLine::whole(rest.to_owned(), font));
                break;
            }
            if lines.len() + 1 >= most {
                lines.push(cut_name(rest, font, room));
                return lines;
            }
            let trimmed = rest.trim_start_matches(py_space);
            let mut end = trimmed.find(py_space).unwrap_or(trimmed.len());
            let broken = trimmed.get(..end).is_some_and(|word| !fits_in(word, font, room));
            if broken {
                end = start_in(trimmed, font, room);
            } else {
                while let Some(more) = trimmed.get(end..).filter(|m| !m.is_empty()) {
                    let word = more.trim_start_matches(py_space);
                    let next = trimmed.len() - word.len() + word.find(py_space).unwrap_or(word.len());
                    if trimmed.get(..next).is_none_or(|line| !fits_in(line, font, room)) {
                        break;
                    }
                    end = next;
                }
            }
            let (line, left) = trimmed.split_at(end);
            if !line.is_empty() {
                lines.push(NameLine {
                    broken,
                    ..NameLine::whole(line.to_owned(), font)
                });
            }
            rest = left.trim_start_matches(py_space);
        }
    }
    lines
}

/// `text` split where a legend entry may break: a space, and either side of an East Asian
/// character.
fn legend_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if c == ' ' || is_cjk(c) {
            if !word.is_empty() {
                tokens.push(std::mem::take(&mut word));
            }
            tokens.push(c.to_string());
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    tokens
}

/// One legend entry broken greedily to `column`.
pub fn legend_wrap(text: &str, font: &ChartFont, column: f64) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    if column <= 0.0 || font.width(text) <= column {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for token in legend_tokens(text) {
        if token == " " {
            if !current.is_empty() {
                current.push(' ');
            }
            continue;
        }
        let candidate = format!("{current}{token}");
        if !py_strip(&current).is_empty() && font.width(&candidate) > column {
            lines.push(current.trim_end_matches(py_space).to_owned());
            current = token;
        } else {
            current = candidate;
        }
    }
    if !py_strip(&current).is_empty() {
        lines.push(current.trim_end_matches(py_space).to_owned());
    }
    if lines.is_empty() {
        vec![text.to_owned()]
    } else {
        lines
    }
}

/// A line broken at single spaces to `cap` (`_wrap_to_width`).
pub fn wrap_to_width(text: &str, font: &ChartFont, cap: f64) -> Vec<String> {
    if text.is_empty() || cap <= 0.0 || font.width(text) <= cap {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && font.width(&candidate) > cap {
            lines.push(std::mem::replace(&mut current, word.to_owned()));
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        vec![text.to_owned()]
    } else {
        lines
    }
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
