//! Owns: what a chart on a slide (or on a layout's or master's template view) resolves
//! through, as pptx2svg 0.3.10 resolves it (`_chart_context`, `_resolve_chart_title_text`):
//! - its colours: the chart's `c:clrMapOvr` over the master's colour map, not over the
//!   slide's (a slide that remaps `bg1`/`tx1` for its own shapes does not remap them for a
//!   chart that states its own mapping); else the slide's;
//! - the theme's faces;
//! - a stated fill or line in those colours, read in the chart's part;
//! - a rich title's text through a plain text box's chain (the master's other style and the
//!   deck's default text style), read in the chart's part.
//!
//! Must not: read the chart part, or lay it out (`ooxml-chart` does, driven by the painter's
//! lowering).

use crate::resolve::{Paint, SheetContext};
use crate::text::ResolvedBody;
use crate::text_chain::Holder;
use ooxml_colour::{effective_colour_map, ColourContext, ColourMap, POWERPOINT};
use ooxml_drawingml::read::theme::FontScheme;
use ooxml_drawingml::resolve::{self, ResolvedOutline};
use ooxml_drawingml::source::{Fill, Outline};
use ooxml_drawingml::text::TextBody;

/// The widest line a file may state, EMU (`ST_LineWidth`).
const WIDEST_LINE: f64 = 20_116_800.0;

/// A chart's resolution on a sheet.
pub struct ChartScope<'s> {
    sheet: &'s SheetContext<'s>,
    colours: Option<ColourContext>,
    part: String,
}

impl<'d> SheetContext<'d> {
    /// The resolution of the chart in `part` shown on the sheet, its `c:clrMapOvr` (local
    /// names, as stated) `over`.
    #[must_use]
    pub fn chart(&self, over: Option<&[(String, String)]>, part: &str) -> ChartScope<'_> {
        let sheet = self;
        let colours = over.map(|over| {
            let over: ColourMap = over.iter().cloned().collect();
            let master = sheet.master.as_ref().and_then(|(m, _)| m.colour_map.as_ref());
            let map = effective_colour_map(&[master, Some(&over)]);
            resolve::colour_context(sheet.theme.as_ref().map(|(t, _)| t.as_ref()), map, POWERPOINT)
        });
        ChartScope {
            sheet: self,
            colours,
            part: part.to_owned(),
        }
    }
}

impl ChartScope<'_> {
    /// The chart's colours.
    #[must_use]
    pub fn colours(&self) -> &ColourContext {
        self.colours.as_ref().unwrap_or(&self.sheet.colours)
    }

    /// The theme's faces.
    #[must_use]
    pub fn fonts(&self) -> Option<&FontScheme> {
        self.sheet.theme.as_ref().map(|(t, _)| &t.fonts)
    }

    /// How wide the first line of the deck's theme is, EMU (not the one of a theme override of
    /// the chart's own, which gives colours only: chart-line-widths-2026-12-30); `None` where it
    /// states no width. Without a theme or a line in it, the width in Office's own themes until
    /// 2023: a guess. A width outside the format's bounds is the nearest one in them: a guess too.
    #[must_use]
    pub fn first_line(&self) -> Option<f64> {
        let theme = self.sheet.theme.as_ref();
        let first = theme.and_then(|(t, _)| t.formats.line_styles.first());
        first.map_or(Some(6_350.0), |line| line.width.map(|w| w.clamp(0.0, WIDEST_LINE)))
    }

    /// A stated fill in the chart's colours, read in its part (a pattern missing a colour
    /// black on white, as PowerPoint takes it).
    #[must_use]
    pub fn fill(&self, fill: &Fill) -> Option<Paint> {
        let fill = fill.as_stated(ooxml_render::POWERPOINT.unstated_pattern_colours)?;
        let name = crate::naming::fill_name(&fill, None, None);
        resolve::fill(self.colours(), &fill, None, None)
            .ok()
            .flatten()
            .map(|fill| Paint {
                fill,
                part: self.part.clone(),
                name,
            })
    }

    /// A stated line in the chart's colours; none for `a:noFill`.
    #[must_use]
    pub fn outline(&self, outline: &Outline) -> Option<ResolvedOutline> {
        let mut line = resolve::outline(self.colours(), outline, None).ok().flatten()?;
        line.width = resolve::powerpoint_line_width(line.width);
        Some(line)
    }

    /// A rich title's text as a plain text box's: the master's other style and the deck's
    /// default text style beneath it (an unstyled title in Arial), in the chart's colours.
    #[must_use]
    pub fn text(&self, body: &TextBody) -> ResolvedBody {
        let sheet = self.sheet;
        sheet.held_text(
            self.colours(),
            body,
            (Holder::Shape, None),
            (None, None),
            None,
            &self.part,
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::resolve::SlideContext;
    use ooxml_colour::SourceColour;
    use ooxml_opc::{Limits, Package};
    use ooxml_slides::Deck;
    use ooxml_xml::view::child;
    use std::sync::Arc;

    /// One clustered column chart on slide 1 (`ppt/charts/chart1.xml`), its title a run that
    /// states nothing.
    const FIXTURE: &[u8] = include_bytes!("../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
    const CHART: &str = "ppt/charts/chart1.xml";

    /// The fixture, slide 1 remapping `tx1` to `lt1` and `bg1` to `dk1` for its own shapes.
    fn remapped() -> Deck {
        let package = Package::open(Arc::from(FIXTURE), &Limits::default()).unwrap();
        let slide = String::from_utf8(package.read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
        let slide = slide.replace(
            "<a:masterClrMapping/>",
            r#"<a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#,
        );
        Deck::read(package.with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))).unwrap()
    }

    fn hex(scope: &ChartScope<'_>, slot: &str) -> String {
        let slot = SourceColour::Scheme {
            slot: slot.into(),
            transforms: Vec::new(),
        };
        scope.colours().resolve(&slot).unwrap().unwrap().hex()
    }

    #[test]
    fn a_chart_s_colour_map_override_stands_over_the_master_s_map_not_the_slide_s() {
        let deck = remapped();
        let slide = SlideContext::new(&deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0])
            .unwrap()
            .unwrap();
        // no override: the slide's own colours
        assert_eq!(
            hex(&slide.sheet.chart(None, CHART), "tx1"),
            hex(&slide.sheet.chart(None, CHART), "lt1")
        );
        // an override naming only bg1: tx1 is the master's again, not the slide's
        let over = [("bg1".to_owned(), "lt1".to_owned())];
        let scope = slide.sheet.chart(Some(&over), CHART);
        assert_eq!(hex(&scope, "tx1"), hex(&scope, "dk1"));
        assert_eq!(hex(&scope, "bg1"), hex(&scope, "lt1"));
    }

    #[test]
    fn a_title_that_states_nothing_is_a_plain_text_box_s_arial() {
        let deck = remapped();
        let slide = SlideContext::new(&deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0])
            .unwrap()
            .unwrap();
        let tree = deck.package().tree(CHART).unwrap().unwrap();
        let root: &ooxml_xml::Element = tree.root();
        let rich = ["chart", "title", "tx", "rich"]
            .iter()
            .try_fold(root, |e, name| child(e, name))
            .unwrap();
        let body = ooxml_drawingml::read::text::text_body(Some(rich)).unwrap();
        let resolved = slide.sheet.chart(None, CHART).text(&body);
        let run = &resolved.paragraphs[0].runs[0];
        assert_eq!(run.text, "Chart contract");
        assert_eq!(run.properties.font_family.as_deref(), Some("Arial"));
        // its size the master's other style's, where it states one: this master's states none
        assert_eq!(run.properties.font_size, None);
    }
}
