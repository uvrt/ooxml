//! Owns: text on the plot -- axis labels (down the side, along the bottom, beside a
//! secondary axis; how names stand is [`super::names`]') and data labels (their composed or own rich text, where
//! each sits against its bar, line point or area, and how its lines stand).
//!
//! Must not: draw the title or the legend.

use super::bar_labels::Hold;
use super::names::NameRun;
use super::{at, percent_totals, Builder, LabelText, Labels, RichLine, Series};
use crate::layout::consts::{
    CATEGORY_LABEL_GAP_ASCENT, DATA_LABEL_GAP_PT, DATA_LABEL_INNER_GAP_PT, DATA_LABEL_LINE_GAP_EM, VALUE_LABEL_GAP_EM,
};
use crate::layout::scale::Scale;
use crate::layout::sources::{labels_shown, merged_run};
use crate::layout::text::{font_box, runs_width, ChartFont, FontBox};
use crate::layout::three_d::Rect;
use crate::model::Axis;
use ooxml_base::pynum::py_max;
use ooxml_drawingml::drawable::{Fill, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun};
use ooxml_drawingml::source;
use ooxml_drawingml::text::RunProperties as SourceRun;

/// Where a data label stands: the point, and how it sits against it.
pub(crate) type Anchor = (f64, f64, &'static str);

/// The point a label is for: its series, the categories, its index and value.
pub(crate) struct LabelPoint<'s> {
    pub item: &'s Series,
    pub categories: &'s [String],
    pub point: usize,
    pub value: Option<f64>,
}

/// A bar's place among its plot's: its series' order, its point and value, and the count of
/// categories.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BarSpot {
    pub order: usize,
    pub point: usize,
    pub value: f64,
    pub count: usize,
}

/// Where a label stands beside a marker of `radius` at `centre`: at the right unless its
/// position is another side of it, or on it.
pub(crate) fn beside_marker(centre: (f64, f64), radius: f64, position: &str) -> Anchor {
    match position {
        "ctr" => (centre.0, centre.1, "centre"),
        "l" => (centre.0 - radius, centre.1, "left"),
        "t" => (centre.0, centre.1 - radius, "outside-y"),
        "b" => (centre.0, centre.1 + radius, "below"),
        _ => (centre.0 + radius, centre.1, "right"),
    }
}

impl<'a> Builder<'a> {
    /// The value and category axis labels.
    pub fn draw_labels(
        &mut self,
        rect: Rect,
        scale: Scale,
        tick_texts: &[(f64, String)],
        categories: &[String],
        axes: (Option<&Axis>, Option<&Axis>),
        fonts: (&ChartFont, &ChartFont),
    ) {
        let (value_axis, category_axis) = axes;
        let (value_font, category_font) = fonts;
        let horizontal = self.horizontal();
        if labels_shown(value_axis) {
            if horizontal {
                let placed: Vec<(f64, String)> = tick_texts
                    .iter()
                    .map(|(v, t)| (self.value_to_x(rect, *v, scale), t.clone()))
                    .collect();
                self.named(self.labels_of(value_axis), None, |b| {
                    b.numbers_along_bottom(&placed, value_font, rect.bottom, value_axis);
                });
            } else {
                let placed: Vec<(f64, String)> = tick_texts
                    .iter()
                    .map(|(v, t)| (self.value_to_y(rect, *v, scale), t.clone()))
                    .collect();
                self.note_heights(value_axis, value_font, &placed);
                self.named(self.labels_of(value_axis), None, |b| {
                    b.labels_down_left(rect.left, &placed, value_font);
                });
            }
        }
        if !labels_shown(category_axis) || categories.is_empty() {
            return;
        }
        if horizontal {
            let standing = match self.names.take().filter(|_| !self.is_three_d()) {
                Some(standing) => standing,
                None => self.names_down(category_font, categories, rect.height(), category_axis),
            };
            let count = categories.len();
            #[allow(clippy::cast_precision_loss)]
            let band = rect.height() / count as f64;
            // beside the category axis where it crosses (chart-bar-axis-labels-2026-12-09)
            let stand = self.names_stand(scale);
            let (axis_x, right) = if self.is_three_d() {
                (rect.left, false)
            } else {
                (self.value_to_x(rect, stand.at, scale), stand.forward)
            };
            self.note_names_down(category_axis, category_font, categories, &standing);
            self.named(self.labels_of(category_axis), None, |b| {
                for name in &standing.shown {
                    b.nth_label(name.index);
                    #[allow(clippy::cast_precision_loss)]
                    let y = rect.bottom - (b.category_slot(name.index, count) as f64 + 0.5) * band;
                    match name.lines.as_slice() {
                        [] => {}
                        [line] if !line.cut && right => b.label_down_right(axis_x, (y, &line.text), category_font),
                        [line] if !line.cut => b.label_down_left((axis_x, y), &line.text, category_font),
                        _ => b.wrapped_name(name, y, (axis_x, right), category_font),
                    }
                }
            });
            return;
        }
        let standing = self.standing_names(category_font, categories, rect.width());
        self.note_names_along(category_axis, category_font, categories, &standing, rect);
        let over = self.names_over(scale);
        let run = NameRun {
            font: category_font,
            axis_y: if self.is_three_d() {
                self.category_axis_position(rect, scale, category_axis, true)
            } else {
                self.value_to_y(rect, self.names_stand(scale).at, scale)
            },
            over,
        };
        self.named(self.labels_of(category_axis), None, |b| {
            b.draw_names(rect, categories, &standing, &run);
        });
    }

    /// The numbers along the bottom: level, or turned as the axis' text states.
    fn numbers_along_bottom(&mut self, placed: &[(f64, String)], font: &ChartFont, axis_y: f64, axis: Option<&Axis>) {
        let Some(turn) = self.numbers_turn(axis) else {
            self.note_widths(axis, font, placed);
            self.labels_along_bottom(placed, font, axis_y);
            return;
        };
        let run = NameRun {
            font,
            axis_y,
            over: false,
        };
        let texts: Vec<&str> = placed.iter().map(|(_, t)| t.as_str()).collect();
        let standing = Self::turned_numbers(font, &texts, turn);
        for ((x, _), name) in placed.iter().zip(&standing.shown) {
            self.nth_label(name.index);
            self.turned_name(name, *x, turn, &run);
        }
    }

    /// Labels down the left of `edge`, right-aligned, each centred on its position.
    pub fn labels_down_left(&mut self, edge: f64, labels: &[(f64, String)], font: &ChartFont) {
        for (index, (y, text)) in labels.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            self.nth_label(index);
            self.label_down_left((edge, *y), text, font);
        }
    }

    /// One of them, left of `edge` at `y`.
    fn label_down_left(&mut self, (edge, y): (f64, f64), text: &str, font: &ChartFont) {
        let box_ = font.box_;
        let width = edge - self.frame.left - box_.descent - VALUE_LABEL_GAP_EM * box_.size;
        let body = self.label_body(text, font, "r", None);
        self.text(body, self.frame.left, width, y + box_.ink_centre(), &box_);
    }

    /// Labels down the right of the plot (a secondary axis'), left-aligned.
    pub fn labels_down_right(&mut self, rect: Rect, labels: &[(f64, String)], font: &ChartFont) {
        for (index, (y, text)) in labels.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            self.nth_label(index);
            self.label_down_right(rect.right, (*y, text), font);
        }
    }

    /// One of them, right of `edge`.
    fn label_down_right(&mut self, edge: f64, (y, text): (f64, &str), font: &ChartFont) {
        let box_ = font.box_;
        let left = edge + box_.descent + VALUE_LABEL_GAP_EM * box_.size;
        let width = py_max(self.frame.right - left, box_.size);
        let body = self.label_body(text, font, "l", None);
        self.text(body, left, width, y + box_.ink_centre(), &box_);
    }

    /// How far under a line the baseline of the labels along it stands.
    pub(super) fn label_drop(&self, font: &ChartFont) -> f64 {
        CATEGORY_LABEL_GAP_ASCENT * font.box_.ascent
    }

    /// Labels along the bottom, centred on their positions.
    pub fn labels_along_bottom(&mut self, labels: &[(f64, String)], font: &ChartFont, axis_y: f64) {
        let box_ = font.box_;
        let baseline = axis_y + box_.ascent + self.label_drop(font);
        for (at, (position, text)) in labels.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            self.nth_label(at);
            let span = font.width(text) + box_.size;
            let body = self.label_body(text, font, "ctr", None);
            self.text(body, position - span / 2.0, span, baseline, &box_);
        }
    }

    /// Each point's data label.
    pub fn draw_data_labels(&mut self, rect: Rect, series: &[Series], categories: &[String], scale: Scale) {
        if categories.is_empty() {
            return;
        }
        let horizontal = self.horizontal();
        let totals = percent_totals(series);
        for (order, item) in series.iter().enumerate() {
            for point in 0..categories.len() {
                let Some(labels) = item
                    .labels_at(point)
                    .filter(|l| l.anything() && l.font.is_some())
                    .cloned()
                else {
                    continue;
                };
                let Some(value) = at(&item.values, point) else { continue };
                let at_point = LabelPoint {
                    item,
                    categories,
                    point,
                    value: Some(value),
                };
                let text = self.label_text(&labels, &at_point, &totals, None);
                if text.text.is_empty() {
                    continue;
                }
                let spot = BarSpot {
                    order,
                    point,
                    value,
                    count: categories.len(),
                };
                let Some((geometry, hold)) = self.label_anchor(rect, series, spot, scale, horizontal) else {
                    continue;
                };
                self.named(item.label_at(point), labels.fill.clone(), |b| {
                    b.place_label(&text, &labels, geometry, (None, None), hold);
                });
            }
        }
    }

    /// A point's label text: its own, else the parts it shows joined by lines.
    pub fn label_text(
        &self,
        labels: &Labels,
        at_point: &LabelPoint<'_>,
        totals: &[f64],
        bubble: Option<f64>,
    ) -> LabelText {
        let LabelPoint {
            item,
            categories,
            point,
            value,
        } = *at_point;
        let value = value.unwrap_or(0.0);
        let percent = (!totals.is_empty()).then(|| self.percent_text(value, point, totals));
        if let Some(own) = self.own_label(labels, at_point, percent, bubble) {
            return own;
        }
        let mut parts = Vec::new();
        if labels.show_series {
            if let Some(name) = item.name.as_ref().filter(|n| !n.is_empty()) {
                parts.push(name.clone());
            }
        }
        if labels.show_category {
            if let Some(category) = categories.get(point).filter(|c| !c.is_empty()) {
                parts.push(category.clone());
            }
        }
        if labels.show_percent {
            parts.push(self.percent_text(value, point, totals));
        }
        if labels.show_value {
            let code = labels.number_format.as_deref().or(item.format_code.as_deref());
            parts.push(self.number_text(value, code));
        }
        if labels.show_bubble_size {
            if let Some(size) = bubble {
                parts.push(self.number_text(size, labels.number_format.as_deref()));
            }
        }
        LabelText::plain(Self::with_range(labels, item, point, parts).join("\n"))
    }

    fn percent_text(&self, value: f64, point: usize, totals: &[f64]) -> String {
        let total = totals.get(point).copied().unwrap_or(0.0);
        self.number_text(if total != 0.0 { value / total } else { 0.0 }, Some("0%"))
    }

    /// The parts with the label range's text joined before them.
    pub fn with_range(labels: &Labels, item: &Series, point: usize, parts: Vec<String>) -> Vec<String> {
        if !labels.show_range {
            return parts;
        }
        let text = item.label_range.get(point).cloned().flatten().filter(|t| !t.is_empty());
        let joined: Vec<String> = text.into_iter().chain(parts).collect();
        if joined.is_empty() {
            Vec::new()
        } else {
            vec![joined.join("; ")]
        }
    }

    /// A label's own text, its fields filled in.
    pub fn own_label(
        &self,
        labels: &Labels,
        at_point: &LabelPoint<'_>,
        percent: Option<String>,
        bubble: Option<f64>,
    ) -> Option<LabelText> {
        let LabelPoint {
            item,
            categories,
            point,
            value,
        } = *at_point;
        let own = labels.text.as_ref()?;
        let Some(rich) = &own.rich else {
            return Some(LabelText::rich(vec![vec![(
                own.cached.clone().unwrap_or_default(),
                None,
            )]]));
        };
        let code = labels.number_format.as_deref().or(item.format_code.as_deref());
        let value_text = value.map(|v| self.number_text(v, code));
        let category = categories.get(point).cloned();
        let field = |name: &str| -> Option<String> {
            match name {
                "CELLRANGE" => item.label_range.get(point).cloned().flatten(),
                "VALUE" | "YVALUE" => value_text.clone(),
                "SERIESNAME" => item.name.clone(),
                "CATEGORYNAME" | "XVALUE" => category.clone(),
                "PERCENTAGE" => percent.clone(),
                "BUBBLESIZE" => bubble.map(|b| self.number_text(b, labels.number_format.as_deref())),
                _ => None,
            }
        };
        let mut lines: Vec<RichLine> = Vec::new();
        for paragraph in &rich.paragraphs {
            let default = paragraph.properties.as_ref().and_then(|p| p.default_run.as_ref());
            let mut line: RichLine = Vec::new();
            for run in &paragraph.runs {
                let mut text = run.text.clone();
                if let Some(kind) = run.field_type.as_ref().filter(|k| !k.is_empty()) {
                    if let Some(shown) = field(&kind.to_uppercase()) {
                        text = shown;
                    }
                }
                let properties = merged_run(run.properties.as_ref(), default);
                if text == "\n" {
                    lines.push(std::mem::take(&mut line));
                    continue;
                }
                line.push((text, properties));
            }
            lines.push(line);
        }
        Some(LabelText::rich(lines))
    }

    /// Beside the marker of a line chart's point, on the side its labels state.
    fn line_label_anchor(&self, rect: Rect, item: &Series, spot: BarSpot, scale: Scale) -> Anchor {
        let xs = self.category_positions(rect, spot.count.max(1));
        let x = xs.get(spot.point).copied().unwrap_or(rect.left);
        let labels = item.labels_at(spot.point);
        let position = labels.and_then(|l| l.position.as_deref()).unwrap_or("r");
        let centre = (x, self.value_to_y(rect, spot.value, scale));
        beside_marker(centre, item.marker_at(spot.point).size / 2.0, position)
    }

    fn label_anchor(
        &self,
        rect: Rect,
        series: &[Series],
        spot: BarSpot,
        scale: Scale,
        horizontal: bool,
    ) -> Option<(Anchor, Option<Hold>)> {
        let BarSpot {
            order,
            point,
            value,
            count,
        } = spot;
        let item = series.get(order)?;
        if self.is_area() {
            let xs = self.category_positions(rect, count);
            let x = *xs.get(point)?;
            let mut start = 0.0;
            if self.stacked("standard") {
                for earlier in series.iter().take(order) {
                    start += at(&earlier.values, point).filter(|v| *v != 0.0).unwrap_or(0.0);
                }
            }
            let mut value = value;
            if self.grouping_or("") == "percentStacked" {
                let totals = percent_totals(series);
                let total = totals.get(point).copied().unwrap_or(0.0);
                if total == 0.0 {
                    return None;
                }
                start /= total;
                value /= total;
            }
            let (start, end) = if self.stacked("standard") {
                (start, start + value)
            } else {
                (self.crossing_value(scale), value)
            };
            let middle = (scale.foot(start, end) + end) / 2.0;
            return Some(((x, self.value_to_y(rect, middle, scale), "centre"), None));
        }
        if self.is_line() {
            return Some((self.line_label_anchor(rect, item, spot, scale), None));
        }
        self.bar_label_anchor(rect, series, spot, (scale, horizontal))
    }

    /// Where a data label defaults to.
    pub fn label_default(&self) -> &'static str {
        if self.is_area() {
            return "ctr";
        }
        if self.is_scatter() {
            return "r";
        }
        if self.is_line() || self.is_polar() {
            return "outEnd";
        }
        if self.stacked("clustered") {
            "ctr"
        } else {
            "outEnd"
        }
    }

    /// A data label's lines placed against its anchor.
    pub fn place_label(
        &mut self,
        text: &LabelText,
        labels: &Labels,
        geometry: Anchor,
        (side, edge): (Option<f64>, Option<f64>),
        hold: Option<Hold>,
    ) {
        let (x, y, placement) = geometry;
        let Some(font) = labels.font.clone() else { return };
        let rich = text.lines.as_ref().filter(|l| !l.is_empty());
        let box_ = rich.map_or(font.box_, |r| self.rich_box(r, &font));
        let lines: Vec<&str> = text.text.split('\n').collect();
        let widths: Vec<f64> = match rich {
            Some(r) => r.iter().map(|line| self.rich_width(line, &font)).collect(),
            None => lines.iter().map(|l| font.width(l)).collect(),
        };
        let width = widths
            .iter()
            .copied()
            .fold(None, |m: Option<f64>, w| Some(m.map_or(w, |m| py_max(m, w))))
            .unwrap_or(0.0)
            + box_.size;
        #[allow(clippy::cast_precision_loss)]
        let block = box_.line_height() * lines.len() as f64;
        let side_gap = side.unwrap_or(DATA_LABEL_LINE_GAP_EM * box_.size);
        let (baseline, left, align) = match placement {
            "centre" => (
                y + box_.ink_centre() - block + box_.line_height(),
                x - width / 2.0,
                "ctr",
            ),
            "outside-y" => (
                y - edge.unwrap_or(DATA_LABEL_GAP_PT) - box_.descent,
                x - width / 2.0,
                "ctr",
            ),
            "inside-y" => (y + DATA_LABEL_INNER_GAP_PT + box_.ascent, x - width / 2.0, "ctr"),
            "inside-base-y" => (y - DATA_LABEL_GAP_PT - box_.descent, x - width / 2.0, "ctr"),
            "below" => (
                y + edge.unwrap_or(DATA_LABEL_GAP_PT) + box_.ascent,
                x - width / 2.0,
                "ctr",
            ),
            "right" => (y + box_.ink_centre(), x + side_gap, "l"),
            "left" => (y + box_.ink_centre(), x - side_gap - width, "r"),
            "inside-x" => (y + box_.ink_centre(), x - DATA_LABEL_INNER_GAP_PT - width, "r"),
            "outside-x-flip" => (y + box_.ink_centre(), x + DATA_LABEL_GAP_PT, "l"),
            "outside-x-left" => (y + box_.ink_centre(), x - DATA_LABEL_GAP_PT - width, "r"),
            _ => (y + box_.ink_centre(), x + DATA_LABEL_GAP_PT, "l"),
        };
        let mut first = baseline;
        if placement != "below" {
            #[allow(clippy::cast_precision_loss)]
            let more = (lines.len() - 1) as f64;
            first -= box_.line_height() * more;
        }
        let (mut first, mut left) = (first, left);
        if let Some(hold) = hold {
            let along = (left, width - box_.size, align);
            let moved = self.held(hold, along, (first - box_.ascent, block), box_.size);
            if hold.lying {
                left += moved;
            } else {
                first += moved;
            }
        }
        for (index, line) in lines.iter().enumerate() {
            let body = match rich.and_then(|r| r.get(index)) {
                Some(runs) => self.rich_body(runs, &font, align, labels.colour.clone()),
                None => self.label_body(line, &font, align, labels.colour.clone()),
            };
            #[allow(clippy::cast_precision_loss)]
            self.text(body, left, width, first + index as f64 * box_.line_height(), &box_);
        }
    }

    /// A label's lines centred on `(x, y)`.
    pub fn centred_label(&mut self, lines: &[String], font: &ChartFont, x: f64, y: f64, rich: Option<&LabelText>) {
        let own: Vec<String>;
        let lines: Vec<&str> = match rich {
            Some(r) => {
                own = r.text.split('\n').map(str::to_owned).collect();
                own.iter().map(String::as_str).collect()
            }
            None => lines.iter().map(String::as_str).collect(),
        };
        let runs = rich.and_then(|r| r.lines.as_ref()).filter(|l| !l.is_empty());
        let box_ = runs.map_or(font.box_, |r| self.rich_box(r, font));
        let widths: Vec<f64> = match runs {
            Some(r) => r.iter().map(|line| self.rich_width(line, font)).collect(),
            None => lines.iter().map(|l| font.width(l)).collect(),
        };
        let width = widths
            .iter()
            .copied()
            .fold(None, |m: Option<f64>, w| Some(m.map_or(w, |m| py_max(m, w))))
            .unwrap_or(0.0)
            + box_.size;
        #[allow(clippy::cast_precision_loss)]
        let block = box_.line_height() * lines.len() as f64;
        let first = y - block / 2.0 + box_.ascent;
        for (index, line) in lines.iter().enumerate() {
            let body = match runs.and_then(|r| r.get(index)) {
                Some(line_runs) => self.rich_body(line_runs, font, "ctr", None),
                None => self.label_body(line, font, "ctr", None),
            };
            #[allow(clippy::cast_precision_loss)]
            self.text(
                body,
                x - width / 2.0,
                width,
                first + index as f64 * box_.line_height(),
                &box_,
            );
        }
    }

    fn rich_run(
        &self,
        properties: Option<&SourceRun>,
        font: &ChartFont,
        colour: Option<ooxml_drawingml::drawable::Colour>,
    ) -> (Option<String>, f64, RunProperties) {
        let mut size = font.size();
        let mut family = font.family.clone();
        let mut drawn = colour
            .or_else(|| font.colour.clone())
            .unwrap_or_else(|| self.style.colour.clone());
        let (mut bold, mut italic, mut underline) = (false, false, false);
        let mut kern = font.kern;
        if let Some(p) = properties {
            size = p.size.filter(|s| *s != 0.0).unwrap_or(size);
            if let Some(face) = p.latin.as_deref().filter(|f| !f.is_empty()) {
                family = self.resolve.typeface(face).filter(|f| !f.is_empty()).or(family);
            }
            if let Some(c) = &p.colour {
                if let Some(Fill::Solid(solid)) = self.resolve.fill(Some(&source::Fill::Solid(c.clone()))) {
                    drawn = solid;
                }
            }
            bold = p.bold == Some(true);
            italic = p.italic == Some(true);
            underline = p.underline == Some(true);
            if p.kern.is_some() {
                kern = self.rules.kern(p.kern);
            }
        }
        let run = RunProperties {
            font_size: Some(size),
            font_family: family.clone(),
            font_family_ea: font.family_ea.clone(),
            colour: Some(drawn),
            bold,
            italic,
            underline,
            kern,
            ..RunProperties::default()
        };
        (family, size, run)
    }

    fn rich_width(&self, line: &RichLine, font: &ChartFont) -> f64 {
        let run = |(text, properties): &(String, Option<SourceRun>)| TextRun {
            text: text.clone(),
            properties: self.rich_run(properties.as_ref(), font, None).2,
        };
        let runs: Vec<TextRun> = line.iter().map(run).collect();
        runs_width(&self.office, &runs)
    }

    fn rich_box(&self, lines: &[RichLine], font: &ChartFont) -> FontBox {
        let mut best = font.box_;
        for (_, properties) in lines.iter().flatten() {
            let (family, size, _) = self.rich_run(properties.as_ref(), font, None);
            if size > best.size {
                best = font_box(&self.office, family.as_deref(), size);
            }
        }
        best
    }

    fn rich_body(
        &self,
        line: &RichLine,
        font: &ChartFont,
        align: &str,
        colour: Option<ooxml_drawingml::drawable::Colour>,
    ) -> TextBody {
        let mut runs: Vec<TextRun> = line
            .iter()
            .map(|(text, p)| TextRun {
                text: text.clone(),
                properties: self.rich_run(p.as_ref(), font, colour.clone()).2,
            })
            .collect();
        if runs.is_empty() {
            runs.push(TextRun {
                text: String::new(),
                properties: self.rich_run(None, font, colour).2,
            });
        }
        TextBody {
            paragraphs: vec![Paragraph {
                runs,
                properties: ParagraphProperties::aligned(align),
                end_properties: None,
            }],
            properties: super::primitives::chart_text_body(),
        }
    }
}
