//! Owns: a slide's checks after an edit, measured (pptx-agent 0.1's `fit.slide_report` and
//! `Slide.empty_placeholders`): each text body's fit in its frame ([`FitFacts`]: the height
//! it needs and has, its lines per paragraph, the allowance of the last line box, how close
//! a line comes to wrapping, the words cut in two), and the slide's problems ([`Problem`]): text taller than its
//! frame, shapes that collide (a shape over a placeholder holding something, two shapes'
//! text, a line, a drawn outline or a filled form's edge through text, anything over the text of a
//! table's cells, a shape that hides another's text), shapes drawn past the slide's edge (a table's rows past its
//! bottom, with how many fit); the shapes over a text its layout or master draws ([`OnTemplate`]);
//! and the placeholders that hold nothing ([`empty_placeholders`]).
//!
//! Shapes are named by their index path in the slide's shape tree; lengths are EMU.
//!
//! Must not: measure (the caller's measure, through the fitting), name a shape by its id,
//! or say what a reply carries (the tool layer's).

use crate::fit::{fit_bodies_and_tables, fit_slide_bodies, Broken, Fitting, TableFit, TextFit};
use crate::items::{items_of, tallest_line, Item, ItemKind, Rect};
use crate::resolve::geometry::length_inside;
use crate::resolve::{Kind, Layer, ResolvedSlide, SheetContext};
use crate::room::{text_room, Height, NoRoom, Room};
use forms::Forms;
pub use forms::{OnTemplate, OverCells};
use ooxml_drawingml::layout::{dims, LineContent};
use ooxml_drawingml::tree::Node;
use ooxml_drawingml::units::px_to_emu;

/// Below this (EMU, about 0.1 pt) a difference is measurement noise, not a problem.
pub const TOLERANCE: f64 = 1270.0;
/// How close (EMU) a line may come to its frame's right edge before PowerPoint might break
/// it where this measurement does not: 0.16 pt.
pub const WRAP_MARGIN: i64 = 2032;
/// A line crossing less of a text area than this (EMU, a point) only touches it; two text
/// regions overlapping less than this either way only touch.
pub const CROSSING: f64 = 12700.0;
/// The placeholder types PowerPoint fills itself (Insert > Header & Footer): never empty.
const FILLED_BY_POWERPOINT: [&str; 4] = ["dt", "ftr", "sldNum", "hdr"];

/// How a text body is fitted to its shape: `a:bodyPr`'s autofit, as it applies (its own or
/// inherited).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofit {
    /// No autofit: the text may overflow.
    None,
    /// `normAutofit`: the text shrinks.
    Normal,
    /// `spAutoFit`: the shape grows.
    Shape,
}

impl Autofit {
    /// 0.1's name: `none`, `normal`, `shape`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Autofit::None => "none",
            Autofit::Normal => "normal",
            Autofit::Shape => "shape",
        }
    }
}

/// How a shape's text fits its frame, as PowerPoint draws it (0.1's `TextFit`), EMU.
#[derive(Debug, Clone, PartialEq)]
pub struct FitFacts {
    /// The height the text takes: its lines, the spacing between paragraphs and the
    /// frame's top and bottom insets (0 without text).
    pub needed: i64,
    /// The height of the frame's text area.
    pub available: i64,
    /// How much more is needed than there is (0 when nothing).
    pub overflow: i64,
    /// How far `needed` may pass `available` with the text still drawn inside: the empty
    /// bottom of the last line box, a fifth of the tallest line, never under
    /// [`TOLERANCE`].
    pub slack: i64,
    /// How many lines each paragraph wraps to (0 for one without text).
    pub lines: Vec<usize>,
    /// The least room any line with text leaves before the right edge of its text area;
    /// `None` where the frame does not wrap or holds no text.
    pub margin_to_wrap: Option<i64>,
    /// The same of the lines that do not end inside a word: one that does is as full as it gets.
    pub margin_to_break: Option<i64>,
    /// The words cut in two because no line is wide enough for them.
    pub broken: Vec<Broken>,
    /// The autofit that applies.
    pub autofit: Autofit,
    /// Where the text overflows: how much of it fits, or why no number is told.
    pub room: Option<Result<Room, NoRoom>>,
}

impl FitFacts {
    /// Whether the text overflows: past its frame by more than the allowance.
    #[must_use]
    pub fn overflows(&self) -> bool {
        self.overflow > self.slack
    }

    /// Whether some line is within [`WRAP_MARGIN`] of wrapping.
    #[must_use]
    pub fn near_wrap(&self) -> bool {
        self.margin_to_break.is_some_and(|m| m < WRAP_MARGIN)
    }
}

/// How two shapes collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    /// The shape's bounds (its text where it shows) cross what a placeholder holding
    /// something shows; the amount is the area, EMU².
    Placeholder,
    /// Two shapes' text overlaps; the amount is the area, EMU².
    Text,
    /// A shape in front hides letters of another's text, where that is told as nothing else; the
    /// amount is their area, EMU².
    Hidden,
    /// A line or connector crosses another shape's text area, or the outline of any other form
    /// without a fill its letters; the amount is its length inside, EMU.
    Line,
    /// The edge of a filled shape runs through another shape's letters, which lie half on it and
    /// half off; the amount is the edge's length inside them, EMU.
    Edge,
    /// A text that begins on a filled shape runs past it, over what that stands on, where its edge
    /// is not told as [`Overlap::Edge`]; the amount is how far, EMU.
    Past,
    /// Two text boxes' boxes overlap though their text does not (asked for with `boxes`);
    /// the amount is the area, EMU².
    Box,
}

impl Overlap {
    /// 0.1's `detail`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Overlap::Placeholder => "placeholder",
            Overlap::Text | Overlap::Hidden => "text",
            Overlap::Line => "line",
            Overlap::Edge | Overlap::Past => "edge",
            Overlap::Box => "box",
        }
    }
}

/// A table's rows grown past the slide's bottom edge: where to split it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowsPast {
    /// The first row past the edge (from 1).
    pub first: usize,
    /// The last row (from 1): how many the table has.
    pub last: usize,
    /// How many rows, from the first, end at or above the edge.
    pub fit: usize,
}

/// One problem on a slide.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// The shape's text is taller than its frame.
    Overflow {
        /// The shape.
        path: Vec<usize>,
        /// Its fit.
        fit: FitFacts,
    },
    /// Two shapes collide.
    Overlap {
        /// How.
        detail: Overlap,
        /// The shape (the line, for [`Overlap::Line`]).
        shape: Vec<usize>,
        /// The other.
        other: Vec<usize>,
        /// The area (EMU²) or length (EMU), rounded.
        amount: i64,
    },
    /// A shape over the text of a table's cells, or a line through it.
    OverCells(OverCells),
    /// The shape, or the text in it, is drawn past the slide's edge.
    OffSlide {
        /// The shape.
        path: Vec<usize>,
        /// How far, EMU: the shape or its text, whichever goes further.
        past: i64,
        /// Whether its text alone does, the shape's box being inside.
        text: bool,
        /// For a table whose rows run past the bottom edge: which.
        rows: Option<RowsPast>,
    },
}

/// A table's cell with words cut in two: the table's path, the cell's row and place in the row
/// (from 0), and the words.
pub type BrokenCell = (Vec<usize>, (usize, usize), Vec<Broken>);

/// A slide's problems and the fit of every shape holding text, from one measurement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlideReport {
    /// Its problems: overflows, then collisions, then shapes off the slide.
    pub problems: Vec<Problem>,
    /// Its shapes over the texts its layout and master draw.
    pub on_template: Vec<OnTemplate>,
    /// The fit of each shape holding text, back to front.
    pub fits: Vec<(Vec<usize>, FitFacts)>,
    /// Its tables whose rows are stored taller than their text with uneven gaps
    /// ([`row_slack::row_slack`]).
    pub row_slack: Vec<row_slack::RowSlack>,
    /// Its tables' cells with a word cut in two: the table's path, the cell's row and place in it
    /// (from 0), and the words.
    pub broken_cells: Vec<BrokenCell>,
}

/// A placeholder that holds nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyPlaceholder {
    /// The shape.
    pub path: Vec<usize>,
    /// `p:ph@type` (`None`: a content placeholder).
    pub kind: Option<String>,
    /// `p:ph@idx`.
    pub idx: Option<i64>,
}

/// The facts of a laid-out body (0.1's `_lay_out`'s `TextFit`).
#[must_use]
pub fn fit_facts(fit: &TextFit) -> FitFacts {
    let body = &fit.layout.body;
    let has_text = |index: usize| {
        body.paragraphs
            .get(index)
            .is_some_and(|p| p.runs.iter().any(|r| !r.text.is_empty()))
    };
    let mut lines = vec![0; body.paragraphs.len()];
    let columns = usize::try_from(body.properties.columns.max(1)).unwrap_or(1);
    let wraps = body.properties.wrap != "none";
    // a body without text has no columns: its text area is its frame's
    let (width, height) = fit.layout.frame;
    let (mut text, mut available, mut insets) = (0.0, dims(&body.properties, width, height).height, 0.0);
    let least = |of: Option<f64>, room: f64| Some(of.map_or(room, |m| m.min(room)));
    let (mut margin, mut unbroken) = (None, None);
    for column in &fit.layout.columns {
        let d = &column.dims;
        text += column.text_height;
        available = d.height;
        insets = d.top + d.bottom;
        let text_width = (d.width - d.left - d.right) / columns as f64;
        for line in &column.lines {
            if let Some(count) = lines.get_mut(line.paragraph) {
                *count += 1;
            }
            let LineContent::Text { segments, .. } = &line.content else {
                continue;
            };
            if segments.iter().all(|s| s.text.is_empty()) {
                continue;
            }
            let room = text_width - line.start - line.width;
            margin = least(margin, room);
            if line.broken.is_none() {
                unbroken = least(unbroken, room);
            }
        }
    }
    for (index, count) in lines.iter_mut().enumerate() {
        if !has_text(index) {
            *count = 0;
        }
    }
    if columns > 1 && body.properties.vert == "horz" {
        text /= columns as f64;
    }
    let any_text = (0..body.paragraphs.len()).any(has_text);
    let emu = |px: f64| px_to_emu(px).round_ties_even() as i64;
    let needed = if any_text { emu(text + insets) } else { 0 };
    let available = emu(available);
    let overflow = (needed - available).max(0);
    let tallest = tallest_line(fit) * 72.0 / 96.0;
    let slack = (TOLERANCE as i64).max((0.2 * tallest * 12700.0).round_ties_even() as i64);
    let autofit = autofit_of(&body.properties.auto_fit);
    let height = Height {
        available,
        insets,
        allowance: true,
    };
    let room = (overflow > slack).then(|| room_of(fit, (autofit, needed, columns), height));
    FitFacts {
        needed,
        available,
        overflow,
        slack,
        lines,
        margin_to_wrap: margin.filter(|_| wraps).map(emu),
        margin_to_break: unbroken.filter(|_| wraps).map(emu),
        broken: fit.broken.clone(),
        autofit,
        room,
    }
}

/// How much of the text of `fit`, which overflows, fits its `height`; a shape that grows with its
/// text (`needed`, EMU, as tall) holds all of it.
fn room_of(fit: &TextFit, (autofit, needed, columns): (Autofit, i64, usize), height: Height) -> Result<Room, NoRoom> {
    if autofit != Autofit::Shape {
        return text_room(&fit.layout, height);
    }
    let whole = (fit.frame.extent_width, fit.frame.extent_height) == fit.outer;
    let simple = whole && fit.layout.body.properties.vert == "horz" && columns == 1;
    Err(NoRoom::Grows(simple.then_some(needed)))
}

/// The fit of the shape at `path` of the slide `sheet` is the context of (resolved as
/// `slide`, fitted with `fitting`), whether it holds text or not (0.1's `Shape.text_fit`):
/// a body without text needs nothing of its text area; a shape drawn with no body (an
/// empty placeholder, which shows no prompt) needs nothing of its height and has no lines.
/// `None` for anything but a shape.
#[must_use]
pub fn shape_fit(
    fitting: &Fitting<'_>,
    slide: &ResolvedSlide,
    sheet: &SheetContext<'_>,
    path: &[usize],
) -> Option<FitFacts> {
    if let Some(fit) = fit_slide_bodies(fitting, slide)
        .iter()
        .find(|t| t.layer == Layer::Slide && t.path == path)
    {
        return Some(fit_facts(fit));
    }
    let element = sheet.shape(path)?;
    let Kind::Shape(look) = &element.kind else {
        return None;
    };
    let autofit = look.text.as_ref().map_or(Autofit::None, |body| {
        autofit_of(&fitting.drawable(body, Layer::Slide).properties.auto_fit)
    });
    Some(FitFacts {
        needed: 0,
        available: element.transform.extent_height.round_ties_even() as i64,
        overflow: 0,
        slack: TOLERANCE as i64,
        lines: Vec::new(),
        margin_to_wrap: None,
        margin_to_break: None,
        broken: Vec::new(),
        autofit,
        room: None,
    })
}

/// The autofit a body's `auto_fit` names.
fn autofit_of(auto_fit: &str) -> Autofit {
    match auto_fit {
        "normAutofit" => Autofit::Normal,
        "spAutofit" => Autofit::Shape,
        _ => Autofit::None,
    }
}

/// The problems of the slide `sheet` is the context of (resolved as `slide`, fitted with
/// `fitting`), and the fit of each of its shapes holding text (0.1's `slide_report`); the
/// slide is `size` (width, height) EMU.
#[must_use]
pub fn slide_report(
    fitting: &Fitting<'_>,
    slide: &ResolvedSlide,
    sheet: &SheetContext<'_>,
    size: (f64, f64),
) -> SlideReport {
    slide_report_with(fitting, slide, sheet, size, false)
}

/// [`slide_report`], with `boxes` also the text boxes whose boxes overlap though their
/// text does not ([`Overlap::Box`], 0.1's `slide_report(boxes=True)`: labels set side by
/// side whose frames run into each other).
#[must_use]
pub fn slide_report_with(
    fitting: &Fitting<'_>,
    slide: &ResolvedSlide,
    sheet: &SheetContext<'_>,
    size: (f64, f64),
    boxes: bool,
) -> SlideReport {
    let (texts, tables) = fit_bodies_and_tables(fitting, slide);
    let items = items_of(slide, sheet, &texts, &tables);
    let mut fits = Vec::new();
    for item in &items {
        if item.kind != ItemKind::Shape || !item.text {
            continue;
        }
        if let Some(fit) = texts.iter().find(|t| t.layer == Layer::Slide && t.path == item.path) {
            fits.push((item.path.clone(), fit_facts(fit)));
        }
    }
    let mut problems: Vec<Problem> = fits
        .iter()
        .filter(|(_, fit)| fit.overflows())
        .map(|(path, fit)| Problem::Overflow {
            path: path.clone(),
            fit: fit.clone(),
        })
        .collect();
    let forms = Forms::new(fitting, slide, sheet, &items, &texts);
    problems.extend(collisions(&items, boxes, Some((&forms, size))));
    let on_template = forms.over_template(size);
    for item in &items {
        let (_, y0, _, y1) = item.bounds;
        let beyond = |(x0, y0, x1, y1): Rect| (-x0).max(-y0).max(x1 - size.0).max(y1 - size.1);
        let frame = beyond(item.bounds);
        let past = item.ink.map_or(frame, |ink| frame.max(beyond(ink)));
        if past <= TOLERANCE {
            continue;
        }
        let rows = (item.kind == ItemKind::Table && y1 - size.1 == past && y0 < size.1)
            .then(|| rows_past(&tables, item, size.1))
            .flatten();
        problems.push(Problem::OffSlide {
            path: item.path.clone(),
            past: past.round_ties_even() as i64,
            text: frame <= TOLERANCE,
            rows,
        });
    }
    let row_slack = row_slack::row_slack(&tables, slide);
    let own = tables.into_iter().filter(|t| t.layer == Layer::Slide);
    let broken_cells = own
        .flat_map(|t| t.broken.into_iter().map(move |(at, words)| (t.path.clone(), at, words)))
        .collect();
    SlideReport {
        problems,
        on_template,
        fits,
        row_slack,
        broken_cells,
    }
}

/// Which of a table's rows pass `bottom` (0.1's `rows_fitting`): its rows as drawn.
fn rows_past(tables: &[TableFit], item: &Item, bottom: f64) -> Option<RowsPast> {
    let table = tables.iter().find(|t| t.layer == Layer::Slide && t.path == item.path)?;
    let mut y = item.bounds.1;
    let mut fit = 0;
    for height in &table.row_heights {
        y += height.round_ties_even();
        if y > bottom + TOLERANCE {
            break;
        }
        fit += 1;
    }
    Some(RowsPast {
        first: fit + 1,
        last: table.row_heights.len(),
        fit,
    })
}

fn intersection(a: Rect, b: Rect) -> (f64, f64) {
    (a.2.min(b.2) - a.0.max(b.0), a.3.min(b.3) - a.1.max(b.1))
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.0 >= outer.0 - TOLERANCE
        && inner.1 >= outer.1 - TOLERANCE
        && inner.2 <= outer.2 + TOLERANCE
        && inner.3 <= outer.3 + TOLERANCE
}

/// Intended layering: one sits wholly on an opaque shape behind it (a label on a bar, a
/// title on a banner, text on a picture).
fn layered(a: &Item, b: &Item) -> bool {
    [(a, b), (b, a)]
        .iter()
        .any(|(upper, lower)| lower.opaque && lower.order < upper.order && inside(upper.bounds, lower.bounds))
}

/// Whether a shape holds something: a shape its text, anything else itself.
fn holds_something(item: &Item) -> bool {
    item.kind != ItemKind::Shape || item.text
}

/// Collisions as they are found, each pair of shapes once.
#[derive(Default)]
struct Collisions {
    found: Vec<Problem>,
    pairs: Vec<(Vec<usize>, Vec<usize>)>,
}

impl Collisions {
    fn add_cells(&mut self, over: OverCells) {
        self.pairs.push((over.shape.clone(), over.table.clone()));
        self.found.push(Problem::OverCells(over));
    }

    fn add(&mut self, detail: Overlap, shape: &Item, other: &Item, amount: f64) {
        let (a, b) = (&shape.path, &other.path);
        if self.pairs.iter().any(|(x, y)| (x == a && y == b) || (x == b && y == a)) {
            return;
        }
        self.pairs.push((a.clone(), b.clone()));
        self.found.push(Problem::Overlap {
            detail,
            shape: shape.path.clone(),
            other: other.path.clone(),
            amount: amount.round_ties_even() as i64,
        });
    }
}

/// The slide's collisions (0.1's `_collisions`), each pair once; with `boxes`, the text
/// boxes whose boxes overlap though their text does not too. With the slide's `drawn` forms and its
/// size, what is turned or no box is judged where it is drawn, and what lies over a table by the letters
/// in its cells, else a text only where it runs out of the table.
fn collisions(items: &[Item], boxes: bool, drawn: Option<(&Forms<'_>, (f64, f64))>) -> Vec<Problem> {
    let mut found = Collisions::default();
    let forms = drawn.map(|(forms, _)| forms);
    for over in forms.into_iter().flat_map(Forms::over_cells) {
        found.add_cells(over);
    }
    // (whether what `over` does in front of `table` is told by its cells alone: a text that runs out of
    // the table is half on it and half off, whatever the cells there hold)
    let runs_out = |table: &Item, over: &Item| over.region.is_some_and(|text| !inside(text, table.bounds));
    let by_cells = |table: &Item, over: &Item| {
        forms.is_some() && table.has_cells() && table.order < over.order && !runs_out(table, over)
    };
    // A shape over a title or another placeholder holding something.
    for anchor in items.iter().filter(|i| i.placeholder && holds_something(i)) {
        for item in items {
            if std::ptr::eq(item, anchor) || item.kind == ItemKind::Connector || item.route.is_some() {
                continue;
            }
            if item.placeholder && !holds_something(item) || by_cells(anchor, item) {
                continue;
            }
            let held = anchor.region.unwrap_or(anchor.bounds);
            let mine = if item.text {
                item.region.unwrap_or(item.bounds)
            } else {
                item.bounds
            };
            let (dx, dy) = intersection(held, mine);
            if dx > TOLERANCE && dy > TOLERANCE && !layered(anchor, item) {
                let (left, top) = (held.0.max(mine.0), held.1.max(mine.1));
                let common = (left, top, left + dx, top + dy);
                let area = forms.map_or(dx * dy, |f| f.shown_meet(anchor, item, common));
                if area > 0.0 {
                    found.add(Overlap::Placeholder, item, anchor, area);
                }
            }
        }
    }
    // Two shapes holding text.
    let texts: Vec<&Item> = items.iter().filter(|i| i.text && i.region.is_some()).collect();
    for (index, first) in texts.iter().enumerate() {
        for second in texts.iter().skip(index + 1) {
            let (Some(a), Some(b)) = (first.region, second.region) else {
                continue;
            };
            if by_cells(first, second) || by_cells(second, first) {
                continue;
            }
            let (dx, dy) = intersection(a, b);
            if dx > CROSSING && dy > CROSSING && !layered(first, second) {
                let area = forms.map_or(dx * dy, |f| f.texts_meet(first, second, dx * dy));
                if area > 0.0 {
                    found.add(Overlap::Text, second, first, area);
                }
            }
        }
    }
    // Two text boxes whose boxes overlap though their text does not: labels set side by
    // side whose frames run into each other.
    if boxes {
        for (index, first) in texts.iter().enumerate() {
            for second in texts.iter().skip(index + 1) {
                let (dx, dy) = intersection(first.bounds, second.bounds);
                if dx > CROSSING && dy > CROSSING && !layered(first, second) {
                    found.add(Overlap::Box, second, first, dx * dy);
                }
            }
        }
    }
    lines_through(items, &texts, forms, &mut found);
    if let Some((forms, size)) = drawn {
        for (index, item) in items.iter().enumerate() {
            if let Some((at, past)) = forms.past(index, size) {
                if let Some(panel) = items.get(at) {
                    found.add(Overlap::Past, panel, item, past);
                }
            }
        }
        // (last: what is told of a pair already says more)
        for (shape, text, area) in forms.over_texts() {
            found.add(Overlap::Hidden, shape, text, area);
        }
    }
    found.found
}

/// The lines through `texts`, then every other form whose outline or edge runs through a text.
fn lines_through(items: &[Item], texts: &[&Item], forms: Option<&Forms<'_>>, found: &mut Collisions) {
    for line in items {
        let Some(route) = &line.route else {
            continue;
        };
        for item in texts {
            let by_cells = forms.is_some() && item.has_cells() && item.order < line.order;
            if std::ptr::eq(*item, line) || by_cells {
                continue;
            }
            let region = if item.opaque { item.area } else { item.region };
            let Some(region) = region else {
                continue;
            };
            let hides = |f: &Forms<'_>| f.place(item).is_some_and(|at| f.stands_on_fill(at));
            if item.opaque && item.order > line.order && forms.is_none_or(hides) {
                continue; // an opaque shape in front hides the line
            }
            let mut crossed = length_inside(route, region);
            if let Some(forms) = forms.filter(|_| crossed > CROSSING) {
                // (what a form between them hides is no line through the text)
                crossed = crossed.min(
                    forms
                        .in_turned(line, route, item)
                        .unwrap_or_else(|| forms.shown(line, route, item, region)),
                );
            }
            if crossed > CROSSING {
                found.add(Overlap::Line, line, item, crossed);
            }
        }
    }
    if let Some(forms) = forms {
        for (index, item) in items.iter().enumerate() {
            for (at, detail, amount) in forms.through(index) {
                if let Some(form) = items.get(at) {
                    found.add(detail, form, item, amount);
                }
            }
        }
    }
}

/// The placeholders of the slide `sheet` is the context of that hold nothing, in document
/// order (0.1's `Slide.empty_placeholders`, measured in PowerPoint 16): a `p:sp` placeholder
/// without text, or whose text is only white space -- but not one PowerPoint fills itself
/// (date, footer, slide number, header), one holding a field, or one hidden.
#[must_use]
pub fn empty_placeholders(sheet: &SheetContext<'_>) -> Vec<EmptyPlaceholder> {
    let mut out = Vec::new();
    walk_empty(sheet.own_shapes(), &mut Vec::new(), &mut out);
    out
}

fn walk_empty(nodes: &[Node], at: &mut Vec<usize>, out: &mut Vec<EmptyPlaceholder>) {
    for (index, node) in nodes.iter().enumerate() {
        at.push(index);
        match node {
            Node::Group(group) => walk_empty(&group.children, at, out),
            Node::Shape(shape) => {
                let empty = shape.placeholder.as_ref().filter(|ph| {
                    !ph.kind.as_deref().is_some_and(|k| FILLED_BY_POWERPOINT.contains(&k))
                        && !shape.info.hidden
                        && shape.text.as_ref().is_none_or(|body| {
                            let runs = || body.paragraphs.iter().flat_map(|p| &p.runs);
                            !runs().any(|r| r.field_type.is_some()) && runs().all(|r| r.text.trim().is_empty())
                        })
                });
                if let Some(ph) = empty {
                    out.push(EmptyPlaceholder {
                        path: at.clone(),
                        kind: ph.kind.clone(),
                        idx: ph.idx,
                    });
                }
            }
            _ => {}
        }
        at.pop();
    }
}

mod forms;
pub mod lines;
pub mod row_slack;

#[cfg(test)]
mod broken_tests;
#[cfg(test)]
mod tests;
