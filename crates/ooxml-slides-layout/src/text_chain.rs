//! Owns: where a run's inherited text properties come from -- the layers PowerPoint walks, as
//! measured, ported from ooxml-common's `drawingml/text_chain.py` (pptx2svg 0.3.10 draws
//! with it and pptx-agent 0.1 reports from it). Which layers there are depends on what
//! holds the text:
//! - text in a shape that is not a placeholder walks its own list style, its `fontRef` and
//!   the presentation's `defaultTextStyle` (the master's `otherStyle` is not on its way), and
//!   a style's `defPPr` does not stand in for a level it lacks;
//! - a placeholder walks its own list style, its layout's and its master's placeholders',
//!   the master's `titleStyle`, `bodyStyle` or `otherStyle` (by its type) and
//!   `defaultTextStyle`;
//! - a date, a footer and a slide number ([`is_footer`]) take nothing of the master's
//!   `otherStyle`: after their placeholders comes `defaultTextStyle`, and where nothing states a
//!   face Arial, as in a plain text box (`powerpoint/observations/field-face.json`; decision
//!   footer-text-style-2026-12-29);
//! - a table cell walks its own list style, its table style's `a:tcTxStyle` and the master's
//!   `otherStyle`; `defaultTextStyle` is not on its way, its paragraph properties neither
//!   (`powerpoint/observations/text-superscript.json`, `cells`; decision
//!   table-cell-default-text-2026-12-25);
//! - a notes page's placeholder walks its own list style, the notes master's placeholder's
//!   and the notes master's `notesStyle` (pptx-agent 0.1's `notes_chain`; unmeasured);
//! - a shape of a SmartArt diagram's drawing walks its own list style and its `fontRef` only:
//!   a run stating no size is drawn at [`DEFAULT_SIZE`] where the presentation's
//!   `defaultTextStyle` says 20 pt and the master's `otherStyle` 28 pt, and beside runs of 10
//!   and 24 pt ([`unstated_size`]; probe `smartart_sized_probe.py unsized`, decision
//!   `custT-unsized-run-2026-12-08`).
//!
//! Every layer has a short source name a tool reports ("defaultTextStyle lvl1", "style
//! fontRef", "master bodyStyle lvl2"): [`Layer::source_name`].
//!
//! Must not: read a style or resolve a value (`crate::text`).

use ooxml_colour::SourceColour;

/// What holds a text body, by the chain it walks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// A shape that is not a placeholder: a text box, an autoshape, a group's member.
    Shape,
    /// A placeholder.
    Placeholder,
    /// A table cell.
    TableCell,
    /// A placeholder on a notes page.
    Notes,
    /// A shape of a SmartArt diagram's drawing. Measured (diagram-text-styles-2026-12-08;
    /// powerpoint/observations/diagram-text-styles.json): its text takes nothing from the
    /// presentation's `defaultTextStyle` or the master's `otherStyle` -- not the face, colour,
    /// bold, italic, `lnSpc` or `spcBef` -- where the slide's own text box takes them.
    Diagram,
}

/// The master's text style a placeholder takes its levels from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterStyle {
    /// `p:titleStyle`.
    Title,
    /// `p:bodyStyle`.
    Body,
    /// `p:otherStyle`.
    Other,
    /// A notes master's `p:notesStyle`.
    Notes,
}

impl MasterStyle {
    /// The style for a placeholder of `kind` (`None`: untyped, a content placeholder).
    #[must_use]
    pub fn for_placeholder(kind: Option<&str>) -> MasterStyle {
        match kind.unwrap_or("obj") {
            "title" | "ctrTitle" => MasterStyle::Title,
            "body" | "subTitle" | "obj" => MasterStyle::Body,
            _ => MasterStyle::Other,
        }
    }

    /// Its element's local name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            MasterStyle::Title => "titleStyle",
            MasterStyle::Body => "bodyStyle",
            MasterStyle::Other => "otherStyle",
            MasterStyle::Notes => "notesStyle",
        }
    }
}

/// One layer below a run and its paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// The body's own `a:lstStyle`.
    ListStyle,
    /// The layout placeholder's list style.
    Layout,
    /// The master placeholder's list style.
    Master,
    /// The shape's `p:style/a:fontRef`.
    FontRef,
    /// The table style's `a:tcTxStyle`.
    TableStyle,
    /// The master's text style.
    MasterText(MasterStyle),
    /// The presentation's `p:defaultTextStyle`.
    DefaultTextStyle,
}

impl Layer {
    /// Whether the layer holds one `lvl<n>pPr` per outline level.
    #[must_use]
    pub fn is_levelled(self) -> bool {
        !matches!(self, Layer::FontRef | Layer::TableStyle)
    }

    /// The layer's name: `list style`, `layout`, `master`, `style fontRef`, `table style`,
    /// `master titleStyle`... or `defaultTextStyle`.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Layer::ListStyle => "list style".into(),
            Layer::Layout => "layout".into(),
            Layer::Master => "master".into(),
            Layer::FontRef => "style fontRef".into(),
            Layer::TableStyle => "table style".into(),
            Layer::MasterText(style) => format!("master {}", style.name()),
            Layer::DefaultTextStyle => "defaultTextStyle".into(),
        }
    }

    /// Where a value comes from, as a tool says it: the layer, with the 1-based level for a
    /// levelled one (`defaultTextStyle lvl1` for a level-0 paragraph).
    #[must_use]
    pub fn source_name(self, level: usize) -> String {
        if self.is_levelled() {
            format!("{} lvl{}", self.name(), level + 1)
        } else {
            self.name()
        }
    }
}

/// Whether a placeholder of type `kind` is one of a slide's footer: a date, a footer or a number.
#[must_use]
pub fn is_footer(kind: Option<&str>) -> bool {
    matches!(kind, Some("dt" | "ftr" | "sldNum"))
}

/// The layers below the run and its paragraph, nearest first, for text held by `holder`
/// (a placeholder of type `kind`).
#[must_use]
pub fn layers(holder: Holder, kind: Option<&str>) -> Vec<Layer> {
    match holder {
        Holder::Shape => vec![Layer::ListStyle, Layer::FontRef, Layer::DefaultTextStyle],
        Holder::TableCell => vec![
            Layer::ListStyle,
            Layer::TableStyle,
            Layer::MasterText(MasterStyle::Other),
        ],
        Holder::Placeholder if is_footer(kind) => {
            vec![Layer::ListStyle, Layer::Layout, Layer::Master, Layer::DefaultTextStyle]
        }
        Holder::Placeholder => vec![
            Layer::ListStyle,
            Layer::Layout,
            Layer::Master,
            Layer::MasterText(MasterStyle::for_placeholder(kind)),
            Layer::DefaultTextStyle,
        ],
        Holder::Notes => vec![Layer::ListStyle, Layer::Master, Layer::MasterText(MasterStyle::Notes)],
        Holder::Diagram => vec![Layer::ListStyle, Layer::FontRef],
    }
}

/// The size a run held by `holder` is drawn at where nothing on its way states one, points:
/// [`DEFAULT_SIZE`] in a diagram's drawing and in a table cell (both measured); `None`
/// elsewhere, where the text layout takes the body's first stated size.
#[must_use]
pub fn unstated_size(holder: Holder) -> Option<f64> {
    matches!(holder, Holder::Diagram | Holder::TableCell).then_some(DEFAULT_SIZE)
}

/// The colour a run held by `holder` is drawn in where nothing on its way states one: the theme's
/// text colour in a table cell (measured, as its size); `None` elsewhere, [`DEFAULT_COLOUR`].
#[must_use]
pub fn unstated_colour(holder: Holder) -> Option<SourceColour> {
    (holder == Holder::TableCell).then(|| SourceColour::scheme("tx1"))
}

/// Where a resolved run property comes from: the run itself, its paragraph's `a:defRPr`, or
/// a layer at a 0-based level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The run's own `a:rPr`.
    Run,
    /// The paragraph's `a:pPr/a:defRPr`.
    Paragraph,
    /// A layer, at the paragraph's 0-based level.
    Layer(Layer, usize),
}

impl Source {
    /// Its short name, as pptx-agent 0.1 reports it: `run`, `paragraph`, `master bodyStyle
    /// lvl2`, `style fontRef`.
    #[must_use]
    pub fn source_name(self) -> String {
        match self {
            Source::Run => "run".into(),
            Source::Paragraph => "paragraph".into(),
            Source::Layer(layer, level) => layer.source_name(level),
        }
    }
}

/// Whether a style's `defPPr` stands in for a level it does not have: measured not to for a
/// plain shape's list style and `defaultTextStyle`; kept, unmeasured, for placeholders and
/// table cells.
#[must_use]
pub fn default_paragraph_fallback(holder: Holder) -> bool {
    !matches!(holder, Holder::Shape | Holder::Diagram)
}

/// What a run is drawn in when nothing on the way states it: black, 18 pt.
pub const DEFAULT_COLOUR: &str = "000000";
/// Likewise, its size in points.
pub const DEFAULT_SIZE: f64 = 18.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_holder_walks_its_layers() {
        assert_eq!(
            layers(Holder::Placeholder, Some("ctrTitle")),
            [
                Layer::ListStyle,
                Layer::Layout,
                Layer::Master,
                Layer::MasterText(MasterStyle::Title),
                Layer::DefaultTextStyle
            ]
        );
        assert_eq!(
            layers(Holder::Placeholder, None)[3],
            Layer::MasterText(MasterStyle::Body)
        );
        assert_eq!(
            layers(Holder::Placeholder, Some("pic"))[3],
            Layer::MasterText(MasterStyle::Other)
        );
        for kind in ["dt", "ftr", "sldNum"] {
            assert_eq!(
                layers(Holder::Placeholder, Some(kind)),
                [Layer::ListStyle, Layer::Layout, Layer::Master, Layer::DefaultTextStyle]
            );
        }
        assert!(!layers(Holder::Shape, None).contains(&Layer::MasterText(MasterStyle::Other)));
        assert!(!default_paragraph_fallback(Holder::Shape));
        assert_eq!(Layer::DefaultTextStyle.source_name(0), "defaultTextStyle lvl1");
        assert_eq!(Layer::FontRef.source_name(3), "style fontRef");
        assert_eq!(
            Layer::MasterText(MasterStyle::Body).source_name(1),
            "master bodyStyle lvl2"
        );
        assert_eq!(
            layers(Holder::Notes, Some("body")),
            [Layer::ListStyle, Layer::Master, Layer::MasterText(MasterStyle::Notes)]
        );
        assert_eq!(Source::Run.source_name(), "run");
        assert_eq!(Source::Layer(Layer::Layout, 0).source_name(), "layout lvl1");
    }
}
