//! Owns: where Word and PowerPoint lay out and draw the same chart differently
//! (`chart/rules.py`): each difference a field measured on the application it describes,
//! with PowerPoint's as pptx2svg reproduces it ([`POWERPOINT`]) and Word's as docx2svg
//! measured it ([`WORD`]). The measurements are documented on the Python fields.
//!
//! Must not: hold a rule that was not measured, or decide anything itself.

use ooxml_drawingml::text::Kern;

/// The size PowerPoint kerns a chart's title and data labels from where nothing states `kern`, points
/// (`windows/chart-pairs.json`).
const UNSTATED_KERN_PT: f64 = 12.0;

/// How a title takes its band and baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleRule {
    /// PowerPoint's: a box of lines, each as high as its faces, that wraps and is cut
    /// (`windows/chart-titles.json`, chart-titles-2026-12-30).
    Box,
    /// Word's: the line pitch plus 9 pt, the baseline 7.5 pt + 0.9412 em down.
    Pitch,
}

/// The pads round a legend at the side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideLegendRule {
    /// PowerPoint's: em-based pads, placed a pad off the plot.
    Em,
    /// Word's: fixed pads and half the key, standing against the frame.
    Word,
}

/// What a `legendPos="tr"` legend is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopRightLegendRule {
    /// A top one.
    Band,
    /// Word's: a column of entries at the right.
    Column,
}

/// The order of legend entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendOrderRule {
    /// Series order.
    Series,
    /// Reversed where the series stand bottom to top.
    Stack,
}

/// Where a text body's first baseline stands (the drawing rule a chart's text boxes are
/// placed against).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstBaseline {
    /// The measurer's ascent ratio (PowerPoint's).
    Box,
    /// The line box less the face's descent (Word's).
    Descent,
}

/// Which automatic title a chart without title text shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoTitleRule {
    /// Word's: a `c:title` without text reads its sole series' name or Word's own words, and
    /// none unless a `c:title` or `autoTitleDeleted="0"` is stated.
    Word,
    /// PowerPoint's (chart-auto-title-2026-12-09, `windows/chart-titles.json`): with
    /// `autoTitleDeleted="0"` a sole series' name, whether there is a `c:title` without text or
    /// none; else a `c:title` without text reads "Chart Title", and without one there is none.
    PowerPoint,
}

/// How wide a line is that states no width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineWidthRule {
    /// PowerPoint's: so many times the first line of the theme, by the chart's style and what
    /// the line is part of (chart-line-widths-2026-12-30).
    Theme,
    /// Word's: a width for each part, whatever the theme (its theme and style are not measured).
    Word,
}

/// How a chart's letters are kerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KerningRule {
    /// PowerPoint's (chart-letter-pairs-2027-01-02): titles and data labels by the pairs of a slide's
    /// text, from the size `kern` states, else from 12 pt; an axis' labels and a legend's entries never.
    /// Laid out and drawn so.
    TitlesAndDataLabels,
    /// Word's: laid out without kerning, and left to the viewer to kern (Word is not measured).
    Viewer,
}

/// Where the plot area's own line is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotLineRule {
    /// PowerPoint's: over the gridlines, under the marks (chart-line-widths-2026-12-30).
    OverGridlines,
    /// Word's: with the plot area's fill.
    UnderGridlines,
}

/// How one application lays out and draws a chart (fields as `ChartRules` documents them).
#[derive(Debug, Clone, PartialEq)]
pub struct ChartRules {
    /// `powerpoint` or `word`.
    pub name: &'static str,
    /// The drawing rule for a text box's first baseline.
    pub first_baseline: FirstBaseline,
    /// The chart space's fill where its `c:spPr` states none (`RRGGBB`).
    pub chart_fill: Option<&'static str>,
    /// The chart space's line where it states none: `RRGGBB` and width in EMU.
    pub chart_line: Option<(&'static str, f64)>,
    /// The plot area's fill where it states none.
    pub plot_fill: Option<&'static str>,
    /// Where the plot area's own line is painted.
    pub plot_line: PlotLineRule,
    /// The title's band and baseline.
    pub title: TitleRule,
    /// The pads round a side legend.
    pub side_legend: SideLegendRule,
    /// Whether a top legend stands under the title.
    pub legend_under_title: bool,
    /// What a top-right legend is.
    pub top_right_legend: TopRightLegendRule,
    /// Legend entry order.
    pub legend_order: LegendOrderRule,
    /// Whether clustered horizontal bars put the first series at the bottom.
    pub bars_upward: bool,
    /// How wide a line is that states no width.
    pub line_widths: LineWidthRule,
    /// Whether a legend key is outlined with its series' line.
    pub legend_key_outlines: bool,
    /// The automatic title.
    pub auto_title: AutoTitleRule,
    /// The axis, tick and gridline colour (`RRGGBB`) where the chart states Office's chart
    /// style (`c14:style`) and the line none.
    pub chart_style_line: &'static str,
    /// Whether a manual plot layout (`c:plotArea/c:layout/c:manualLayout`) places the plot,
    /// its axis titles standing off the plot's own label bands and a side legend where the
    /// automatic layout puts it.
    pub manual_plot_layout: bool,
    /// Whether a legend's manual layout (`c:legend/c:layout/c:manualLayout`) places a legend
    /// above or below the plot.
    pub manual_legend_layout: bool,
    /// Whether axis titles are laid out and drawn.
    pub axis_titles: bool,
    /// Whether a short plot takes half the shortfall from the band under it.
    pub short_plot: bool,
    /// Whether a rich title takes PowerPoint's own fonts.
    pub rich_title_fonts: bool,
    /// Whether category dates take the region's own separator and short date.
    pub region_dates: bool,
    /// How its letters are kerned.
    pub kerning: KerningRule,
}

impl ChartRules {
    /// How a title or a data label is kerned that states `kern`, points.
    pub(crate) fn kern(&self, stated: Option<f64>) -> Kern {
        match self.kerning {
            KerningRule::TitlesAndDataLabels => Kern::ExactFrom(stated.or(Some(UNSTATED_KERN_PT))),
            KerningRule::Viewer => Kern::Always,
        }
    }

    /// How an axis' labels and a legend's entries are kerned.
    pub(crate) fn names_kern(&self) -> Kern {
        match self.kerning {
            KerningRule::TitlesAndDataLabels => Kern::ExactFrom(None),
            KerningRule::Viewer => Kern::Always,
        }
    }
}

/// PowerPoint, as pptx2svg reproduces it, with what PowerPoint was measured to draw otherwise
/// (`powerpoint/observations/chart-rules-powerpoint.json`): the chart style's grey lines
/// (chart-style-line-2026-12-09), the automatic title (chart-auto-title-2026-12-09), a
/// manual plot layout (chart-manual-layout-2026-12-09) and a legend's
/// (chart-manual-legend-2026-12-09), a negative bar's label
/// (chart-negative-bar-labels-2026-12-09), and horizontal bars' axis labels
/// (chart-bar-axis-labels-2026-12-09, `chart-layout-powerpoint.json`).
pub const POWERPOINT: ChartRules = ChartRules {
    name: "powerpoint",
    first_baseline: FirstBaseline::Box,
    chart_fill: None,
    chart_line: None,
    plot_fill: None,
    plot_line: PlotLineRule::OverGridlines,
    title: TitleRule::Box,
    side_legend: SideLegendRule::Em,
    legend_under_title: true,
    top_right_legend: TopRightLegendRule::Band,
    legend_order: LegendOrderRule::Stack,
    bars_upward: true,
    line_widths: LineWidthRule::Theme,
    legend_key_outlines: false,
    auto_title: AutoTitleRule::PowerPoint,
    chart_style_line: "898989",
    manual_plot_layout: true,
    manual_legend_layout: true,
    axis_titles: true,
    short_plot: false,
    rich_title_fonts: true,
    // powerpoint/observations/chart-locale-powerpoint.json (chart-region-dates-2026-12-25)
    region_dates: true,
    kerning: KerningRule::TitlesAndDataLabels,
};

/// Word, as docx2svg measured it.
pub const WORD: ChartRules = ChartRules {
    name: "word",
    first_baseline: FirstBaseline::Descent,
    chart_fill: Some("FFFFFF"),
    chart_line: Some(("898989", 6350.0)),
    plot_fill: Some("FFFFFF"),
    plot_line: PlotLineRule::UnderGridlines,
    title: TitleRule::Pitch,
    side_legend: SideLegendRule::Word,
    legend_under_title: true,
    top_right_legend: TopRightLegendRule::Column,
    legend_order: LegendOrderRule::Stack,
    bars_upward: true,
    line_widths: LineWidthRule::Word,
    legend_key_outlines: true,
    auto_title: AutoTitleRule::Word,
    chart_style_line: "898989",
    manual_plot_layout: false,
    manual_legend_layout: false,
    axis_titles: true,
    short_plot: true,
    rich_title_fonts: false,
    // unmeasured: as the code writes them
    region_dates: false,
    kerning: KerningRule::Viewer,
};
