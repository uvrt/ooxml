//! Owns: a text body laid out in its frame, as data ([`TextLayout`]; ooxml-common's
//! `textbody`, whose layout and drawing were one pass): the frame turned for vertical text,
//! its insets; `normAutofit` stored ([`metrics::stored_autofit`]) or fitted; columns;
//! each paragraph's lines wrapped by the text engine's DrawingML rule set, placed by
//! alignment and indent, spaced, and its bullet (a character, an automatic number or a
//! picture); the first baseline under the body's anchor; and `spAutoFit`'s height
//! ([`sp_autofit_needed`]). Under the application's rules as data ([`LayoutRules`]).
//!
//! Must not: draw (the painter draws a [`TextLayout`]), choose the face a run or bullet is
//! drawn in, or measure a glyph (it measures through [`DrawingMeasure`]).

pub mod bullet;
pub mod metrics;

use crate::drawable::{BodyProperties, Paragraph, RunProperties, TextBody, Transform};
use crate::units::{emu_to_px, px_to_emu, PX_PER_PT};
use bullet::{bullet_size_pt, bullet_text, is_picture, Counters};
use metrics::{
    default_ascender_ratio, default_font_size, default_line_ratio, estimate_height, first_baseline_px, line_descent,
    line_font_size, line_height_px, line_natural_height, paragraph_descent, paragraph_font_size,
    paragraph_natural_height, run_properties, shrink_to_fit, spacing_px, stored_autofit, wrap_paragraph,
};
use ooxml_text::{DrawSegment, DrawingMeasure};
use std::borrow::Cow;

/// Where a text body's first baseline stands at or below single spacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstBaseline {
    /// The measurer's ascent ratio, scaled with the line.
    Box,
    /// The spaced line box less the face's descent.
    Descent,
}

/// What a text body's autofit does when the file is drawn as it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofit {
    /// What the file stores, applied (PowerPoint's).
    Stored,
    /// Shrink or grow to fit (Word's, unmeasured).
    Fit,
}

/// What a paragraph that holds only white space is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlankParagraphs {
    /// Text: it is bulleted and numbered, and its first line holds the white space.
    Text,
    /// Empty.
    Empty,
}

/// The rules an application lays text out by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutRules {
    /// The first baseline.
    pub first_baseline: FirstBaseline,
    /// Autofit.
    pub autofit: Autofit,
    /// Blank paragraphs.
    pub blank_paragraphs: BlankParagraphs,
}

/// A line's advance from the baseline before it, as written: `0` on the first line, else
/// two decimals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dy {
    /// `0`.
    Zero,
    /// A step, written with two decimals.
    Step(f64),
}

impl Dy {
    /// The value written, read back.
    pub fn value(self) -> f64 {
        match self {
            Dy::Zero => 0.0,
            Dy::Step(v) => format!("{v:.2}").parse().unwrap_or(0.0),
        }
    }
}

/// The text box's dimensions and insets, px, turned for vertical text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dims {
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Left inset.
    pub left: f64,
    /// Right inset.
    pub right: f64,
    /// Top inset.
    pub top: f64,
    /// Bottom inset.
    pub bottom: f64,
}

/// Whether `vert` turns the text a quarter clockwise.
pub fn vertical(vert: &str) -> bool {
    matches!(vert, "vert" | "eaVert" | "wordArtVert" | "mongolianVert")
}

/// The box `width` x `height` px with `body`'s insets, turned for vertical text.
pub fn dims(body: &BodyProperties, width: f64, height: f64) -> Dims {
    let px = emu_to_px;
    if vertical(&body.vert) {
        return Dims {
            width: height,
            height: width,
            left: px(body.margin_top),
            right: px(body.margin_bottom),
            top: px(body.margin_right),
            bottom: px(body.margin_left),
        };
    }
    if body.vert == "vert270" {
        return Dims {
            width: height,
            height: width,
            left: px(body.margin_bottom),
            right: px(body.margin_top),
            top: px(body.margin_left),
            bottom: px(body.margin_right),
        };
    }
    Dims {
        width,
        height,
        left: px(body.margin_left),
        right: px(body.margin_right),
        top: px(body.margin_top),
        bottom: px(body.margin_bottom),
    }
}

/// Where a line's anchor point is: its start, middle or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// The line starts at `x`.
    Start,
    /// The line is centred on `x`.
    Middle,
    /// The line ends at `x`.
    End,
}

impl Anchor {
    /// SVG's `text-anchor` for it.
    pub fn svg(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }
}

/// A run's text on a line: the run's index in its paragraph, and the text.
pub type Segment = DrawSegment;

/// A character or number bullet on a paragraph's first line.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidBullet {
    /// Its text.
    pub text: String,
    /// Its left edge, px.
    pub x: f64,
    /// The size of the text it leads, points (its own size is a share of it).
    pub text_size: f64,
    /// The run whose face and colour it takes where it states none (`None`: no run).
    pub first_run: Option<usize>,
}

/// A picture bullet.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureBullet {
    /// The paragraph it leads.
    pub paragraph: usize,
    /// Its left edge, px.
    pub x: f64,
    /// The baseline it sits on, below the column's first.
    pub baseline: f64,
    /// Its size, px.
    pub size: f64,
}

/// What a line holds.
#[derive(Debug, Clone, PartialEq)]
pub enum LineContent {
    /// Nothing: a paragraph or line without text, a line's height of space.
    Blank,
    /// Text: its segments, and the bullet that leads it.
    Text {
        /// The segments.
        segments: Vec<Segment>,
        /// The bullet.
        bullet: Option<LaidBullet>,
    },
}

/// One laid-out line.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidLine {
    /// The paragraph's index in the body.
    pub paragraph: usize,
    /// Its anchor point, px from the box's left.
    pub x: f64,
    /// How the line stands on it.
    pub anchor: Anchor,
    /// Its advance from the line before.
    pub dy: Dy,
    /// Its baseline below the column's first, px.
    pub baseline: f64,
    /// What it holds.
    pub content: LineContent,
}

/// A column of a body: its paragraphs' lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// The box, turned for vertical text, with this column's insets.
    pub dims: Dims,
    /// The paragraphs it holds, by index in the body.
    pub paragraphs: std::ops::Range<usize>,
    /// The size a run that states none takes, points, before the scale.
    pub default_size: f64,
    /// The scale its sizes were multiplied by (a fitted `normAutofit`'s; else the body's).
    pub scale: f64,
    /// The first baseline, px below the box's top.
    pub y_start: f64,
    /// The height its lines and the spacing between paragraphs take, px.
    pub text_height: f64,
    /// Its lines, in order.
    pub lines: Vec<LaidLine>,
    /// Its picture bullets, in order.
    pub pictures: Vec<PictureBullet>,
}

/// A text body laid out in its frame.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout<'b> {
    /// The body laid out: a stored `normAutofit` applied to its sizes and spacing.
    pub body: Cow<'b, TextBody>,
    /// The frame's width and height, px, before turning.
    pub frame: (f64, f64),
    /// The columns with text (none for a body without text).
    pub columns: Vec<Column>,
}

impl TextLayout<'_> {
    /// Paragraph `index` of the body.
    pub fn paragraph(&self, index: usize) -> Option<&Paragraph> {
        self.body.paragraphs.get(index)
    }

    /// The properties of run `run` of paragraph `paragraph`.
    pub fn run(&self, paragraph: usize, run: usize) -> Option<&RunProperties> {
        self.paragraph(paragraph)
            .and_then(|p| p.runs.get(run))
            .map(|r| &r.properties)
    }
}

fn has_text(paragraphs: &[Paragraph]) -> bool {
    paragraphs.iter().flat_map(|p| &p.runs).any(|r| !r.text.is_empty())
}

/// `text` laid out in `frame` (EMU; the text rectangle, unscaled out of any group) under
/// `rules`, measured by `m`.
pub fn lay_out<'b>(
    text: &'b TextBody,
    frame: &Transform,
    rules: LayoutRules,
    m: &dyn DrawingMeasure,
) -> TextLayout<'b> {
    let body: Cow<'b, TextBody> = match stored_autofit(text, rules.autofit) {
        Some(stored) => Cow::Owned(stored),
        None => Cow::Borrowed(text),
    };
    let size = (emu_to_px(frame.extent_width), emu_to_px(frame.extent_height));
    let columns = columns(&body, size, rules, m);
    TextLayout {
        body,
        frame: size,
        columns,
    }
}

fn columns(body: &TextBody, size: (f64, f64), rules: LayoutRules, m: &dyn DrawingMeasure) -> Vec<Column> {
    let props = &body.properties;
    let paragraphs = &body.paragraphs;
    if !has_text(paragraphs) {
        return Vec::new();
    }
    let mut counters = Counters::new();
    if !(props.columns > 1 && props.vert == "horz") {
        return column(body, 0..paragraphs.len(), props, size, rules, m, &mut counters)
            .into_iter()
            .collect();
    }
    let default_size = default_font_size(paragraphs);
    let columns = props.columns.max(1);
    let d = dims(props, size.0, size.1);
    let column_width = (d.width - d.left - d.right) / columns as f64;
    let available = d.height - d.top - d.bottom;
    let wraps = props.wrap != "none";
    // Each column's paragraphs, as (first, one past the last).
    let mut groups: Vec<(usize, usize)> = vec![(0, 0)];
    let mut used = 0.0;
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let height = estimate_height(
            std::slice::from_ref(paragraph),
            default_size,
            wraps,
            column_width,
            (props.line_reduction, props.font_scale),
            m,
        );
        let full = groups.last().is_some_and(|g| g.1 > g.0);
        if full && used + height > available && (groups.len() as i64) < columns {
            groups.push((index, index));
            used = 0.0;
        }
        if let Some(g) = groups.last_mut() {
            g.1 = index + 1;
        }
        used += height;
    }
    let mut out = Vec::new();
    for (index, (first, end)) in groups.into_iter().enumerate() {
        if end == first {
            continue;
        }
        let at = index as f64;
        let column_props = BodyProperties {
            columns: 1,
            margin_left: props.margin_left + px_to_emu(at * column_width),
            margin_right: props.margin_right + px_to_emu((columns as f64 - 1.0 - at) * column_width),
            ..props.clone()
        };
        out.extend(column(body, first..end, &column_props, size, rules, m, &mut counters));
    }
    out
}

/// The paragraphs `range` of `body` laid out as one column with `props`; `None` without text.
fn column(
    body: &TextBody,
    range: std::ops::Range<usize>,
    props: &BodyProperties,
    size: (f64, f64),
    rules: LayoutRules,
    m: &dyn DrawingMeasure,
    counters: &mut Counters,
) -> Option<Column> {
    let paragraphs = body.paragraphs.get(range.clone())?;
    if !has_text(paragraphs) {
        return None;
    }
    let d = dims(props, size.0, size.1);
    let full = d.width - d.left - d.right;
    let columns = props.columns.max(1);
    let text_width = if columns > 1 { full / columns as f64 } else { full };
    let default = default_font_size(paragraphs);
    let wraps = props.wrap != "none";
    let mut scale = props.font_scale;
    let reduction = props.line_reduction;
    if props.auto_fit == "normAutofit" && wraps && rules.autofit == Autofit::Fit {
        let room = (text_width, d.height - d.top - d.bottom);
        scale = shrink_to_fit(paragraphs, default, scale, reduction, room, m);
    }
    let sizes = Sizes {
        default,
        scale,
        reduction,
        line_ratio: default_line_ratio(paragraphs, m),
    };
    let ascender = default_ascender_ratio(paragraphs, m);
    let mut flow = Flow {
        dims: d,
        text_width,
        wraps,
        sizes,
        rules,
        m,
        lines: Vec::new(),
        pictures: Vec::new(),
        baseline: 0.0,
        first_line: true,
        previous_descent: None,
    };
    let mut previous_after = 0.0;
    for (index, paragraph) in range.clone().zip(paragraphs) {
        previous_after = flow.paragraph(index, paragraph, previous_after, counters);
    }
    let total = estimate_height(paragraphs, default, wraps, text_width, (reduction, scale), m);
    let mut y_start = d.top;
    if props.anchor == "ctr" {
        y_start = (d.height - total) / 2.0;
    } else if props.anchor == "b" {
        y_start = d.height - total - d.bottom;
    }
    if let Some(first) = paragraphs.first() {
        let size = paragraph_font_size(first, default) * scale;
        y_start += first_baseline_px(first, size, ascender, reduction, rules.first_baseline, m);
    }
    Some(Column {
        dims: d,
        paragraphs: range,
        default_size: default,
        scale,
        y_start,
        text_height: total,
        lines: flow.lines,
        pictures: flow.pictures,
    })
}

/// The body's sizes as a paragraph is laid out with them.
#[derive(Clone, Copy)]
struct Sizes {
    default: f64,
    scale: f64,
    reduction: f64,
    line_ratio: f64,
}

/// A paragraph's horizontal placement and what leads its first line.
struct Place {
    x: f64,
    anchor: Anchor,
    bullet_x: f64,
    width: f64,
    bullet: Option<String>,
    picture: bool,
}

/// One column being laid out.
struct Flow<'m> {
    dims: Dims,
    text_width: f64,
    wraps: bool,
    sizes: Sizes,
    rules: LayoutRules,
    m: &'m dyn DrawingMeasure,
    lines: Vec<LaidLine>,
    pictures: Vec<PictureBullet>,
    baseline: f64,
    first_line: bool,
    previous_descent: Option<f64>,
}

fn alignment(alignment: Option<&str>, left: f64, width: f64, d: &Dims) -> (f64, Anchor) {
    match alignment {
        Some("ctr") => (left + width / 2.0, Anchor::Middle),
        Some("r") => (d.width - d.right, Anchor::End),
        _ => (left, Anchor::Start),
    }
}

/// A paragraph's first line as white space is text to PowerPoint: its runs' text up to the
/// first line break (an empty segment of the run that breaks where nothing comes before).
fn first_line_whitespace(paragraph: &Paragraph) -> Vec<Segment> {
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
            out.push(Segment {
                run,
                text: head.to_owned(),
            });
        }
        if newline {
            if out.is_empty() {
                out.push(Segment {
                    run,
                    text: String::new(),
                });
            }
            break;
        }
    }
    out
}

fn segment_properties<'p>(
    paragraph: &'p Paragraph,
    segments: &'p [Segment],
) -> impl Iterator<Item = &'p RunProperties> {
    segments
        .iter()
        .filter_map(|s| paragraph.runs.get(s.run).map(|r| &r.properties))
}

impl Flow<'_> {
    fn dy(&mut self, height: f64, descent: f64, gap: f64) -> Dy {
        let mut height = height;
        if let (FirstBaseline::Descent, Some(previous)) = (self.rules.first_baseline, self.previous_descent) {
            height += previous - descent;
        }
        self.previous_descent = Some(descent);
        if self.first_line {
            Dy::Zero
        } else {
            Dy::Step(height + gap)
        }
    }

    fn push(&mut self, paragraph: usize, place: &Place, dy: Dy, content: LineContent) {
        self.baseline += dy.value();
        self.lines.push(LaidLine {
            paragraph,
            x: place.x,
            anchor: place.anchor,
            dy,
            baseline: self.baseline,
            content,
        });
        self.first_line = false;
    }

    /// Lays one paragraph out; returns its space after.
    fn paragraph(&mut self, index: usize, paragraph: &Paragraph, previous_after: f64, counters: &mut Counters) -> f64 {
        let props = &paragraph.properties;
        let margin = emu_to_px(props.margin_left.unwrap_or(0.0));
        let indent = emu_to_px(props.indent.unwrap_or(0.0));
        let text_start = self.dims.left + margin;
        let width = self.text_width - margin;
        let has_text = paragraph.runs.iter().any(|r| !r.text.is_empty());
        let whitespace_is_text = self.rules.blank_paragraphs == BlankParagraphs::Text;
        let bullet = if has_text || !whitespace_is_text {
            bullet_text(props, counters)
        } else {
            None
        };
        let (x, anchor) = alignment(props.alignment.as_deref(), text_start, width, &self.dims);
        let place = Place {
            x,
            anchor,
            bullet_x: text_start + indent,
            width,
            bullet: bullet.filter(|b| !b.is_empty()),
            picture: is_picture(props),
        };
        let m = self.m;
        let natural = paragraph_natural_height(
            paragraph,
            self.sizes.default,
            self.sizes.scale,
            self.sizes.line_ratio,
            m,
        );
        let gap = previous_after + spacing_px(props.space_before, natural);
        if !has_text {
            let height = line_height_px(paragraph, natural, self.sizes.reduction);
            let descent = paragraph_descent(paragraph, self.sizes.default, self.sizes.scale, m);
            let dy = self.dy(height, descent, gap);
            self.push(index, &place, dy, LineContent::Blank);
        } else if self.wraps {
            self.wrapped(index, paragraph, &place, gap);
        } else {
            self.unwrapped(index, paragraph, &place, gap);
        }
        spacing_px(props.space_after, natural)
    }

    fn wrapped(&mut self, index: usize, paragraph: &Paragraph, place: &Place, gap: f64) {
        let m = self.m;
        let sizes = self.sizes;
        let mut lines = wrap_paragraph(paragraph, place.width, sizes.default * sizes.scale, sizes.scale, m);
        if self.rules.blank_paragraphs == BlankParagraphs::Text {
            if let Some(first) = lines.first_mut().filter(|l| l.is_empty()) {
                *first = first_line_whitespace(paragraph);
            }
        }
        let props = &paragraph.properties;
        for (line_index, segments) in lines.into_iter().enumerate() {
            let line_gap = if line_index == 0 { gap } else { 0.0 };
            if segments.is_empty() {
                let height = line_height_px(
                    paragraph,
                    sizes.default * sizes.scale * sizes.line_ratio,
                    sizes.reduction,
                );
                let descent = paragraph_descent(paragraph, sizes.default, sizes.scale, m);
                let dy = self.dy(height, descent, line_gap);
                self.push(index, place, dy, LineContent::Blank);
                continue;
            }
            let natural = line_natural_height(segment_properties(paragraph, &segments), sizes.default, sizes.scale, m);
            let height = line_height_px(paragraph, natural, sizes.reduction);
            let descent = line_descent(segment_properties(paragraph, &segments), sizes.default, sizes.scale, m);
            let dy = self.dy(height, descent, line_gap);
            let size = line_font_size(segment_properties(paragraph, &segments), sizes.default) * sizes.scale;
            let bullet = match (line_index, place.bullet.as_ref(), segments.first()) {
                (0, Some(text), Some(first)) => Some(LaidBullet {
                    text: text.clone(),
                    x: place.bullet_x,
                    text_size: size,
                    first_run: Some(first.run),
                }),
                _ => {
                    if line_index == 0 && place.picture {
                        self.picture(index, place.bullet_x, dy, bullet_size_pt(props, size));
                    }
                    None
                }
            };
            self.push(index, place, dy, LineContent::Text { segments, bullet });
        }
    }

    fn picture(&mut self, paragraph: usize, x: f64, dy: Dy, size_pt: f64) {
        self.pictures.push(PictureBullet {
            paragraph,
            x,
            baseline: self.baseline + dy.value(),
            size: size_pt * PX_PER_PT,
        });
    }

    fn unwrapped(&mut self, index: usize, paragraph: &Paragraph, place: &Place, gap: f64) {
        let m = self.m;
        let sizes = self.sizes;
        let natural = line_natural_height(run_properties(paragraph), sizes.default, sizes.scale, m);
        let height = line_height_px(paragraph, natural, sizes.reduction);
        let descent = line_descent(run_properties(paragraph), sizes.default, sizes.scale, m);
        let dy = self.dy(height, descent, gap);
        let props = &paragraph.properties;
        let first_run = paragraph.runs.iter().position(|r| !r.text.is_empty());
        let size = first_run
            .and_then(|r| paragraph.runs.get(r))
            .and_then(|r| r.properties.font_size)
            .filter(|s| *s != 0.0)
            .unwrap_or(sizes.default)
            * sizes.scale;
        let bullet = place.bullet.as_ref().map(|text| LaidBullet {
            text: text.clone(),
            x: place.bullet_x,
            text_size: size,
            first_run,
        });
        if place.picture {
            self.picture(index, place.bullet_x, dy, bullet_size_pt(props, size));
        }
        let segments: Vec<Segment> = paragraph
            .runs
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.text.is_empty())
            .map(|(run, r)| Segment {
                run,
                text: r.text.clone(),
            })
            .collect();
        self.push(index, place, dy, LineContent::Text { segments, bullet });
    }
}

/// The height, px, `spAutoFit` grows a box of `width` x `height` px to for `text`; `None`
/// where the text already fits or there is none.
pub fn sp_autofit_needed(text: &TextBody, width: f64, height: f64, m: &dyn DrawingMeasure) -> Option<f64> {
    let body = &text.properties;
    if !has_text(&text.paragraphs) {
        return None;
    }
    let d = dims(body, width, height);
    let full = d.width - d.left - d.right;
    let columns = body.columns.max(1);
    let column_width = if columns > 1 { full / columns as f64 } else { full };
    let mut needed = estimate_height(
        &text.paragraphs,
        default_font_size(&text.paragraphs),
        body.wrap != "none",
        column_width,
        (0.0, 1.0),
        m,
    );
    if columns > 1 && body.vert == "horz" {
        needed /= columns as f64;
    }
    let required = needed + d.top + d.bottom;
    (required > d.height).then_some(required)
}
