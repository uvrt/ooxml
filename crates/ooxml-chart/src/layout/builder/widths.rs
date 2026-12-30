//! Owns: how wide a chart's line is drawn where the file states no width. PowerPoint for Windows
//! takes the first line of the theme (`a:lnStyleLst`), as many times as the chart's style and the
//! line's part say; Word keeps the widths it was measured with. Decision
//! chart-line-widths-2026-12-30, `powerpoint/observations/windows/chart-lines.json`.
//!
//! Must not: choose a colour, or change a width the file states.

use super::Builder;
use crate::layout::three_d::Rect;
use crate::rules::{LineWidthRule, PlotLineRule};
use ooxml_drawingml::drawable::{Fill, Outline};
use ooxml_drawingml::resolve::{powerpoint_line_width, DEFAULT_LINE_WIDTH};
use ooxml_drawingml::source;

/// What a line is part of, as far as its width goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinePart {
    /// The line of a line, scatter or radar series, or to one of its points.
    Series,
    /// The line round a marker.
    Marker,
    /// An axis, a gridline, an error bar, a high-low or series line. (A 3-D chart's floor and a
    /// surface's lines too: a guess, PowerPoint for Windows writes 3-D charts as pictures.)
    Axis,
    /// The outline of a bar, an area or a slice. (A bubble's too: a guess.)
    Filled,
    /// The outline of an up or down bar.
    UpDown,
    /// The outline of the whole chart.
    ChartArea,
    /// The outline of the plot area.
    PlotArea,
}

/// What the file says of a line that states no width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Said {
    /// Nothing: the line is automatic.
    Nothing,
    /// An `a:ln` without a colour.
    Line,
    /// Its colour.
    Colour,
}

/// PowerPoint's width of `part` under a theme whose first line is `first` EMU wide, `None` where
/// that line states no width, in the chart style `style` (1 to 48; none is as 1 to 8).
fn themed(part: LinePart, first: Option<f64>, style: Option<i64>) -> f64 {
    let Some(first) = first else {
        return DEFAULT_LINE_WIDTH;
    };
    // the styles come in six rows of eight
    let row = style.filter(|s| (1..=48).contains(s)).map_or(0, |s| (s - 1) / 8);
    let times = match (part, row) {
        (LinePart::Series, 0) => Some(3.0),
        (LinePart::Series, 3) => Some(7.0),
        (LinePart::Series, _) => Some(5.0),
        // in rows 3 and 5 the PDF shows no line round a marker: a guess there
        (LinePart::Marker | LinePart::Axis, _)
        | (LinePart::Filled, 1 | 4)
        | (LinePart::UpDown, 0 | 1 | 4)
        | (LinePart::ChartArea, 0..=4) => Some(1.0),
        (LinePart::Filled | LinePart::UpDown | LinePart::ChartArea | LinePart::PlotArea, _) => None,
    };
    times.map_or(DEFAULT_LINE_WIDTH, |times| powerpoint_line_width(times * first))
}

/// Word's width of `part`, as docx2svg measured it (not measured by theme or style).
fn word(part: LinePart, said: Said) -> f64 {
    match (part, said) {
        (LinePart::Series, Said::Nothing | Said::Colour) => 19_050.0,
        (LinePart::Marker, _) | (LinePart::Axis | LinePart::UpDown, Said::Nothing) => 6_350.0,
        _ => DEFAULT_LINE_WIDTH,
    }
}

impl Builder<'_> {
    /// The width of a line of `part` whose width the file does not state, EMU.
    pub(super) fn unstated_width(&self, part: LinePart, said: Said) -> f64 {
        match self.rules.line_widths {
            LineWidthRule::Theme => themed(part, self.style.first_line, self.chart.style_number),
            LineWidthRule::Word => word(part, said),
        }
    }

    /// The line `stated`, as wide as its part is where it states no width; `None` for no line.
    pub(super) fn stated_line(&self, stated: Option<&source::Outline>, part: LinePart) -> Option<Outline> {
        let mut line = self.resolve.outline(stated)?;
        if stated.is_some_and(|s| s.width.is_none()) {
            let said = if line.fill.is_some() { Said::Colour } else { Said::Line };
            line.width = self.unstated_width(part, said);
        }
        Some(line)
    }

    /// The plot area's own line over the gridlines, where PowerPoint paints it and it has a
    /// colour. Not round a 3-D scene, whose own box is not measured.
    pub(super) fn draw_plot_line(&mut self, rect: Rect) {
        if self.rules.plot_line != PlotLineRule::OverGridlines || self.draws_a_scene() {
            return;
        }
        let line = self.stated_line(self.chart.plot_area_outline.as_ref(), LinePart::PlotArea);
        let line = line.filter(|l| !matches!(l.fill, None | Some(Fill::None)));
        if line.is_some() {
            self.rect(rect, None, line, "rect");
        }
    }
}
