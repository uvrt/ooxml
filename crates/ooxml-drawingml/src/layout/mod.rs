//! Owns: a text body laid out in its frame, as data ([`TextLayout`]; ooxml-common's
//! `textbody`, whose layout and drawing were one pass): the frame turned for vertical text,
//! its insets; `normAutofit` stored ([`metrics::stored_autofit`]) or fitted; columns;
//! each paragraph's lines wrapped by the text engine's DrawingML rule set, placed by
//! alignment and indent, spaced, and its bullet (a character, an automatic number or a
//! picture), and how a justified line is spread ([`justify`]); the first baseline under the
//! body's anchor; and `spAutoFit`'s height ([`sp_autofit_needed`]). Under the application's
//! rules as data ([`LayoutRules`]).
//!
//! Must not: draw (the painter draws a [`TextLayout`]), choose the face a run or bullet is
//! drawn in, or measure a glyph (it measures through [`DrawingMeasure`]).

pub mod bullet;
pub mod capitals;
pub mod justify;
pub mod metrics;
pub mod stacked;
pub mod table;

use crate::drawable::{BodyProperties, Paragraph, RunProperties, TextBody, Transform};
use crate::units::{emu_to_px, px_to_emu, PX_PER_PT};
pub use bullet::AutoNumbers;
use bullet::{bullet_size_pt, bullet_text, is_picture, Counters};
pub use justify::{Justify, Spread};
pub use metrics::LineHeights;
use metrics::{
    default_ascender_ratio, default_font_size, default_line_ratio, estimate_height, estimate_height_telling,
    first_baseline_px, height_of_lines, hyphenated, line_descent, line_font_size, line_height_px, line_natural_height,
    line_starts, natural_heights, paragraph_descent, paragraph_font_size, paragraph_natural_height, run_properties,
    setting, shrink_to_fit, size_or, spacing_px, stored_autofit, wrap_paragraph, ParagraphTabs, Wrapping,
};
use ooxml_text::{BrokenWord, DrawSegment, DrawingMeasure, LineWidths, TabStops, WordBreaks};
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

/// How a body of more than one column (`numCol`) fills them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnFlow {
    /// Whole paragraphs, each column filled to its height before the next and the last
    /// taking what is left; the columns abut (no `spcCol`): 0.3.10's, Word's as docx2svg drew
    /// it.
    Paragraphs,
    /// Lines, as PowerPoint fills them (`powerpoint/observations/text-columns*.json`): the
    /// columns `spcCol` apart, each taking as many lines as fit its height or, where the text
    /// overflows them all, the lines shared out evenly -- `max(fit, ceil(lines / columns))`,
    /// the last the rest -- a paragraph broken between columns where it falls.
    Balanced,
}

/// How a `wordArtVert` body stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordArtVert {
    /// Turned a quarter, as `vert` (0.3.10's, Word's as docx2svg drew it).
    Turned,
    /// Its characters stacked upright ([`stacked`]), as PowerPoint lays it out.
    Stacked,
}

/// Where a paragraph's first line starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstLine {
    /// At the margin, as every other line (0.3.10's).
    Margin,
    /// Where it has no bullet, at the margin plus the indent (not left of the text box);
    /// with one, at the margin. PowerPoint's (`powerpoint/observations/
    /// paragraph-indents.json`): a hanging indent with `buNone` starts the first line in the
    /// hang, a positive one past the margin.
    Indented,
}

/// How far a tab on a line advances.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAdvance {
    /// As wide as its glyph, in wrapping (0.3.10's).
    Glyph,
    /// To the next stop ([`metrics::ParagraphTabs`]): PowerPoint's
    /// (`powerpoint/observations/paragraph-indents.json`).
    Stops,
}

/// The room a body anchored `ctr` is centred in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorRoom {
    /// The whole box, its insets aside (0.3.10's).
    Box,
    /// What the insets leave: PowerPoint's (`powerpoint/observations/text-anchor-insets.json`).
    /// Insets that cross leave no room, at their middle, for every anchor.
    Insets,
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
    /// Columns.
    pub columns: ColumnFlow,
    /// `wordArtVert`.
    pub word_art_vert: WordArtVert,
    /// Automatic numbers.
    pub auto_numbers: AutoNumbers,
    /// Where a paragraph's first line starts.
    pub first_line: FirstLine,
    /// Where a line may end inside a word.
    pub word_breaks: WordBreaks,
    /// How high a paragraph's lines are.
    pub line_heights: LineHeights,
    /// How far a tab advances in wrapping.
    pub tabs: TabAdvance,
    /// Whether punctuation may hang past a line's edge (`hangingPunct`, by the run's language).
    pub hanging_punctuation: bool,
    /// Whether `anchorCtr` centres the text across the box as a block.
    pub anchor_centre: bool,
    /// The room a body anchored `ctr` is centred in.
    pub anchor_room: AnchorRoom,
    /// Whether justified paragraphs are spread ([`justify`]).
    pub justify: Justify,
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

impl Dims {
    /// The top of a block of text `height` px high under `anchor` (`t`, `ctr` or `b`, as
    /// [`justify::vertical_anchor`] gives it); text taller than its room runs out of it both
    /// ways where centred.
    pub fn block_top(&self, anchor: &str, height: f64, room: AnchorRoom) -> f64 {
        let (mut top, mut end) = (self.top, self.height - self.bottom);
        if room == AnchorRoom::Insets && top > end {
            let middle = (top + end) / 2.0;
            (top, end) = (middle, middle);
        }
        match (anchor, room) {
            ("ctr", AnchorRoom::Insets) => top + (end - top - height) / 2.0,
            ("ctr", AnchorRoom::Box) => (self.height - height) / 2.0,
            ("b", AnchorRoom::Insets) => end - height,
            ("b", AnchorRoom::Box) => self.height - height - self.bottom,
            _ => top,
        }
    }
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
    /// Its height, px, `a:lnSpc` applied.
    pub height: f64,
    /// Its advance, px, without a bullet or indent: each segment's text measured whole at
    /// its run's size (the scale applied), boldness, faces and spacing, as ooxml-common's
    /// `MeasuredLine.width` (kerning within a segment included; the white space wrapping
    /// trims from a line's end left out). 0 for a blank line.
    pub width: f64,
    /// What it holds.
    pub content: LineContent,
    /// The stop a tab on it advances to before any other, px from the box's left: the
    /// margin, on a first line that starts in the hang ([`metrics::ParagraphTabs`]).
    pub tab_hang: Option<f64>,
    /// How a justified line's text after its last tab is spread ([`justify`]); `None` where
    /// it is not.
    pub spread: Option<Spread>,
    /// The word it ends inside, as typed, broken by character: no line was wide enough for it.
    pub broken: Option<BrokenWord>,
    /// It ends after a soft hyphen, which is drawn ([`hyphenated`]).
    pub hyphen: bool,
}

impl LaidLine {
    /// Its advance as drawn, px: [`width`](Self::width) and what its spread adds.
    pub fn drawn_width(&self) -> f64 {
        self.width + self.spread.map_or(0.0, |s| s.added)
    }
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
    /// How far its lines were moved across the box as a block, px (`anchorCtr`; 0 without):
    /// what its tab stops, measured from the box's left inset, move by with them.
    pub offset: f64,
}

/// A text body laid out in its frame.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout<'b> {
    /// The body laid out: its runs in capitals in the letters drawn ([`capitals`]: small
    /// capitals in parts), a stored `normAutofit` applied to its sizes and spacing.
    pub body: Cow<'b, TextBody>,
    /// Its paragraphs as typed, where `body` has other letters; else none.
    pub typed: Vec<Paragraph>,
    /// The frame's width and height, px, before turning.
    pub frame: (f64, f64),
    /// The columns with text (none for a body without text).
    pub columns: Vec<Column>,
    /// A `wordArtVert` body's characters stacked, under [`WordArtVert::Stacked`]: the layout
    /// its lines, overflow and fit are read from. `columns` then still holds the body turned,
    /// which the painter draws until it paints the stack (R3).
    pub stacked: Option<stacked::Stacked>,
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

    /// The text each line of its columns holds, as typed (`body` has the letters drawn): `""`
    /// for a blank line.
    #[must_use]
    pub fn typed_lines(&self) -> Vec<String> {
        let typed = if self.typed.is_empty() {
            &self.body.paragraphs
        } else {
            &self.typed
        };
        let lines = self.columns.iter().flat_map(|c| &c.lines);
        capitals::typed_lines(typed, &self.body.paragraphs, lines)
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
    let shown = capitals::drawn(text);
    let typed = match &shown {
        Cow::Owned(_) => text.paragraphs.clone(),
        Cow::Borrowed(_) => Vec::new(),
    };
    let body: Cow<'b, TextBody> = match stored_autofit(&shown, rules.autofit) {
        Some(stored) => Cow::Owned(stored),
        None => shown,
    };
    let size = (emu_to_px(frame.extent_width), emu_to_px(frame.extent_height));
    let mut columns = columns(&body, size, rules, m);
    if rules.anchor_centre && body.properties.anchor_centre {
        columns.iter_mut().for_each(centre_across);
    }
    if !typed.is_empty() {
        for line in columns.iter_mut().flat_map(|c| &mut c.lines) {
            if let Some(word) = &mut line.broken {
                capitals::type_word(&typed, line.paragraph, word);
            }
        }
    }
    let stacked = (rules.word_art_vert == WordArtVert::Stacked
        && body.properties.vert == "wordArtVert"
        && has_text(&body.paragraphs))
    .then(|| {
        let p = &body.properties;
        let d = Dims {
            width: size.0,
            height: size.1,
            left: emu_to_px(p.margin_left),
            right: emu_to_px(p.margin_right),
            top: emu_to_px(p.margin_top),
            bottom: emu_to_px(p.margin_bottom),
        };
        let mut stack = stacked::stack(&body, d, p.font_scale, m);
        if rules.anchor_centre && p.anchor_centre {
            stacked::centre_down(&mut stack);
        }
        stack
    });
    TextLayout {
        body,
        typed,
        frame: size,
        columns,
        stacked,
    }
}

/// `column` moved across its box as a block as wide as its widest line, to the middle of its
/// insets (`anchorCtr`, observations/text-anchorctr-horizontal.json): each line's alignment
/// within the block kept, the box itself unchanged ([`Column::offset`] says how far).
fn centre_across(column: &mut Column) {
    let edges = column.lines.iter().filter(|l| l.width > 0.0).map(|l| {
        let width = l.drawn_width();
        let left = match l.anchor {
            Anchor::Start => l.x,
            Anchor::Middle => l.x - width / 2.0,
            Anchor::End => l.x - width,
        };
        (left, left + width)
    });
    let (left, right) = edges.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (l, r)| {
        (a.min(l), b.max(r))
    });
    if !left.is_finite() {
        return;
    }
    let d = column.dims;
    let shift = d.left + (d.width - d.left - d.right - (right - left)) / 2.0 - left;
    for line in &mut column.lines {
        line.x += shift;
        line.tab_hang = line.tab_hang.map(|t| t + shift);
        if let LineContent::Text {
            bullet: Some(bullet), ..
        } = &mut line.content
        {
            bullet.x += shift;
        }
    }
    for picture in &mut column.pictures {
        picture.x += shift;
    }
    column.offset += shift;
}

fn columns(body: &TextBody, size: (f64, f64), rules: LayoutRules, m: &dyn DrawingMeasure) -> Vec<Column> {
    let props = &body.properties;
    let paragraphs = &body.paragraphs;
    if !has_text(paragraphs) {
        return Vec::new();
    }
    let mut counters = Counters::new(rules.auto_numbers);
    if !(props.columns > 1 && props.vert == "horz") {
        return column(body, 0..paragraphs.len(), props, size, rules, m, &mut counters)
            .into_iter()
            .collect();
    }
    if rules.columns == ColumnFlow::Balanced {
        return balanced(body, size, rules, m, &mut counters);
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
            Wrapping {
                rules,
                default_tab: emu_to_px(props.default_tab_size),
            },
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

/// A body of more than one column laid out as PowerPoint fills them ([`ColumnFlow::Balanced`]):
/// its lines laid out once at a column's width from the top, then shared out among the
/// columns ([`shares`]), each column's lines placed from its own top under the body's anchor.
fn balanced(
    body: &TextBody,
    size: (f64, f64),
    rules: LayoutRules,
    m: &dyn DrawingMeasure,
    counters: &mut Counters,
) -> Vec<Column> {
    let props = &body.properties;
    let d = dims(props, size.0, size.1);
    let count = props.columns.max(1);
    let n = count as f64;
    let gap = emu_to_px(props.column_spacing);
    let inner = d.width - d.left - d.right;
    let width = ((inner - (n - 1.0) * gap) / n).max(0.0);
    let whole_props = BodyProperties {
        columns: 1,
        anchor: "t".into(),
        margin_right: props.margin_right + px_to_emu(inner - width),
        ..props.clone()
    };
    let Some(whole) = column(body, 0..body.paragraphs.len(), &whole_props, size, rules, m, counters) else {
        return Vec::new();
    };
    let available = d.height - d.top - d.bottom;
    let place = Placing {
        whole: &whole,
        d,
        anchor: justify::vertical_anchor(&props.anchor, rules.justify),
        pitch: width + gap,
        count: n,
        room: rules.anchor_room,
    };
    shares(&whole, available, usize::try_from(count).unwrap_or(1))
        .into_iter()
        .enumerate()
        .map(|(c, range)| place.column(c, range))
        .collect()
}

/// A line's top below the first line's (its baseline less the first's), the text's height
/// past the last.
fn line_top(whole: &Column, i: usize) -> f64 {
    whole.lines.get(i).map_or(whole.text_height, |l| l.baseline)
}

/// The lines each of `count` columns takes from `whole`, a column `available` px high: as
/// many as fit, or its even share where they overflow, the last column the rest.
fn shares(whole: &Column, available: f64, count: usize) -> Vec<std::ops::Range<usize>> {
    let total = whole.lines.len();
    let target = total.div_ceil(count.max(1));
    let mut out = Vec::new();
    let mut first = 0;
    for c in 0..count {
        if first >= total {
            break;
        }
        let fit = (first..total)
            .take_while(|&j| line_top(whole, j + 1) - line_top(whole, first) <= available)
            .count();
        let end = if c + 1 == count {
            total
        } else {
            (first + fit.max(target)).min(total)
        };
        out.push(first..end);
        first = end;
    }
    out
}

/// What placing a balanced body's columns needs.
struct Placing<'w> {
    whole: &'w Column,
    d: Dims,
    anchor: &'w str,
    /// A column's width and the gap after it, px.
    pitch: f64,
    count: f64,
    room: AnchorRoom,
}

impl Placing<'_> {
    /// Column `c`: the whole's lines `range`, moved to it and to its top.
    fn column(&self, c: usize, range: std::ops::Range<usize>) -> Column {
        let (whole, d) = (self.whole, self.d);
        let shift = c as f64 * self.pitch;
        let base = line_top(whole, range.start);
        let height = line_top(whole, range.end) - base;
        let placed: Vec<LaidLine> = whole
            .lines
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let mut line = l.clone();
                line.x += shift;
                line.baseline -= base;
                if k == 0 {
                    line.dy = Dy::Zero;
                }
                if let LineContent::Text {
                    bullet: Some(bullet), ..
                } = &mut line.content
                {
                    bullet.x += shift;
                }
                line
            })
            .collect();
        let paragraphs = placed.first().map_or(0, |l| l.paragraph)..placed.last().map_or(0, |l| l.paragraph + 1);
        let pictures = whole
            .pictures
            .iter()
            .filter(|p| {
                whole
                    .lines
                    .iter()
                    .position(|l| l.paragraph == p.paragraph)
                    .is_some_and(|i| range.contains(&i))
            })
            .map(|p| PictureBullet {
                x: p.x + shift,
                baseline: p.baseline - base,
                ..p.clone()
            })
            .collect();
        let ascent = whole.y_start - d.block_top("t", 0.0, self.room);
        let y_start = d.block_top(self.anchor, height, self.room) + ascent;
        Column {
            dims: Dims {
                left: d.left + shift,
                right: d.right + (self.count - 1.0 - c as f64) * self.pitch,
                ..d
            },
            paragraphs,
            default_size: whole.default_size,
            scale: whole.scale,
            y_start,
            text_height: height,
            lines: placed,
            pictures,
            offset: 0.0,
        }
    }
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
    let wrapping = Wrapping {
        rules,
        default_tab: emu_to_px(props.default_tab_size),
    };
    let mut scale = props.font_scale;
    let reduction = props.line_reduction;
    if props.auto_fit == "normAutofit" && wraps && rules.autofit == Autofit::Fit {
        let room = (text_width, d.height - d.top - d.bottom);
        scale = shrink_to_fit(paragraphs, default, scale, reduction, room, wrapping, m);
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
        default_tab: wrapping.default_tab,
        wraps,
        sizes,
        rules,
        m,
        lines: Vec::new(),
        heights: Vec::new(),
        pictures: Vec::new(),
        baseline: 0.0,
        first_line: true,
        previous_descent: None,
    };
    let mut previous_after = 0.0;
    for (index, paragraph) in range.clone().zip(paragraphs) {
        previous_after = flow.paragraph(index, paragraph, previous_after, counters);
    }
    let mut heights = std::mem::take(&mut flow.heights).into_iter();
    let total = height_of_lines(paragraphs, default, (reduction, scale), m, |_, _, _| {
        heights.next().unwrap_or_default()
    });
    let anchor = justify::vertical_anchor(&props.anchor, rules.justify);
    let mut y_start = d.block_top(anchor, total, rules.anchor_room);
    if let Some(first) = paragraphs.first() {
        let mut size = paragraph_font_size(first, default) * scale;
        // a first line of superscript or subscript alone stands as text of its size
        let line = flow.lines.first().map(|l| &l.content);
        if let Some(LineContent::Text { segments, .. }) = line {
            let mut runs = segment_properties(first, segments);
            if let Some(small) = runs
                .next()
                .filter(|p| p.raised().is_some() && runs.all(|p| p.raised().is_some()))
            {
                size = small.set_size(size);
            }
        }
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
        offset: 0.0,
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
    /// The first line's x.
    first_x: f64,
    /// The first line's start and the others', px from the text area's left.
    starts: (f64, f64),
    /// The first line's [`LaidLine::tab_hang`].
    tab_hang: Option<f64>,
    x: f64,
    anchor: Anchor,
    bullet_x: f64,
    widths: LineWidths,
    bullet: Option<String>,
    picture: bool,
}

/// One column being laid out.
struct Flow<'m> {
    dims: Dims,
    text_width: f64,
    /// The body's default tab size, px.
    default_tab: f64,
    wraps: bool,
    sizes: Sizes,
    rules: LayoutRules,
    m: &'m dyn DrawingMeasure,
    lines: Vec<LaidLine>,
    /// Each paragraph's lines' natural heights, points, as the text's height counts them.
    heights: Vec<Vec<f64>>,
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

/// A line's advance, px: each segment's text measured whole at its run's size (`size *
/// scale`, the default where it states none) with its spacing, as ooxml-common's `_segment_width`.
fn line_width(paragraph: &Paragraph, segments: &[Segment], sizes: Sizes, m: &dyn DrawingMeasure) -> f64 {
    segments
        .iter()
        .filter_map(|s| Some((s, &paragraph.runs.get(s.run)?.properties)))
        .map(|(s, p)| setting(p, size_or(p, sizes.default) * sizes.scale).width(&s.text, m))
        .sum()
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

    fn push(
        &mut self,
        (index, paragraph): (usize, &Paragraph),
        (place, first): (&Place, bool),
        (dy, height): (Dy, f64),
        (content, spread): (LineContent, Option<Spread>),
    ) {
        self.baseline += dy.value();
        let width = match &content {
            LineContent::Blank => 0.0,
            LineContent::Text { segments, .. } => line_width(paragraph, segments, self.sizes, self.m),
        };
        self.lines.push(LaidLine {
            paragraph: index,
            x: if first { place.first_x } else { place.x },
            tab_hang: place.tab_hang.filter(|_| first),
            anchor: place.anchor,
            dy,
            baseline: self.baseline,
            height,
            width,
            content,
            spread,
            broken: None,
            hyphen: false,
        });
        self.first_line = false;
    }

    /// Lays one paragraph out; returns its space after.
    fn paragraph(&mut self, index: usize, paragraph: &Paragraph, previous_after: f64, counters: &mut Counters) -> f64 {
        let props = &paragraph.properties;
        let margin = emu_to_px(props.margin_left.unwrap_or(0.0));
        let indent = emu_to_px(props.indent.unwrap_or(0.0));
        let text_start = self.dims.left + margin;
        let (starts, widths) = line_starts(paragraph, self.text_width, self.rules.first_line);
        let first_start = starts.0;
        let has_text = paragraph.runs.iter().any(|r| !r.text.is_empty());
        let whitespace_is_text = self.rules.blank_paragraphs == BlankParagraphs::Text;
        let bullet = if has_text || !whitespace_is_text {
            bullet_text(props, counters)
        } else {
            None
        };
        let (x, anchor) = alignment(props.alignment.as_deref(), text_start, widths.rest, &self.dims);
        let (first_x, _) = alignment(
            props.alignment.as_deref(),
            self.dims.left + first_start,
            widths.first,
            &self.dims,
        );
        let tab_hang = (self.rules.tabs == TabAdvance::Stops)
            .then(|| ParagraphTabs::new(paragraph, starts, self.default_tab).hang())
            .flatten()
            .map(|hang| self.dims.left + hang);
        let place = Place {
            first_x,
            starts,
            tab_hang,
            x,
            anchor,
            bullet_x: text_start + indent,
            widths,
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
        if !(has_text && self.wraps) {
            self.heights.push(vec![natural]);
        }
        if !has_text {
            let height = line_height_px(paragraph, natural, self.sizes.reduction);
            let descent = paragraph_descent(paragraph, self.sizes.default, self.sizes.scale, m);
            let dy = self.dy(height, descent, gap);
            self.push(
                (index, paragraph),
                (&place, true),
                (dy, height),
                (LineContent::Blank, None),
            );
        } else if self.wraps {
            self.wrapped((index, natural), paragraph, &place, gap);
        } else {
            self.unwrapped(index, paragraph, &place, gap);
        }
        spacing_px(props.space_after, natural)
    }

    /// The heights a paragraph's lines count for in the text's height: `own`, or `natural` each.
    fn counted(&self, natural: f64, own: &[f64]) -> Vec<f64> {
        match self.rules.line_heights {
            LineHeights::Paragraph => vec![natural; own.len()],
            LineHeights::Own => own.to_vec(),
        }
    }

    fn wrapped(&mut self, (index, natural): (usize, f64), paragraph: &Paragraph, place: &Place, gap: f64) {
        let m = self.m;
        let sizes = self.sizes;
        let wrapping = Wrapping {
            rules: self.rules,
            default_tab: self.default_tab,
        };
        let mut wrapped = wrap_paragraph(
            paragraph,
            (place.starts, place.widths),
            wrapping,
            sizes.default * sizes.scale,
            sizes.scale,
            m,
        );
        let naturals = natural_heights(paragraph, &wrapped, sizes.default, sizes.scale, m);
        self.heights.push(self.counted(natural, &naturals));
        if self.rules.blank_paragraphs == BlankParagraphs::Text {
            if let Some(first) = wrapped.lines.first_mut().filter(|l| l.is_empty()) {
                *first = first_line_whitespace(paragraph);
            }
        }
        let props = &paragraph.properties;
        let tabs = (self.rules.tabs == TabAdvance::Stops)
            .then(|| ParagraphTabs::new(paragraph, place.starts, self.default_tab));
        let count = wrapped.lines.len();
        let above = self.lines.len();
        for (line_index, (segments, natural)) in wrapped.lines.into_iter().zip(naturals).enumerate() {
            let line_gap = if line_index == 0 { gap } else { 0.0 };
            if segments.is_empty() {
                let natural = match self.rules.line_heights {
                    LineHeights::Paragraph => sizes.default * sizes.scale * sizes.line_ratio,
                    LineHeights::Own => natural,
                };
                let height = line_height_px(paragraph, natural, sizes.reduction);
                let descent = paragraph_descent(paragraph, sizes.default, sizes.scale, m);
                let dy = self.dy(height, descent, line_gap);
                self.push(
                    (index, paragraph),
                    (place, line_index == 0),
                    (dy, height),
                    (LineContent::Blank, None),
                );
                continue;
            }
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
            let hyphenated = wrapped.hyphens.contains(&line_index).then(|| hyphenated(&segments));
            let shown = hyphenated.as_deref().unwrap_or(&segments);
            let spread = self.spread(paragraph, place, shown, (line_index, count), tabs.as_ref());
            self.push(
                (index, paragraph),
                (place, line_index == 0),
                (dy, height),
                (LineContent::Text { segments, bullet }, spread),
            );
            if let (Some(shown), Some(line)) = (hyphenated, self.lines.last_mut()) {
                (line.hyphen, line.width) = (true, line_width(paragraph, &shown, sizes, m));
            }
        }
        for (line, word) in wrapped.broken {
            if let Some(line) = self.lines.get_mut(above + line) {
                line.broken = Some(word);
            }
        }
    }

    /// A wrapped line's justification (`justify::spread`): `at` is the line's index and the
    /// paragraph's count of lines.
    fn spread(
        &self,
        paragraph: &Paragraph,
        place: &Place,
        segments: &[DrawSegment],
        (line_index, count): (usize, usize),
        tabs: Option<&ParagraphTabs>,
    ) -> Option<Spread> {
        let line = justify::Line {
            segments,
            first: line_index == 0,
            last: line_index + 1 == count,
            available: if line_index == 0 {
                place.widths.first
            } else {
                place.widths.rest
            },
        };
        let sizing = justify::Sizing {
            default: self.sizes.default,
            scale: self.sizes.scale,
        };
        let stops = tabs.map(|t| t as &dyn TabStops);
        justify::spread(paragraph, &line, self.rules.justify, stops, sizing, self.m)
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
        self.push(
            (index, paragraph),
            (place, true),
            (dy, height),
            (LineContent::Text { segments, bullet }, None),
        );
    }
}

/// The height, px, `spAutoFit` grows a box of `width` x `height` px to for `text`; `None`
/// where the text already fits or there is none.
pub fn sp_autofit_needed(
    text: &TextBody,
    width: f64,
    height: f64,
    rules: LayoutRules,
    m: &dyn DrawingMeasure,
) -> Option<f64> {
    sp_autofit_needed_telling(text, (width, height), rules, m, &mut Vec::new())
}

/// [`sp_autofit_needed`] of a box of `width` x `height` px, and in `broken` each word of `text`, as
/// typed, a line ends inside, with its paragraph's index.
pub fn sp_autofit_needed_telling(
    text: &TextBody,
    (width, height): (f64, f64),
    rules: LayoutRules,
    m: &dyn DrawingMeasure,
    broken: &mut Vec<(usize, BrokenWord)>,
) -> Option<f64> {
    let body = &text.properties;
    if !has_text(&text.paragraphs) {
        return None;
    }
    let typed = &text.paragraphs;
    let text = capitals::drawn(text);
    let told = broken.len();
    let d = dims(body, width, height);
    let full = d.width - d.left - d.right;
    let columns = body.columns.max(1);
    let column_width = if columns > 1 { full / columns as f64 } else { full };
    let mut needed = estimate_height_telling(
        &text.paragraphs,
        (
            default_font_size(&text.paragraphs),
            body.wrap != "none",
            column_width,
            (0.0, 1.0),
        ),
        Wrapping {
            rules,
            default_tab: emu_to_px(body.default_tab_size),
        },
        m,
        broken,
    );
    if matches!(text, Cow::Owned(_)) {
        for (paragraph, word) in broken.iter_mut().skip(told) {
            capitals::type_word(typed, *paragraph, word);
        }
    }
    if columns > 1 && body.vert == "horz" {
        needed /= columns as f64;
    }
    let required = needed + d.top + d.bottom;
    (required > d.height).then_some(required)
}

#[cfg(test)]
mod column_tests {
    use super::*;
    use crate::drawable::TextRun;
    use ooxml_text::{Faces, Style};

    /// Every character half an em wide, lines 1.2 ems.
    struct Even;

    impl DrawingMeasure for Even {
        fn width(&self, text: &str, size_pt: f64, _: Style, _: Faces<'_>) -> f64 {
            text.chars().count() as f64 * size_pt * 0.5 * crate::units::PX_PER_PT
        }
        fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            0.0
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            0.95
        }
    }

    const RULES: LayoutRules = LayoutRules {
        first_baseline: FirstBaseline::Box,
        autofit: Autofit::Stored,
        blank_paragraphs: BlankParagraphs::Text,
        columns: ColumnFlow::Balanced,
        word_art_vert: WordArtVert::Turned,
        auto_numbers: AutoNumbers::PowerPoint,
        first_line: FirstLine::Indented,
        word_breaks: WordBreaks::PowerPoint,
        line_heights: LineHeights::Own,
        tabs: TabAdvance::Stops,
        hanging_punctuation: true,
        anchor_centre: true,
        anchor_room: AnchorRoom::Insets,
        justify: Justify::Measured,
    };

    /// `items` one-line paragraphs in `columns` columns `gap` EMU apart, in a box four lines
    /// high: the lines each column takes and each column's left edge.
    fn laid(items: usize, columns: i64, gap: f64) -> (Vec<usize>, Vec<f64>) {
        let text = TextBody {
            paragraphs: (0..items)
                .map(|i| Paragraph {
                    runs: vec![TextRun {
                        text: format!("P{i}"),
                        properties: RunProperties {
                            font_size: Some(18.0),
                            ..RunProperties::default()
                        },
                    }],
                    ..Paragraph::default()
                })
                .collect(),
            properties: BodyProperties {
                columns,
                column_spacing: gap,
                auto_fit: "noAutofit".into(),
                ..BodyProperties::default()
            },
        };
        // four 28.8 px lines and a little: 130 px inside the insets
        let insets = emu_to_px(text.properties.margin_top + text.properties.margin_bottom);
        let frame = Transform {
            extent_width: px_to_emu(400.0),
            extent_height: px_to_emu(130.0 + insets),
            ..Transform::default()
        };
        let layout = lay_out(&text, &frame, RULES, &Even);
        (
            layout.columns.iter().map(|c| c.lines.len()).collect(),
            layout
                .columns
                .iter()
                .map(|c| (c.lines[0].x * 100.0).round() / 100.0)
                .collect(),
        )
    }

    /// One paragraph of `text` at 18 pt (9 pt a character) in a box 200 pt wide with no
    /// insets, `marL` 36 pt and `indent` -27 pt, with `bullet`: each line's x (pt) and text.
    fn hanging(text: &str, bullet: Option<crate::drawable::Bullet>, rules: LayoutRules) -> Vec<(f64, String)> {
        let pt = |v: f64| v * 12700.0;
        let body = TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: text.into(),
                    properties: RunProperties {
                        font_size: Some(18.0),
                        ..RunProperties::default()
                    },
                }],
                properties: crate::drawable::ParagraphProperties {
                    margin_left: Some(pt(36.0)),
                    indent: Some(pt(-27.0)),
                    bullet,
                    ..Default::default()
                },
                ..Paragraph::default()
            }],
            properties: BodyProperties {
                margin_left: 0.0,
                margin_right: 0.0,
                auto_fit: "noAutofit".into(),
                ..BodyProperties::default()
            },
        };
        let frame = Transform {
            extent_width: pt(200.0),
            extent_height: pt(200.0),
            ..Transform::default()
        };
        let layout = lay_out(&body, &frame, rules, &Even);
        layout.columns[0]
            .lines
            .iter()
            .map(|line| {
                let text = match &line.content {
                    LineContent::Text { segments, .. } => segments.iter().map(|s| s.text.as_str()).collect(),
                    LineContent::Blank => String::new(),
                };
                ((line.x / crate::units::PX_PER_PT * 100.0).round() / 100.0, text)
            })
            .collect()
    }

    /// `powerpoint/observations/paragraph-indents.json`: with no bullet the first line starts
    /// in the hang (marL + indent) and fills from there; with one, at marL.
    #[test]
    fn a_first_line_without_a_bullet_starts_at_the_indent() {
        // 200 pt: 191 from the hang (21 characters), 164 from the margin (18)
        let text = "aaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbb ccc";
        assert_eq!(
            hanging(text, Some(crate::drawable::Bullet::None), RULES),
            [
                (9.0, "aaaaaaaaaaaaaaaaaaaa".into()),
                (36.0, "bbbbbbbbbbbbbbbbb".into()),
                (36.0, "ccc".into())
            ]
        );
        let bulleted = hanging(text, Some(crate::drawable::Bullet::Char("•".into())), RULES);
        assert_eq!(bulleted.first().map(|l| l.0), Some(36.0));
        let margin = LayoutRules {
            first_line: FirstLine::Margin,
            ..RULES
        };
        assert_eq!(hanging(text, None, margin).first().map(|l| l.0), Some(36.0));
    }

    /// `paragraph-indents.json`: a tab on a first line in the hang advances to the margin
    /// (from 9 pt to 36), not by its glyph (9 pt).
    #[test]
    fn a_tab_in_the_hang_advances_to_the_margin() {
        let text = "\taaaaaaaaaaaaaaaa bb";
        let none = Some(crate::drawable::Bullet::None);
        assert_eq!(
            hanging(text, none.clone(), RULES),
            [(9.0, "\taaaaaaaaaaaaaaaa".into()), (36.0, "bb".into())]
        );
        let glyph = LayoutRules {
            tabs: TabAdvance::Glyph,
            ..RULES
        };
        assert_eq!(hanging(text, none, glyph).len(), 1);
    }

    /// `powerpoint/observations/text-columns-overflow.json`: a column takes the lines that fit,
    /// or its share of an overflow, the last the rest.
    #[test]
    fn columns_share_lines_as_powerpoint_shares_them() {
        let counts = |items, columns| laid(items, columns, 0.0).0;
        assert_eq!(counts(3, 2), [3]);
        assert_eq!(counts(6, 2), [4, 2]);
        assert_eq!(counts(7, 2), [4, 3]);
        assert_eq!(counts(9, 2), [5, 4]);
        assert_eq!(counts(10, 2), [5, 5]);
        assert_eq!(counts(13, 3), [5, 5, 3]);
        assert_eq!(counts(14, 3), [5, 5, 4]);
    }

    /// text-justify.json `anchor*`: `bodyPr@anchor` `just` and `dist` stand at the bottom, as `b`
    /// (not under ragged rules); the lines of a `just` paragraph but its last fill the width.
    #[test]
    fn justified_bodies_and_lines() {
        let body = |anchor: &str, algn: &str| TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: "aaaa bbbb cccc dddd eeee".into(),
                    properties: RunProperties {
                        font_size: Some(18.0),
                        ..RunProperties::default()
                    },
                }],
                properties: crate::drawable::ParagraphProperties {
                    alignment: Some(algn.into()),
                    ..Default::default()
                },
                ..Paragraph::default()
            }],
            properties: BodyProperties {
                anchor: anchor.into(),
                margin_left: 0.0,
                margin_right: 0.0,
                auto_fit: "noAutofit".into(),
                ..BodyProperties::default()
            },
        };
        // 120 pt wide: "aaaa bbbb cccc" (126 pt) does not fit; lines of two words (81 pt)
        let frame = Transform {
            extent_width: 120.0 * 12700.0,
            extent_height: 300.0 * 12700.0,
            ..Transform::default()
        };
        let start =
            |anchor: &str, rules: LayoutRules| lay_out(&body(anchor, "l"), &frame, rules, &Even).columns[0].y_start;
        let ragged = LayoutRules {
            justify: Justify::Ragged,
            ..RULES
        };
        for anchor in ["just", "dist"] {
            assert_eq!(start(anchor, RULES), start("b", RULES), "{anchor}");
            assert_eq!(start(anchor, ragged), start("t", RULES), "{anchor}");
        }
        let just = body("t", "just");
        let layout = lay_out(&just, &frame, RULES, &Even);
        let widths: Vec<f64> = layout.columns[0]
            .lines
            .iter()
            .map(|l| (l.drawn_width() * 0.75 * 100.0).round() / 100.0)
            .collect();
        assert_eq!(widths, [120.0, 120.0, 36.0]);
        let just = body("t", "just");
        let layout = lay_out(&just, &frame, ragged, &Even);
        assert!(layout.columns[0].lines.iter().all(|l| l.spread.is_none()));
    }

    /// `text-columns.json`: columns `(inner - (n - 1) spcCol) / n` wide, `spcCol` apart.
    #[test]
    fn columns_stand_spc_col_apart() {
        let (_, x) = laid(8, 2, px_to_emu(48.0));
        let left = emu_to_px(BodyProperties::default().margin_left);
        let inner = 400.0 - 2.0 * left;
        let width = (inner - 48.0) / 2.0;
        let round = |v: f64| (v * 100.0).round() / 100.0;
        assert_eq!(x, [round(left), round(left + width + 48.0)]);
    }

    /// `anchorCtr` moves the lines across a 200 pt box (insets 7.2 pt) as a block as wide as
    /// the widest line, each line's alignment kept within it: left-aligned "Short" and "A
    /// longer line" (45 and 117 pt at 9 pt a character) both start 41.5 pt in, as PowerPoint
    /// draws them (text-anchorctr-horizontal.json, box B: 7.2 + (185.6 - widest) / 2); centred
    /// lines stay where they were; rules that do not honour it leave the lines alone.
    #[test]
    fn anchor_ctr_centres_the_lines_as_a_block() {
        let lines = |algn: Option<&str>, centre: bool, rules: LayoutRules| -> Vec<f64> {
            let paragraph = |text: &str| Paragraph {
                runs: vec![TextRun {
                    text: text.into(),
                    properties: RunProperties {
                        font_size: Some(18.0),
                        ..RunProperties::default()
                    },
                }],
                properties: crate::drawable::ParagraphProperties {
                    alignment: algn.map(str::to_owned),
                    ..Default::default()
                },
                ..Paragraph::default()
            };
            let body = TextBody {
                paragraphs: vec![paragraph("Short"), paragraph("A longer line")],
                properties: BodyProperties {
                    anchor_centre: centre,
                    auto_fit: "noAutofit".into(),
                    ..BodyProperties::default()
                },
            };
            let frame = Transform {
                extent_width: 200.0 * 12700.0,
                extent_height: 200.0 * 12700.0,
                ..Transform::default()
            };
            let layout = lay_out(&body, &frame, rules, &Even);
            layout.columns[0]
                .lines
                .iter()
                .map(|l| (l.x * 0.75 * 100.0).round() / 100.0)
                .collect()
        };
        assert_eq!(lines(None, false, RULES), [7.2, 7.2]);
        for stated in ["just", "justLow", "dist", "thaiDist"] {
            // Each line starts at the left; a one-line paragraph's line is its last.
            assert_eq!(lines(Some(stated), false, RULES), [7.2, 7.2], "{stated}");
        }
        assert_eq!(lines(None, true, RULES), [41.5, 41.5]);
        // just-anchorctr: the block is as wide as its stretched lines; `dist` stretches a last
        // line across the box, so the block does not move.
        assert_eq!(lines(Some("dist"), true, RULES), [7.2, 7.2]);
        assert_eq!(lines(Some("just"), true, RULES), [41.5, 41.5]);
        assert_eq!(lines(Some("ctr"), true, RULES), lines(Some("ctr"), false, RULES));
        let unhonoured = LayoutRules {
            anchor_centre: false,
            ..RULES
        };
        assert_eq!(lines(None, true, unhonoured), [7.2, 7.2]);
    }
}
