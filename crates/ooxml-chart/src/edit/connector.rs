//! Owns: the line to a dot chart's dots ([`crate::dots::Connector`]) as a line plot states
//! it -- error bars of all of a dot's value back to the axis ([`axis_line`]), high-low lines
//! between a category's dots ([`range_line`]) -- and its look changed
//! ([`ChartTree::style_connector`]).
//!
//! Must not: know whether the chart lies (its view is a line plot either way).

use super::create::parts::{fill, scheme, sp};
use super::format::{chart_colour, points_to_emu, set_line};
use super::make::Make;
use super::{ChartTree, DataError, SeriesFormat};
use crate::dots::{connector, Connector};
use ooxml_xml::owned::{Order, Owned};

/// `c:errBars`' sequence.
const ERROR_BARS: Order = &[
    &["errDir"],
    &["errBarType"],
    &["errValType"],
    &["noEndCap"],
    &["plus"],
    &["minus"],
    &["val"],
    &["spPr"],
    &["extLst"],
];
/// `c:hiLowLines`' sequence.
const LINES: Order = &[&["spPr"]];

/// A connector's shape: 1.5 pt at 35% of the text colour, which leaves the dots before it.
fn shape(make: &Make) -> Owned {
    let colour = scheme(make, "tx1", &[("lumMod", 35_000), ("lumOff", 65_000)]);
    let line = make
        .a("ln")
        .with_attr("w", "19050")
        .with_attr("cap", "flat")
        .with(fill(make, colour))
        .with(make.a("round"));
    sp(make, vec![line])
}

/// The line from the axis to each dot of a series.
pub(crate) fn axis_line(make: &Make) -> Owned {
    let set = |name: &str, value: &str| make.c(name).with_attr("val", value);
    make.c("errBars")
        .with(set("errBarType", "minus"))
        .with(set("errValType", "percentage"))
        .with(set("noEndCap", "1"))
        .with(set("val", "100"))
        .with(shape(make))
}

/// The line between a category's lowest and highest dot.
pub(crate) fn range_line(make: &Make) -> Owned {
    make.c("hiLowLines").with(shape(make))
}

impl ChartTree {
    /// Give the connector of a dot chart the `line`, `line_width` and `dash` of `look`: that
    /// of `series` where each dot has a line of its own, else the chart's one.
    ///
    /// # Errors
    /// [`DataError`] for a colour or a width that is none.
    pub fn style_connector(&mut self, series: usize, look: &SeriesFormat) -> Result<(), DataError> {
        let colour = look.line.as_ref().and_then(Option::as_deref);
        let colour = colour.map(chart_colour).transpose()?;
        let width = look.line_width.map(points_to_emu).transpose()?;
        let make = Make::of(&self.root);
        let give = |owner: Option<&mut Owned>, order: Order| {
            if let Some(owner) = owner {
                let shape = owner.child_or_insert("spPr", Some(order), || make.c("spPr"));
                set_line(
                    shape,
                    &make,
                    colour.as_ref(),
                    look.line.is_none(),
                    width,
                    look.dash.as_deref(),
                );
            }
        };
        if connector(&self.root) == Some(Connector::Range) {
            self.change_root(|root| {
                let area = root.child("chart").and_then(|c| c.child("plotArea"));
                let plot = area.and_then(|a| a.child("lineChart"));
                give(plot.and_then(|p| p.child("hiLowLines")), LINES);
            });
        } else {
            self.change_series(series, |ser| give(ser.child("errBars"), ERROR_BARS));
        }
        Ok(())
    }
}
