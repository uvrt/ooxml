//! Owns: the chart actions that change how the chart part shows its data, as ooxml-edit's
//! `Chart` makes them (`charts/chart.py`): the legend shown at a position or taken away
//! (`set_legend`), how blank points draw (`set_blanks`), the bar plots' gap width
//! (`set_gap_width`), and a series' value labels
//! shown in Office's data-label style or hidden (`set_data_labels`, `_value_labels`).
//!
//! Must not: check the caller's arguments (the handler does, in ooxml-edit's words), or know
//! which application's look a size comes from (the caller gives it).

use super::make::Make;
use super::ChartTree;
use ooxml_base::pystr::py_int;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;

/// The gap a bar plot without `c:gapWidth` draws (`gap_width`).
const DEFAULT_GAP: i64 = 150;

/// Whether a `c:dLbls` shows its points' values (`_labels_show_values`).
#[must_use]
pub fn labels_show_values(holder: Option<&Element>) -> bool {
    let Some(holder) = holder else { return false };
    let on = |e: &Element| matches!(attr(e, "val").unwrap_or("1"), "1" | "true");
    if child(holder, "delete").is_some_and(on) {
        return false;
    }
    child(holder, "showVal").is_some_and(on)
}

impl ChartTree {
    fn chart(&self) -> Option<&Element> {
        child(&self.root, "chart")
    }

    /// Whether the chart has a legend (`has_legend`).
    #[must_use]
    pub fn has_legend(&self) -> bool {
        self.chart().and_then(|c| child(c, "legend")).is_some()
    }

    /// Where the legend is (its `c:legendPos`, `r` where it states none); `None` without a
    /// legend.
    #[must_use]
    pub fn legend_position(&self) -> Option<&str> {
        let legend = self.chart().and_then(|c| child(c, "legend"))?;
        Some(child(legend, "legendPos").and_then(|e| attr(e, "val")).unwrap_or("r"))
    }

    /// Show the legend at `position` (`r`, `l`, `t`, `b`) or, with `None`, take it away
    /// (`set_legend`); nothing where it is so already. Whether the part changed.
    ///
    /// A legend shown elsewhere is moved there as PowerPoint and Word move one (Chart Design >
    /// Add Chart Element > Legend; decision chart-legend-moves-2026-12-10,
    /// powerpoint/observations/chart-legend-moves.json): its position written, its layout
    /// (a manual one too) taken away and it set not to overlap the plot, its look kept.
    /// ooxml-edit returned early, leaving it where it was.
    pub fn set_legend(&mut self, position: Option<&str>) -> bool {
        let shown = match self.legend_position() {
            now if now == position => return false,
            now => now.is_some(),
        };
        let make = Make::of(&self.root);
        self.change_root(|root| {
            let Some(chart) = root.child("chart") else { return };
            match position {
                Some(position) if shown => {
                    let Some(legend) = chart.child("legend") else { return };
                    let like = std::sync::Arc::clone(legend.name());
                    legend
                        .sub(&like, "legendPos", Some(schema::LEGEND))
                        .set_attr("val", position);
                    if let Some(at) = legend.place("layout") {
                        legend.remove(at);
                    }
                    legend.sub(&like, "overlay", Some(schema::LEGEND)).set_attr("val", "0");
                }
                Some(position) => {
                    let legend = make
                        .c("legend")
                        .with(make.c("legendPos").with_attr("val", position))
                        .with(make.c("overlay").with_attr("val", "0"));
                    chart.insert_ordered(Some(schema::CHART), legend);
                }
                None => {
                    if let Some(at) = chart.place("legend") {
                        chart.remove(at);
                    }
                }
            }
        });
        true
    }

    /// Draw blank points as `how` (`gap`, `zero` or `span`: `c:dispBlanksAs`, `set_blanks`,
    /// past its checks); nothing where they draw so already. Whether the part changed.
    pub fn set_blanks(&mut self, how: &str) -> bool {
        let now = self
            .chart()
            .and_then(|c| child(c, "dispBlanksAs"))
            .and_then(|e| attr(e, "val"));
        if now == Some(how) {
            return false;
        }
        self.change_root(|root| {
            let Some(chart) = root.child("chart") else { return };
            let c = std::sync::Arc::clone(chart.name());
            chart.sub(&c, "dispBlanksAs", Some(schema::CHART)).set_attr("val", how);
        });
        true
    }

    /// The bar plots (`c:chart/c:plotArea/c:barChart`).
    fn bar_plots(&self) -> Vec<&Element> {
        self.chart()
            .and_then(|c| child(c, "plotArea"))
            .map(|area| children(area, "barChart").collect())
            .unwrap_or_default()
    }

    /// The first bar plot's gap width (`gap_width`): `None` for a chart with none.
    #[must_use]
    pub fn gap_width(&self) -> Option<i64> {
        let plot = *self.bar_plots().first()?;
        Some(match child(plot, "gapWidth") {
            None => DEFAULT_GAP,
            Some(node) => attr(node, "val").and_then(py_int).unwrap_or(DEFAULT_GAP),
        })
    }

    /// Give every bar plot the gap width `percent` (`set_gap_width`, past its checks).
    /// Whether the part changed.
    pub fn set_gap_width(&mut self, percent: i64) -> bool {
        if self.gap_width() == Some(percent) {
            return false;
        }
        let text = percent.to_string();
        self.change_root(|root| {
            let Some(area) = root.child("chart").and_then(|c| c.child("plotArea")) else {
                return;
            };
            for at in area.places("barChart") {
                if let Some(plot) = area.at(at) {
                    let c = std::sync::Arc::clone(plot.name());
                    plot.sub(&c, "gapWidth", Some(schema::BAR_CHART)).set_attr("val", &text);
                }
            }
        });
        true
    }

    /// Show the values of the series `chosen` as labels (`set_data_labels`) in Office's
    /// style at `size` (hundredths of a point; none: the theme's), in `number_format`
    /// (none: the values' own), their text in `lang`; or hide them, a series whose plot
    /// shows labels given its own deleted ones.
    pub fn set_data_labels(&mut self, show: bool, chosen: &[usize], labels: &LabelLook<'_>) {
        let make = Make::of(&self.root);
        for &series in chosen {
            let Some((path, _)) = self.series(series) else { continue };
            let plot = path.split_last().and_then(|(_, p)| super::path::at(&self.root, p));
            let pie = plot.is_some_and(|p| local(p) == "pieChart");
            let plot_shows = labels_show_values(plot.and_then(|p| child(p, "dLbls")));
            self.change_series(series, |ser| {
                if let Some(at) = ser.place("dLbls") {
                    ser.remove(at);
                }
                if show {
                    ser.insert_ordered(Some(schema::SER), value_labels(&make, labels, pie));
                } else if plot_shows {
                    let hidden = make.c("dLbls").with(make.c("delete").with_attr("val", "1"));
                    ser.insert_ordered(Some(schema::SER), hidden);
                }
            });
        }
    }
}

/// How shown labels look: their size, number format and language.
#[derive(Debug, Clone, Copy)]
pub struct LabelLook<'a> {
    /// Hundredths of a point (`look.data_labels`); `None`: the theme's.
    pub size: Option<u32>,
    /// An Excel format code; `None`: the values' own.
    pub number_format: Option<&'a str>,
    /// The text's language (`lang` on the paragraph's end).
    pub lang: Option<&'a str>,
}

/// `_value_labels`: a series' `c:dLbls` showing its values, in Office's data-label style.
pub(crate) fn value_labels(make: &Make, look: &LabelLook<'_>, pie: bool) -> Owned {
    let mut labels = make.c("dLbls");
    if let Some(format) = look.number_format {
        labels.push(
            make.c("numFmt")
                .with_attr("formatCode", format)
                .with_attr("sourceLinked", "0"),
        );
    }
    let shape = make
        .c("spPr")
        .with(make.a("noFill"))
        .with(make.a("ln").with(make.a("noFill")))
        .with(make.a("effectLst"));
    labels.push(shape);
    labels.push(text_properties(make, look.size, 75000, look.lang));
    for (flag, value) in [
        ("showLegendKey", "0"),
        ("showVal", "1"),
        ("showCatName", "0"),
        ("showSerName", "0"),
        ("showPercent", "0"),
        ("showBubbleSize", "0"),
    ] {
        labels.push(make.c(flag).with_attr("val", value));
    }
    if pie {
        labels.push(make.c("showLeaderLines").with_attr("val", "1"));
    }
    make.top(labels)
}

/// `text_properties` (rotation 0, not a title): `c:txPr` in Office's chart text style, the
/// text colour at `shade`; `sz` left out where `size` is none.
pub(crate) fn text_properties(make: &Make, size: Option<u32>, shade: u32, lang: Option<&str>) -> Owned {
    let body = make
        .a("bodyPr")
        .with_attr("rot", "0")
        .with_attr("spcFirstLastPara", "1")
        .with_attr("vertOverflow", "ellipsis")
        .with_attr("vert", "horz")
        .with_attr("wrap", "square")
        .with_attr("anchor", "ctr")
        .with_attr("anchorCtr", "1");
    let mut defaults = make.a("defRPr");
    if let Some(size) = size {
        defaults.set_attr("sz", &size.to_string());
    }
    for (name, value) in [
        ("b", "0"),
        ("i", "0"),
        ("u", "none"),
        ("strike", "noStrike"),
        ("kern", "1200"),
        ("baseline", "0"),
    ] {
        defaults.set_attr(name, value);
    }
    let colour = make
        .a("schemeClr")
        .with_attr("val", "tx1")
        .with(make.a("lumMod").with_attr("val", &shade.to_string()))
        .with(make.a("lumOff").with_attr("val", &(100_000 - shade).to_string()));
    let defaults = defaults
        .with(make.a("solidFill").with(colour))
        .with(make.a("latin").with_attr("typeface", "+mn-lt"))
        .with(make.a("ea").with_attr("typeface", "+mn-ea"))
        .with(make.a("cs").with_attr("typeface", "+mn-cs"));
    let mut end = make.a("endParaRPr");
    if let Some(lang) = lang.filter(|l| !l.is_empty()) {
        end.set_attr("lang", lang);
    }
    let paragraph = make.a("p").with(make.a("pPr").with(defaults)).with(end);
    make.c("txPr").with(body).with(make.a("lstStyle")).with(paragraph)
}
