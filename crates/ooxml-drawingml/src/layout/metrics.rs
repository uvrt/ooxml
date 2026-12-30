//! Owns: a text body's vertical measures (ooxml-common's `textbody` metrics): sizes by run
//! and paragraph, a line's natural height and descent, line and paragraph spacing, the first
//! baseline, a body's height wrapped to a width, and what a stored or fitted autofit does
//! to its sizes.
//!
//! Must not: break lines (it asks the text engine's DrawingML rule set how many there are).

use super::line_box::LineBoxes;
use super::{segment_properties, Autofit, FirstLine, LaidLine, LayoutRules, LineContent, TabAdvance, Unwrapped};
use crate::drawable::Bullet;
use crate::drawable::{LineShare, Paragraph, RunProperties, TextBody};
use crate::text::Spacing;
use crate::units::{emu_to_px, PX_PER_PT};
use ooxml_text::script::HangingMarks;
use ooxml_text::{
    at_breaks, wrap_lines, BrokenWord, DrawRun, DrawSegment, DrawingMeasure, Faces, LineWidths, Setting, TabStops,
    Wrapped, SOFT_HYPHEN,
};

/// A body's size where no run states one, points.
pub const DEFAULT_FONT_SIZE_PT: f64 = 18.0;

/// A run's faces as the measure asks for them.
pub fn faces(p: &RunProperties) -> Faces<'_> {
    Faces {
        latin: p.font_family.as_deref(),
        east_asian: p.font_family_ea.as_deref(),
        complex: p.font_family_cs.as_deref(),
        symbol: p.font_family_sym.as_deref(),
    }
}

/// How a run of `size` points is set, superscript and subscript smaller.
pub fn setting(p: &RunProperties, size: f64) -> Setting<'_> {
    Setting {
        size: p.set_size(size),
        style: p.style(),
        faces: faces(p),
        spacing: p.letter_spacing(),
        advances: p.kern.advances(size),
    }
}

/// `properties.font_size or default`.
pub fn size_or(p: &RunProperties, default: f64) -> f64 {
    match p.font_size {
        Some(s) if s != 0.0 => s,
        _ => default,
    }
}

/// The first size any run states.
pub fn default_font_size(paragraphs: &[Paragraph]) -> f64 {
    paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .find_map(|r| r.properties.font_size.filter(|s| *s != 0.0))
        .unwrap_or(DEFAULT_FONT_SIZE_PT)
}

/// The size of a paragraph's first run with text, else its end-of-paragraph size.
pub fn paragraph_font_size(paragraph: &Paragraph, default: f64) -> f64 {
    if let Some(size) = paragraph.runs.iter().find_map(|r| {
        (!r.text.is_empty())
            .then_some(r.properties.font_size)
            .flatten()
            .filter(|s| *s != 0.0)
    }) {
        return size;
    }
    paragraph
        .end_properties
        .as_ref()
        .and_then(|e| e.font_size)
        .filter(|s| *s != 0.0)
        .unwrap_or(default)
}

/// The first size a line's runs state.
pub fn line_font_size<'p>(runs: impl IntoIterator<Item = &'p RunProperties>, default: f64) -> f64 {
    runs.into_iter()
        .find_map(|p| p.font_size.filter(|v| *v != 0.0))
        .unwrap_or(default)
}

/// How high the lines of a paragraph are, and where in them the letters stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineHeights {
    /// In the height a text needs, each as high as the paragraph's largest run; one with nothing on
    /// it is drawn as high as the body's default size, and a baseline stands the descent of the
    /// line's tallest run above its foot (Word's, as docx2svg drew it).
    Paragraph,
    /// Each by what is on it, in the picture and in the height the text needs: PowerPoint's
    /// ([`super::line_box`]).
    Own,
}

impl LineHeights {
    /// How a text's line box is shared above and below its baseline.
    #[must_use]
    pub fn share(self) -> LineShare {
        match self {
            LineHeights::Paragraph => LineShare::Descender,
            LineHeights::Own => LineShare::Faces,
        }
    }
}

/// A paragraph's first line as white space is text to PowerPoint: its runs' text up to the
/// first line break (an empty segment of the run that breaks where nothing comes before).
pub(super) fn first_line_whitespace(paragraph: &Paragraph) -> Vec<DrawSegment> {
    let mut out = Vec::new();
    for (run, r) in paragraph.runs.iter().enumerate() {
        if r.text.is_empty() {
            continue;
        }
        let (head, newline) = match r.text.split_once('\n') {
            Some((head, _)) => (head, true),
            None => (r.text.as_str(), false),
        };
        if !head.is_empty() {
            out.push(DrawSegment {
                run,
                text: head.to_owned(),
            });
        }
        if newline {
            if out.is_empty() {
                out.push(DrawSegment {
                    run,
                    text: String::new(),
                });
            }
            break;
        }
    }
    out
}

/// `segments`, of a line that ends after a soft hyphen, as they are drawn: a hyphen in its place.
pub fn hyphenated(segments: &[DrawSegment]) -> Vec<DrawSegment> {
    let mut shown = segments.to_vec();
    if let Some(text) = shown.last_mut().map(|last| &mut last.text) {
        if text.ends_with(SOFT_HYPHEN) {
            text.pop();
            text.push('-');
        }
    }
    shown
}

/// A line is as tall as its tallest run, points: superscript and subscript at the size they are
/// set at, their shift not counted (`powerpoint/observations/text-superscript.json`: `alone-30000`).
pub fn line_natural_height<'p>(
    runs: impl IntoIterator<Item = &'p RunProperties>,
    default: f64,
    scale: f64,
    m: &dyn DrawingMeasure,
) -> f64 {
    let mut tallest = 0.0_f64;
    for p in runs {
        let size = p.line_size(size_or(p, default) * scale);
        tallest = tallest.max(size * m.line_height_ratio(faces(p)));
    }
    if tallest > 0.0 {
        tallest
    } else {
        default * scale * 1.2
    }
}

/// The descent of a line's tallest run, px.
pub fn line_descent<'p>(
    runs: impl IntoIterator<Item = &'p RunProperties>,
    default: f64,
    scale: f64,
    m: &dyn DrawingMeasure,
) -> f64 {
    let (mut tallest, mut descent) = (0.0, 0.0);
    for p in runs {
        let size = p.line_size(size_or(p, default) * scale);
        let f = faces(p);
        let height = size * m.line_height_ratio(f);
        if height > tallest {
            tallest = height;
            descent = height - size * m.ascender_ratio(f);
        }
    }
    descent * PX_PER_PT
}

/// Every run's properties, those without text too.
pub fn run_properties(paragraph: &Paragraph) -> impl Iterator<Item = &RunProperties> + Clone {
    paragraph.runs.iter().map(|r| &r.properties)
}

/// The descent of a paragraph's runs, or of its end-of-paragraph properties, px.
pub fn paragraph_descent(paragraph: &Paragraph, default: f64, scale: f64, m: &dyn DrawingMeasure) -> f64 {
    if !paragraph.runs.is_empty() {
        return line_descent(run_properties(paragraph), default, scale, m);
    }
    let empty = RunProperties::default();
    let end = paragraph.end_properties.as_ref().unwrap_or(&empty);
    line_descent([end], default, scale, m)
}

fn first_faces(paragraphs: &[Paragraph]) -> Option<&RunProperties> {
    paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .map(|r| &r.properties)
        .find(|p| p.font_family.is_some() || p.font_family_ea.is_some())
}

/// The line ratio of the first run naming a face.
pub fn default_line_ratio(paragraphs: &[Paragraph], m: &dyn DrawingMeasure) -> f64 {
    first_faces(paragraphs).map_or(1.2, |p| m.line_height_ratio(faces(p)))
}

/// The ascender ratio of the first run naming a face.
pub fn default_ascender_ratio(paragraphs: &[Paragraph], m: &dyn DrawingMeasure) -> f64 {
    first_faces(paragraphs).map_or(1.0, |p| m.ascender_ratio(faces(p)))
}

/// A paragraph's single-line height before its line spacing, points.
pub fn paragraph_natural_height(
    paragraph: &Paragraph,
    default: f64,
    scale: f64,
    ratio: f64,
    m: &dyn DrawingMeasure,
) -> f64 {
    let has_text = paragraph.runs.iter().any(|r| !r.text.is_empty());
    if let Some(size) = paragraph
        .end_properties
        .as_ref()
        .and_then(|e| e.font_size)
        .filter(|s| *s != 0.0)
    {
        if !has_text {
            return size * scale * ratio;
        }
    }
    let height = line_natural_height(run_properties(paragraph), default, scale, m);
    if height > 0.0 {
        height
    } else {
        default * scale * ratio
    }
}

/// `a:lnSpc` applied to a natural height, px.
pub fn line_height_px(paragraph: &Paragraph, natural_pt: f64, reduction: f64) -> f64 {
    match paragraph.properties.line_spacing {
        Some(Spacing::Points(v)) => (v / 100.0) * PX_PER_PT * (1.0 - reduction),
        Some(Spacing::Percent(v)) => natural_pt * PX_PER_PT * (v / 100_000.0).max(0.5) * (1.0 - reduction),
        None => natural_pt * PX_PER_PT * 1.0 * (1.0 - reduction),
    }
}

/// `a:spcBef` or `a:spcAft`, px.
pub fn spacing_px(spacing: Spacing, natural_pt: f64) -> f64 {
    match spacing {
        Spacing::Points(v) => (v / 100.0) * PX_PER_PT,
        Spacing::Percent(v) => natural_pt * (v / 100_000.0) * PX_PER_PT,
    }
}

/// How far below the top of the text the first baseline sits, px, under [`LineHeights::Paragraph`].
fn first_baseline_px(
    paragraph: &Paragraph,
    size_pt: f64,
    ascender: f64,
    reduction: f64,
    m: &dyn DrawingMeasure,
) -> f64 {
    let fonts = paragraph
        .runs
        .iter()
        .map(|r| &r.properties)
        .find(|p| p.font_family.is_some() || p.font_family_ea.is_some())
        .map(faces)
        .unwrap_or_default();
    let natural_pt = size_pt * m.line_height_ratio(fonts);
    let line_px = line_height_px(paragraph, natural_pt, reduction);
    let natural_px = natural_pt * PX_PER_PT;
    if natural_px <= 0.0 {
        return size_pt * ascender * PX_PER_PT;
    }
    let factor = line_px / natural_px;
    if factor > 1.0 {
        return 0.75 * line_px;
    }
    line_px - (natural_px - size_pt * ascender * PX_PER_PT)
}

/// How far below its top `line`, the first of the body `paragraphs`, has its baseline under
/// [`LineHeights::Paragraph`], px.
pub(super) fn first_ascent(
    paragraphs: &[Paragraph],
    line: &LaidLine,
    (default, scale): (f64, f64),
    reduction: f64,
    m: &dyn DrawingMeasure,
) -> f64 {
    let Some(first) = paragraphs.first() else {
        return 0.0;
    };
    let mut size = paragraph_font_size(first, default) * scale;
    // a first line of superscript or subscript alone stands as text of its size
    if let LineContent::Text { segments, .. } = &line.content {
        let mut runs = segment_properties(first, segments);
        if let Some(small) = runs
            .next()
            .filter(|p| p.raised().is_some() && runs.all(|p| p.raised().is_some()))
        {
            size = small.set_size(size);
        }
    }
    first_baseline_px(first, size, default_ascender_ratio(paragraphs, m), reduction, m)
}

/// Whether a paragraph has a bullet: a character, an automatic number or a picture.
pub fn has_bullet(paragraph: &Paragraph) -> bool {
    match &paragraph.properties.bullet {
        Some(Bullet::Char(c)) => !c.is_empty(),
        Some(Bullet::AutoNumber { .. } | Bullet::Picture { .. }) => true,
        Some(Bullet::None) | None => false,
    }
}

/// Where a paragraph's lines start, px from the left of `text_width` (its first line's and
/// the others'), and the widths they fill, by `rule`.
pub fn line_starts(paragraph: &Paragraph, text_width: f64, rule: FirstLine) -> ((f64, f64), LineWidths) {
    let props = &paragraph.properties;
    let margin = emu_to_px(props.margin_left.unwrap_or(0.0));
    let first = match rule {
        FirstLine::Indented if !has_bullet(paragraph) => (margin + emu_to_px(props.indent.unwrap_or(0.0))).max(0.0),
        FirstLine::Indented | FirstLine::Margin => margin,
    };
    (
        (first, margin),
        LineWidths {
            first: text_width - first,
            rest: text_width - margin,
        },
    )
}

/// How a body's paragraphs wrap: the application's rules and the body's default tab size
/// (`defTabSz`), px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wrapping {
    /// The rules.
    pub rules: LayoutRules,
    /// The default tab size, px.
    pub default_tab: f64,
}

/// Where a paragraph's tabs advance to, as PowerPoint advances them
/// (`powerpoint/observations/paragraph-indents.json`): its stated stops, then, on a first line
/// that starts left of the margin, the margin (passing the default grid's stops before it),
/// then the default grid from the text area's left. A stated stop that is not left-aligned
/// leaves the tab as wide as its glyph in wrapping (unmeasured).
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphTabs {
    /// The first line's start and the others', px from the text area's left.
    starts: (f64, f64),
    /// The stated stops, px from the text area's left, in order, and whether each is
    /// left-aligned.
    stops: Vec<(f64, bool)>,
    /// The margin, where the first line starts left of it.
    hang: Option<f64>,
    /// The default grid, px.
    grid: f64,
}

impl ParagraphTabs {
    /// `paragraph`'s, its lines starting at `starts` ([`line_starts`]).
    pub fn new(paragraph: &Paragraph, starts: (f64, f64), default_tab: f64) -> Self {
        let mut stops: Vec<(f64, bool)> = paragraph
            .properties
            .tab_stops
            .iter()
            .map(|t| (emu_to_px(t.position), !matches!(t.align.as_str(), "ctr" | "r" | "dec")))
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self {
            starts,
            stops,
            hang: (starts.0 < starts.1).then_some(starts.1),
            grid: if default_tab > 0.0 { default_tab } else { 1.0 },
        }
    }

    /// The margin a tab on the first line reaches before any default stop, where the first
    /// line starts in the hang; px from the text area's left.
    pub fn hang(&self) -> Option<f64> {
        self.hang
    }

    /// The stop after `x` px from the text area's left, `None` for one not left-aligned.
    fn after(&self, x: f64, first: bool) -> Option<f64> {
        let stated = self.stops.iter().copied().find(|(p, _)| *p > x + 0.01);
        let hang = self.hang.filter(|h| first && *h > x + 0.01);
        match (stated, hang) {
            (Some((p, _)), Some(h)) if h < p => Some(h),
            (Some((p, left)), _) => left.then_some(p),
            (None, Some(h)) => Some(h),
            (None, None) => Some(((x / self.grid).trunc() + 1.0) * self.grid),
        }
    }
}

impl TabStops for ParagraphTabs {
    fn next(&self, x: f64, first: bool) -> Option<f64> {
        let start = if first { self.starts.0 } else { self.starts.1 };
        self.after(start + x, first).map(|stop| stop - start)
    }
}

/// A paragraph wrapped to `widths` px as `wrapping` wraps it, its lines starting at
/// `starts` ([`line_starts`]), its runs at `scale` (a run with no size at `scaled_default`):
/// each line's segments, and the words broken by character.
pub fn wrap_paragraph(
    paragraph: &Paragraph,
    (starts, widths): ((f64, f64), LineWidths),
    wrapping: Wrapping,
    scaled_default: f64,
    scale: f64,
    m: &dyn DrawingMeasure,
) -> Wrapped {
    let hangs = wrapping.rules.hanging_punctuation && paragraph.properties.hanging_punct;
    let runs: Vec<DrawRun<'_>> = paragraph
        .runs
        .iter()
        .map(|r| DrawRun {
            text: &r.text,
            setting: setting(
                &r.properties,
                match r.properties.font_size {
                    Some(s) if s != 0.0 => s * scale,
                    _ => scaled_default,
                },
            ),
            hanging: if hangs {
                HangingMarks::of_language(r.properties.lang.as_deref(), r.properties.alt_lang.as_deref())
            } else {
                HangingMarks::None
            },
        })
        .collect();
    let tabs =
        (wrapping.rules.tabs == TabAdvance::Stops).then(|| ParagraphTabs::new(paragraph, starts, wrapping.default_tab));
    wrap_lines(
        &runs,
        widths,
        wrapping.rules.word_breaks,
        tabs.as_ref().map(|t| t as &dyn TabStops),
        m,
    )
}

/// `paragraph` broken into lines at its line breaks alone, as text that does not wrap is.
pub(super) fn unwrapped_lines(paragraph: &Paragraph) -> Wrapped {
    at_breaks(paragraph.runs.iter().map(|r| r.text.as_str()))
}

/// The height `paragraphs` take wrapped to `width`, px, as `wrapping` wraps them.
pub fn estimate_height(
    paragraphs: &[Paragraph],
    default: f64,
    wraps: bool,
    width: f64,
    spacing: (f64, f64),
    wrapping: Wrapping,
    m: &dyn DrawingMeasure,
) -> f64 {
    let place = (default, wraps, width, spacing);
    estimate_height_telling(paragraphs, place, wrapping, m, &mut Vec::new())
}

/// [`estimate_height`] at `(default, wraps, width, spacing)`, and in `broken` each word a line ends
/// inside, with its paragraph's index.
pub fn estimate_height_telling(
    paragraphs: &[Paragraph],
    (default, wraps, width, spacing): (f64, bool, f64, (f64, f64)),
    wrapping: Wrapping,
    m: &dyn DrawingMeasure,
    broken: &mut Vec<(usize, BrokenWord)>,
) -> f64 {
    let (_, scale) = spacing;
    height_of_lines(paragraphs, default, spacing, m, |index, paragraph, natural| {
        let has_text = paragraph.runs.iter().any(|r| !r.text.is_empty());
        let boxes = || LineBoxes {
            paragraph,
            default,
            scale,
            share: LineShare::default(), // (a line is as high whatever its share)
            measure: m,
        };
        let broken_up = wraps || wrapping.rules.unwrapped == Unwrapped::AtBreaks;
        if !(broken_up && has_text) {
            return vec![match wrapping.rules.line_heights {
                LineHeights::Own if has_text => boxes().single().height,
                _ => natural,
            }];
        }
        let wrapped = if wraps {
            let starts = line_starts(paragraph, width, wrapping.rules.first_line);
            wrap_paragraph(paragraph, starts, wrapping, default * scale, scale, m)
        } else {
            unwrapped_lines(paragraph)
        };
        let lines = match wrapping.rules.line_heights {
            LineHeights::Paragraph => vec![natural; wrapped.lines.len()],
            LineHeights::Own => boxes().wrapped(&wrapped).iter().map(|line| line.height).collect(),
        };
        broken.extend(wrapped.broken.into_iter().map(|(_, word)| (index, word)));
        lines
    })
}

/// The height `paragraphs` take, px, each on the lines whose natural heights `lines` gives for it, from
/// its index and its own ([`paragraph_natural_height`]): [`estimate_height`] of paragraphs that are
/// broken into lines already.
pub(super) fn height_of_lines(
    paragraphs: &[Paragraph],
    default: f64,
    (reduction, scale): (f64, f64),
    m: &dyn DrawingMeasure,
    mut lines: impl FnMut(usize, &Paragraph, f64) -> Vec<f64>,
) -> f64 {
    let mut total = 0.0;
    let ratio = default_line_ratio(paragraphs, m);
    let mut previous_after = 0.0;
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let natural = paragraph_natural_height(paragraph, default, scale, ratio, m);
        let lines = lines(index, paragraph, natural);
        // (lines alike multiplied, not added one by one: a sum rounds at each step)
        for alike in lines.chunk_by(|a, b| a == b) {
            let height = alike
                .first()
                .map_or(0.0, |line| line_height_px(paragraph, *line, reduction));
            total += alike.len() as f64 * height;
        }
        // (a percentage is of the line the space stands beside)
        let (first, last) = (lines.first().copied(), lines.last().copied());
        let (first, last) = (first.unwrap_or(natural), last.unwrap_or(natural));
        if index > 0 {
            total += previous_after + spacing_px(paragraph.properties.space_before, first);
        }
        previous_after = spacing_px(paragraph.properties.space_after, last);
    }
    total
}

/// A run's size under a stored `fontScale`: rounded to a whole point, half up.
fn scaled_size(size: f64, scale: f64) -> f64 {
    (size * scale + 0.5 + 1e-9).trunc().max(1.0)
}

/// `normAutofit` as PowerPoint draws a file it has not re-fitted: what it stores, applied.
pub fn stored_autofit(body: &TextBody, autofit: Autofit) -> Option<TextBody> {
    let props = &body.properties;
    if autofit != Autofit::Stored || props.auto_fit != "normAutofit" {
        return None;
    }
    let (scale, reduction) = (props.font_scale, props.line_reduction);
    if scale == 1.0 && reduction == 0.0 {
        return None;
    }
    let stated = body
        .paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .any(|r| r.properties.font_size.is_some_and(|s| s != 0.0));
    let sized = |p: &RunProperties| -> RunProperties {
        let mut out = p.clone();
        if scale == 1.0 {
            return out;
        }
        match p.font_size.filter(|s| *s != 0.0) {
            Some(s) => out.font_size = Some(scaled_size(s, scale)),
            None if !stated => out.font_size = Some(scaled_size(DEFAULT_FONT_SIZE_PT, scale)),
            None => {}
        }
        out
    };
    let mut out = body.clone();
    for paragraph in &mut out.paragraphs {
        for run in &mut paragraph.runs {
            run.properties = sized(&run.properties);
        }
        paragraph.end_properties = paragraph.end_properties.as_ref().map(sized);
        if reduction != 0.0 && !matches!(paragraph.properties.line_spacing, Some(Spacing::Points(_))) {
            let percent = match paragraph.properties.line_spacing {
                Some(Spacing::Percent(v)) => v,
                _ => 100_000.0,
            };
            paragraph.properties.line_spacing = Some(Spacing::Percent(percent - reduction * 100_000.0));
        }
    }
    out.properties.font_scale = 1.0;
    out.properties.line_reduction = 0.0;
    Some(out)
}

/// `normAutofit` fitted: shrink until the text fits, in a few passes.
pub fn shrink_to_fit(
    paragraphs: &[Paragraph],
    default: f64,
    scale: f64,
    reduction: f64,
    room: (f64, f64),
    wrapping: Wrapping,
    m: &dyn DrawingMeasure,
) -> f64 {
    let (width, height) = room;
    if height <= 0.0 {
        return scale;
    }
    let min_scale = scale * 0.1;
    let mut current = scale;
    for _ in 0..5 {
        let needed = estimate_height(paragraphs, default, true, width, (reduction, current), wrapping, m);
        if needed <= height {
            break;
        }
        current = (current * (height / needed)).max(min_scale);
        if current <= min_scale {
            break;
        }
    }
    current
}
