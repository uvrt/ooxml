//! Owns: a chart's title and its axes' titles: the text each shows, its look, the lines it takes in
//! its box ([`fill_title`]), the band the plot leaves it and where it stands.
//!
//! Must not: divide the frame (the frame's own part does), or break a line.

use super::{AxisTitle, Builder, Title};
use crate::layout::consts::{
    AXIS_TITLE_BOX_HEIGHT, EDGE_INSET_PT, EMU_PER_POINT, RICH_TITLE_FALLBACK_FACE, TITLE_BOX_EDGE_PT, TITLE_BOX_HEIGHT,
    TITLE_BOX_SIDE_PT, TITLE_BOX_TOP_PT, TITLE_BOX_WIDTH, TITLE_PAD_PT, WORD_AXIS_TITLE_INSET_PT,
    WORD_TITLE_BASELINE_EM, WORD_TITLE_BASELINE_PT,
};
use crate::layout::parts::ChartPart;
use crate::layout::sources::{
    powerpoint_auto_title, states_colour, text_kern, title_size, title_states, title_states_defaults,
    title_states_no_font, with_kern, TitleProperty,
};
use crate::layout::text::font_box;
use crate::layout::three_d::Rect;
use crate::layout::title_lines::{fill_title, Filled, Room, TitleLine};
use crate::model::Placed;
use crate::rules::{AutoTitleRule, TitleRule};
use ooxml_base::pynum::{py_max, py_min};
use ooxml_drawingml::drawable::{Element, Geometry, Shape, TextBody, Transform};
use ooxml_drawingml::text::{Kern, TextBody as SourceBody};
use std::sync::Arc;

impl<'a> Builder<'a> {
    /// The title in its lines, resolved once.
    pub fn title(&mut self) -> Option<Arc<Filled>> {
        if let Some(cached) = &self.group.title {
            return cached.clone();
        }
        let room = title_room(self.frame.width(), TITLE_BOX_HEIGHT * self.frame.height());
        let built = self.build_title().map(|title| Arc::new(self.in_lines(title, room)));
        self.group.title = Some(built.clone());
        built
    }

    /// `title` in lines of `room` (Word's in one piece).
    fn in_lines(&self, (body, box_): Title, room: Room) -> Filled {
        match self.rules.title {
            TitleRule::Box => fill_title(&self.office, &body, box_, room),
            TitleRule::Pitch => Filled::whole(body, box_),
        }
    }

    fn build_title(&mut self) -> Option<Title> {
        let mut text = self.title_text();
        if text.is_none() && self.group.default_title_wanted {
            self.group.title_hidden = true;
            text = Some(String::new());
        }
        let text = text?;
        let own = self.chart.title_text_properties.as_ref();
        if self.chart.title.is_none() && self.rules.auto_title == AutoTitleRule::PowerPoint {
            let auto = powerpoint_auto_title(self.chart, &text);
            let size = crate::layout::sources::powerpoint_auto_title_size(self.chart);
            let size = auto
                .paragraphs
                .first()
                .and_then(|p| p.runs.first())
                .and_then(|r| r.properties.as_ref())
                .and_then(|p| p.size)
                .unwrap_or(size);
            return Some(self.resolved_text((Some(&auto), own), &text, size, None, None));
        }
        let size = title_size(self.chart.title.as_ref());
        let rich = self.chart.title.as_ref().and_then(|t| t.rich.as_ref());
        let (mut face, mut bold) = (None, None);
        if self.rules.rich_title_fonts {
            if title_states_no_font(self.chart) {
                (face, bold) = (Some(RICH_TITLE_FALLBACK_FACE.to_owned()), Some(false));
            } else if title_states_defaults(self.chart) {
                bold = Some(true);
                if !title_states(self.chart, TitleProperty::Typeface) {
                    face = self.resolve.typeface("+mn-lt");
                }
            }
            if title_states(self.chart, TitleProperty::Bold) {
                bold = None;
            }
        }
        let (mut body, box_) = self.resolved_text((rich, own), &text, size, face, bold);
        if self.rules.title == TitleRule::Box {
            align(&mut body, rich);
        }
        Some((body, box_))
    }

    /// A title's body through the consumer, its face, weight, size, colour and kerning settled; `own`: its
    /// text properties beside its rich text.
    pub fn resolved_text(
        &self,
        (rich, own): (Option<&SourceBody>, Option<&SourceBody>),
        text: &str,
        size: f64,
        face: Option<String>,
        bold: Option<bool>,
    ) -> Title {
        let beside = [own, self.chart.text_properties.as_ref()];
        let kern = self.rules.kern(beside.into_iter().find_map(text_kern));
        let saying = match (rich, kern) {
            (Some(rich), Kern::ExactFrom(kern)) => Some(with_kern(rich, kern)),
            _ => None,
        };
        let mut body = self.resolve.text(saying.as_ref().or(rich), text, size, "ctr");
        for run in body.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            if let Some(face) = &face {
                run.properties.font_family = Some(face.clone());
            }
            if let Some(bold) = bold {
                run.properties.bold = bold;
            }
            if rich.is_none() {
                run.properties.kern = kern;
            }
        }
        let first = body.paragraphs.iter().flat_map(|p| p.runs.first()).next();
        let family = first.and_then(|r| r.properties.font_family.clone());
        let size = first
            .and_then(|r| r.properties.font_size)
            .filter(|s| *s != 0.0)
            .unwrap_or(size);
        let colour = if states_colour(rich) {
            None
        } else {
            self.text_colour(&[])
        };
        for run in body.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            if run.properties.font_size.is_none() {
                run.properties.font_size = Some(size);
            }
            if let Some(colour) = &colour {
                run.properties.colour = Some(colour.clone());
            }
        }
        (body, font_box(&self.office, family.as_deref(), size))
    }

    /// The title text shown.
    pub fn title_text(&mut self) -> Option<String> {
        if self.rules.auto_title == AutoTitleRule::Word {
            return self.shown_title_text();
        }
        let chart = self.chart;
        // (a title that is there is shown, whatever `c:autoTitleDeleted` says)
        let by_series = chart.auto_title_deleted_stated && !chart.auto_title_deleted;
        match &chart.title {
            Some(title) => title.plain().filter(|t| !t.is_empty()),
            None if chart.title_stated => {
                let name = self.sole_series_name().filter(|_| by_series);
                if name.is_some() {
                    return name;
                }
                self.group.default_title_wanted = self.default_title.is_none();
                self.default_title.clone()
            }
            None if by_series => self.sole_series_name(),
            None => None,
        }
    }

    fn shown_title_text(&mut self) -> Option<String> {
        let chart = self.chart;
        if let Some(plain) = chart.title.as_ref().and_then(|t| t.plain()).filter(|t| !t.is_empty()) {
            return Some(plain);
        }
        let name = self.sole_series_name();
        if chart.title_stated || chart.title.is_some() {
            if !chart.auto_title_deleted && name.is_some() {
                return name;
            }
            self.group.default_title_wanted = self.default_title.is_none();
            return self.default_title.clone();
        }
        if chart.auto_title_deleted_stated && !chart.auto_title_deleted {
            return name;
        }
        None
    }

    fn sole_series_name(&self) -> Option<String> {
        let series: Vec<&crate::model::Series> = self.plots.iter().flat_map(|p| p.series.iter()).collect();
        match series.as_slice() {
            [only] => only.name.as_ref().and_then(|n| n.plain()),
            _ => None,
        }
    }

    /// The band the title takes, 0 without one or for one over the plot (`c:overlay`, PowerPoint's).
    pub fn title_band(&mut self) -> f64 {
        if self.rules.title == TitleRule::Box && self.chart.title_overlay {
            return 0.0;
        }
        self.title().map_or(0.0, |title| title.height + TITLE_PAD_PT)
    }

    /// The title, drawn.
    pub fn draw_title(&mut self) {
        let Some(title) = self.title() else {
            return;
        };
        if self.group.title_hidden {
            return;
        }
        let frame = self.frame;
        let (across, down) = self.chart.title_place;
        let (wide, high) = (
            title.width + 2.0 * TITLE_BOX_SIDE_PT,
            title.height + 2.0 * TITLE_BOX_EDGE_PT,
        );
        let left = placed(across, (frame.width() - wide) / 2.0, frame.width(), wide);
        let top = frame.top + placed(down, TITLE_BOX_TOP_PT, frame.height(), high) + TITLE_BOX_EDGE_PT;
        let middle = frame.left + left + wide / 2.0;
        for TitleLine { body, box_, baseline } in &title.lines {
            let (left, width, baseline) = match self.rules.title {
                TitleRule::Pitch => {
                    let down = WORD_TITLE_BASELINE_PT + WORD_TITLE_BASELINE_EM * box_.size;
                    (frame.left, frame.width(), frame.top + down)
                }
                TitleRule::Box => {
                    let width = if centred(body) { frame.width() } else { title.width };
                    (middle - width / 2.0, width, top + baseline)
                }
            };
            self.named(ChartPart::Title, None, |b| {
                b.text(body.clone(), left, width, baseline, box_)
            });
        }
    }

    /// The axis titles by side, resolved once.
    pub fn axis_titles(&mut self) -> Vec<(String, AxisTitle<'a>)> {
        if let Some(found) = &self.group.axis_titles {
            return found.clone();
        }
        let found = self.find_axis_titles();
        self.group.axis_titles = Some(found.clone());
        found
    }

    fn find_axis_titles(&mut self) -> Vec<(String, AxisTitle<'a>)> {
        let mut found: Vec<(String, AxisTitle<'a>)> = Vec::new();
        if !self.rules.axis_titles {
            return found;
        }
        let cartesian =
            !(self.is_polar() || self.is_of_pie() || self.is_three_d() || self.is_stock() || self.is_surface());
        let mut horizontal = self.horizontal();
        let (category_axis, value_axis) = if self.is_scatter() || self.is_bubble() {
            horizontal = false;
            self.scatter_axes()
        } else {
            (self.category_axis(), self.value_axis())
        };
        // (over lying bars a scatter's x axis is the one with the numbers a reader sees)
        let numbers = self.plots.iter().find(|p| horizontal && p.kind == "scatterChart");
        let numbers = numbers.and_then(|p| super::series::axis_for_plot(self.chart, p, 0));
        for axis in &self.chart.axes {
            if !axis.title_stated || axis.delete {
                continue;
            }
            let Some(title) = axis.title.as_ref().filter(|t| t.plain().is_some_and(|p| !p.is_empty())) else {
                self.not_drawn("default");
                continue;
            };
            let is_category = category_axis.is_some_and(|c| std::ptr::eq(c, axis));
            let is_value = value_axis.into_iter().chain(numbers).any(|v| std::ptr::eq(v, axis));
            if !cartesian || !(is_value || is_category) {
                self.not_drawn("chart");
                continue;
            }
            let side = if horizontal == is_category { "l" } else { "b" };
            let rotation = title
                .rich
                .as_ref()
                .and_then(|r| r.properties.as_ref())
                .and_then(|p| p.rotation);
            let wanted = if side == "l" { -5_400_000.0 } else { 0.0 };
            let misplaced = axis.position.as_deref().is_some_and(|p| p != side)
                || found.iter().any(|(s, _)| s == side)
                || rotation.is_some_and(|r| r != wanted);
            if misplaced {
                self.not_drawn("placement");
                continue;
            }
            let plain = title.plain().unwrap_or_default();
            let own = axis.title_text_properties.as_ref();
            let (long, high) = if side == "l" {
                (self.frame.height(), self.frame.width())
            } else {
                (self.frame.width(), self.frame.height())
            };
            let room = title_room(long, AXIS_TITLE_BOX_HEIGHT * high);
            let title = self.resolved_text((title.rich.as_ref(), own), &plain, title_size(Some(title)), None, None);
            found.push((side.to_owned(), (axis, Arc::new(self.in_lines(title, room)))));
        }
        found
    }

    fn not_drawn(&mut self, reason: &str) {
        if !self.axis_titles_not_drawn.iter().any(|r| r == reason) {
            self.axis_titles_not_drawn.push(reason.to_owned());
        }
    }

    /// The band an axis title on `side` takes.
    pub fn axis_title_band(&mut self, side: &str) -> f64 {
        self.axis_titles()
            .iter()
            .find(|(s, _)| s == side)
            .map_or(0.0, |(_, (_, title))| title.height + TITLE_PAD_PT)
    }

    /// The axis titles, drawn beside `rect`.
    pub fn draw_axis_titles(&mut self, rect: Rect) {
        let titles = self.axis_titles();
        if titles.is_empty() {
            return;
        }
        let legend = if self.legend_overlays() {
            None
        } else {
            self.legend_position()
        };
        // Under a manual plot layout the titles stand off its label bands, the left one's
        // baseline on the band's edge, and the legend takes no room from them.
        let placed = self.beside.titles;
        let bottom_band = self.axis_title_band("b");
        if let Some((_, (axis, title))) = titles.iter().find(|(s, _)| s == "b") {
            let mut edge = placed.map_or(self.frame.bottom, |p| p.bottom + bottom_band);
            if legend == Some("b") && placed.is_none() {
                let font = self.legend_font();
                edge -= self.legend_band_height(&font);
            }
            let top = edge - WORD_AXIS_TITLE_INSET_PT - title.height;
            let width = self.frame.width();
            let part = ChartPart::AxisTitle(self.axis_place(Some(axis)));
            let left = rect.left + rect.width() / 2.0 - width / 2.0;
            for TitleLine { body, box_, baseline } in &title.lines {
                self.named(part, None, |b| b.text(body.clone(), left, width, top + baseline, box_));
            }
        }
        if let Some((_, (axis, title))) = titles.iter().find(|(s, _)| s == "l") {
            let last = title.lines.last().map_or(0.0, |line| line.baseline);
            let text_left = if let Some(placed) = placed {
                placed.left - last
            } else {
                let mut edge = self.frame.left;
                if legend == Some("l") {
                    let font = self.legend_font();
                    edge += self.legend_side_width(&font) - EDGE_INSET_PT;
                }
                edge + WORD_AXIS_TITLE_INSET_PT
            };
            let part = ChartPart::AxisTitle(self.axis_place(Some(axis)));
            let middle = rect.top + rect.height() / 2.0;
            for line in &title.lines {
                self.turned_line(part, line, text_left + line.baseline, middle);
            }
        }
    }

    /// `line` read upwards, its baseline at `x` and its middle at `middle`.
    fn turned_line(&mut self, part: ChartPart, line: &TitleLine, x: f64, middle: f64) {
        let width = self.frame.height();
        let height = line.box_.line_height() * 1.5;
        let centre = x - (self.first_baseline(&line.box_) - height / 2.0);
        self.named(part, None, Self::note_text);
        self.elements.push(Element::Shape(Box::new(Shape {
            transform: Transform {
                rotation: -90.0,
                ..Transform::of(
                    (centre - width / 2.0) * EMU_PER_POINT,
                    (middle - height / 2.0) * EMU_PER_POINT,
                    width * EMU_PER_POINT,
                    height * EMU_PER_POINT,
                )
            },
            geometry: Geometry::preset("rect"),
            fill: None,
            outline: None,
            text: Some(line.body.clone()),
            ..Shape::default()
        })));
    }
}

/// The room for the text of a title along `long`, its box `high` at most.
fn title_room(long: f64, high: f64) -> Room {
    Room {
        width: TITLE_BOX_WIDTH * long - 2.0 * TITLE_BOX_SIDE_PT,
        height: high - 2.0 * TITLE_BOX_EDGE_PT,
    }
}

/// Where a box `length` long starts along a side of the chart: at `automatic`, or where it is put,
/// inside the side.
fn placed(put: Option<Placed>, automatic: f64, side: f64, length: f64) -> f64 {
    let start = match put {
        None => return automatic,
        Some(Placed::At(part)) => part * side,
        Some(Placed::By(part)) => automatic + part * side,
    };
    py_max(py_min(start, side - length), 0.0)
}

fn centred(body: &TextBody) -> bool {
    let first = body.paragraphs.first();
    first.is_none_or(|p| p.properties.alignment.as_deref() == Some("ctr"))
}

/// Each paragraph of `body` at the side its own properties in `rich` state, else in the middle.
fn align(body: &mut TextBody, rich: Option<&SourceBody>) {
    let stated = rich.into_iter().flat_map(|r| r.paragraphs.iter());
    for (paragraph, stated) in body.paragraphs.iter_mut().zip(stated) {
        let side = stated.properties.as_ref().and_then(|p| p.align.as_deref());
        if let Some(side @ ("l" | "r")) = side {
            paragraph.properties.alignment = Some(side.to_owned());
        }
    }
}
