//! Owns: the shapes a deck edit adds to a slide, a layout or a master, written as pptx-agent
//! 0.1 writes them (its `authoring` module, measured in PowerPoint there): an autoshape styled
//! by the theme as PowerPoint styles a new one ([`autoshape`]), one of any geometry, styled as an
//! area or as a line ([`drawn_by`], [`Look`]), a text box ([`text_box`]), a
//! connector, its ends glued to shapes' sites where they are ([`connector`]), a table in a
//! graphic frame, its columns and rows sharing the frame evenly ([`table`]), a chart's graphic
//! frame ([`chart_frame`]), each with its
//! durable id stamped from the start; the name PowerPoint gives each
//! ([`default_name`], [`shape_name`]); a part's tree with a new shape last in its shape
//! tree ([`with_shape_added`]), or beside one of its shapes ([`with_shape_beside`]); and a
//! shape's copy under an id of its own ([`copy_as`]).
//!
//! Must not: draw an id (the edit hands one in, from the ledger), write text but the empty
//! paragraph a new shape has, or decide a fill or outline (the tool's, through
//! `ooxml_drawingml::shape_props`).

use crate::ids::{ShapeIndex, STAMP_URI};
use crate::new_parts::{a, p, A, R};
use crate::reshape::{child_path, element_at, node_path, replaced_at};
use crate::stamp::{STAMP_NAMESPACE, STAMP_PREFIX};
use ooxml_drawingml::connectors::{Frame, Kind};
use ooxml_drawingml::shape_props::{preset_geometry, xfrm, Transform};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Children, Element, Name, Node, QName};
use std::sync::Arc;

/// The name PowerPoint gives a shape of a preset its gallery does not offer.
pub const GENERIC_NAME: &str = "Shape";
/// The name of a shape made from a path.
pub const FREEFORM_NAME: &str = "Freeform";
/// The name PowerPoint gives a text box.
pub const TEXT_BOX_NAME: &str = "TextBox";

/// Each preset's English name in PowerPoint (its `strman_f401` table, as 0.1 has it); a
/// preset without one is [`GENERIC_NAME`].
const SHAPE_NAMES: &[(&str, &str)] = &[
    ("line", "Straight Connector"),
    ("triangle", "Isosceles Triangle"),
    ("rtTriangle", "Right Triangle"),
    ("rect", "Rectangle"),
    ("diamond", "Diamond"),
    ("parallelogram", "Parallelogram"),
    ("trapezoid", "Trapezoid"),
    ("pentagon", "Regular Pentagon"),
    ("hexagon", "Hexagon"),
    ("heptagon", "Heptagon"),
    ("octagon", "Octagon"),
    ("decagon", "Decagon"),
    ("dodecagon", "Dodecagon"),
    ("star4", "4-Point Star"),
    ("star5", "5-Point Star"),
    ("star6", "6-Point Star"),
    ("star7", "7-Point Star"),
    ("star8", "8-Point Star"),
    ("star10", "10-Point Star"),
    ("star12", "12-Point Star"),
    ("star16", "16-Point Star"),
    ("star24", "24-Point Star"),
    ("star32", "32-Point Star"),
    ("roundRect", "Rounded Rectangle"),
    ("round1Rect", "Round Single Corner Rectangle"),
    ("round2SameRect", "Round Same Side Corner Rectangle"),
    ("round2DiagRect", "Round Diagonal Corner Rectangle"),
    ("snipRoundRect", "Snip and Round Single Corner Rectangle"),
    ("snip1Rect", "Snip Single Corner Rectangle"),
    ("snip2SameRect", "Snip Same Side Corner Rectangle"),
    ("snip2DiagRect", "Snip Diagonal Corner Rectangle"),
    ("plaque", "Plaque"),
    ("ellipse", "Oval"),
    ("teardrop", "Teardrop"),
    ("homePlate", "Pentagon"),
    ("chevron", "Chevron"),
    ("pie", "Pie"),
    ("blockArc", "Block Arc"),
    ("donut", "Donut"),
    ("noSmoking", "\"No\" Symbol"),
    ("rightArrow", "Right Arrow"),
    ("leftArrow", "Left Arrow"),
    ("upArrow", "Up Arrow"),
    ("downArrow", "Down Arrow"),
    ("stripedRightArrow", "Striped Right Arrow"),
    ("notchedRightArrow", "Notched Right Arrow"),
    ("bentUpArrow", "Bent-Up Arrow"),
    ("leftRightArrow", "Left-Right Arrow"),
    ("upDownArrow", "Up-Down Arrow"),
    ("leftUpArrow", "Left-Up Arrow"),
    ("leftRightUpArrow", "Left-Right-Up Arrow"),
    ("quadArrow", "Quad Arrow"),
    ("leftArrowCallout", "Left Arrow Callout"),
    ("rightArrowCallout", "Right Arrow Callout"),
    ("upArrowCallout", "Up Arrow Callout"),
    ("downArrowCallout", "Down Arrow Callout"),
    ("leftRightArrowCallout", "Left-Right Arrow Callout"),
    ("upDownArrowCallout", "Up-Down Arrow Callout"),
    ("quadArrowCallout", "Quad Arrow Callout"),
    ("bentArrow", "Bent Arrow"),
    ("uturnArrow", "U-Turn Arrow"),
    ("circularArrow", "Circular Arrow"),
    ("curvedRightArrow", "Curved Right Arrow"),
    ("curvedLeftArrow", "Curved Left Arrow"),
    ("curvedUpArrow", "Curved Up Arrow"),
    ("curvedDownArrow", "Curved Down Arrow"),
    ("cube", "Cube"),
    ("can", "Can"),
    ("lightningBolt", "Lightning Bolt"),
    ("heart", "Heart"),
    ("sun", "Sun"),
    ("moon", "Moon"),
    ("smileyFace", "Smiley Face"),
    ("irregularSeal1", "Explosion 1"),
    ("irregularSeal2", "Explosion 2"),
    ("foldedCorner", "Folded Corner"),
    ("bevel", "Bevel"),
    ("frame", "Frame"),
    ("halfFrame", "Half Frame"),
    ("corner", "L-Shape"),
    ("diagStripe", "Diagonal Stripe"),
    ("chord", "Chord"),
    ("arc", "Arc"),
    ("leftBracket", "Left Bracket"),
    ("rightBracket", "Right Bracket"),
    ("leftBrace", "Left Brace"),
    ("rightBrace", "Right Brace"),
    ("bracketPair", "Double Bracket"),
    ("bracePair", "Double Brace"),
    ("straightConnector1", "Straight Arrow Connector"),
    ("bentConnector2", "Elbow Connector"),
    ("bentConnector3", "Elbow Connector"),
    ("bentConnector4", "Elbow Connector"),
    ("bentConnector5", "Elbow Connector"),
    ("curvedConnector2", "Curved Connector"),
    ("curvedConnector3", "Curved Connector"),
    ("curvedConnector4", "Curved Connector"),
    ("curvedConnector5", "Curved Connector"),
    ("callout1", "Line Callout 1 (No Border)"),
    ("callout2", "Line Callout 2 (No Border)"),
    ("callout3", "Line Callout 3 (No Border)"),
    ("accentCallout1", "Line Callout 1 (Accent Bar)"),
    ("accentCallout2", "Line Callout 2 (Accent Bar)"),
    ("accentCallout3", "Line Callout 3 (Accent Bar)"),
    ("borderCallout1", "Line Callout 1"),
    ("borderCallout2", "Line Callout 2"),
    ("borderCallout3", "Line Callout 3"),
    ("accentBorderCallout1", "Line Callout 1 (Border and Accent Bar)"),
    ("accentBorderCallout2", "Line Callout 2 (Border and Accent Bar)"),
    ("accentBorderCallout3", "Line Callout 3 (Border and Accent Bar)"),
    ("wedgeRectCallout", "Rectangular Callout"),
    ("wedgeRoundRectCallout", "Rounded Rectangular Callout"),
    ("wedgeEllipseCallout", "Oval Callout"),
    ("cloudCallout", "Cloud Callout"),
    ("cloud", "Cloud"),
    ("ribbon", "Down Ribbon"),
    ("ribbon2", "Up Ribbon"),
    ("ellipseRibbon", "Curved Down Ribbon"),
    ("ellipseRibbon2", "Curved Up Ribbon"),
    ("verticalScroll", "Vertical Scroll"),
    ("horizontalScroll", "Horizontal Scroll"),
    ("wave", "Wave"),
    ("doubleWave", "Double Wave"),
    ("plus", "Cross"),
    ("flowChartProcess", "Flowchart: Process"),
    ("flowChartDecision", "Flowchart: Decision"),
    ("flowChartInputOutput", "Flowchart: Data"),
    ("flowChartPredefinedProcess", "Flowchart: Predefined Process"),
    ("flowChartInternalStorage", "Flowchart: Internal Storage"),
    ("flowChartDocument", "Flowchart: Document"),
    ("flowChartMultidocument", "Flowchart: Multidocument"),
    ("flowChartTerminator", "Flowchart: Terminator"),
    ("flowChartPreparation", "Flowchart: Preparation"),
    ("flowChartManualInput", "Flowchart: Manual Input"),
    ("flowChartManualOperation", "Flowchart: Manual Operation"),
    ("flowChartConnector", "Flowchart: Connector"),
    ("flowChartPunchedCard", "Flowchart: Card"),
    ("flowChartPunchedTape", "Flowchart: Punched Tape"),
    ("flowChartSummingJunction", "Flowchart: Summing Junction"),
    ("flowChartOr", "Flowchart: Or"),
    ("flowChartCollate", "Flowchart: Collate"),
    ("flowChartSort", "Flowchart: Sort"),
    ("flowChartExtract", "Flowchart: Extract"),
    ("flowChartMerge", "Flowchart: Merge"),
    ("flowChartOnlineStorage", "Flowchart: Stored Data"),
    ("flowChartMagneticTape", "Flowchart: Sequential Access Storage"),
    ("flowChartMagneticDisk", "Flowchart: Magnetic Disk"),
    ("flowChartMagneticDrum", "Flowchart: Direct Access Storage"),
    ("flowChartDisplay", "Flowchart: Display"),
    ("flowChartDelay", "Flowchart: Delay"),
    ("flowChartAlternateProcess", "Flowchart: Alternate Process"),
    ("flowChartOffpageConnector", "Flowchart: Off-page Connector"),
    ("actionButtonBlank", "Action Button: Custom"),
    ("actionButtonHome", "Action Button: Home"),
    ("actionButtonHelp", "Action Button: Help"),
    ("actionButtonInformation", "Action Button: Information"),
    ("actionButtonForwardNext", "Action Button: Forward or Next"),
    ("actionButtonBackPrevious", "Action Button: Back or Previous"),
    ("actionButtonEnd", "Action Button: End"),
    ("actionButtonBeginning", "Action Button: Beginning"),
    ("actionButtonReturn", "Action Button: Return"),
    ("actionButtonDocument", "Action Button: Document"),
    ("actionButtonSound", "Action Button: Sound"),
    ("actionButtonMovie", "Action Button: Movie"),
    ("mathPlus", "Plus"),
    ("mathMinus", "Minus"),
    ("mathMultiply", "Multiply"),
    ("mathDivide", "Division"),
    ("mathEqual", "Equal"),
    ("mathNotEqual", "Not Equal"),
];

/// The name PowerPoint gives a new connector of `kind` (0.1's `_CONNECTOR_NAMES`).
#[must_use]
pub fn connector_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Straight => "Straight Arrow Connector",
        Kind::Elbow => "Elbow Connector",
        Kind::Curved => "Curved Connector",
    }
}

/// The name PowerPoint gives a new shape of `preset`.
#[must_use]
pub fn shape_name(preset: &str) -> &'static str {
    SHAPE_NAMES
        .iter()
        .find(|(name, _)| *name == preset)
        .map_or(GENERIC_NAME, |(_, english)| english)
}

/// `"Rectangle 2"` for a shape whose `cNvPr@id` is 3: PowerPoint numbers one below.
#[must_use]
pub fn default_name(base: &str, id: u64) -> String {
    format!("{base} {}", id.saturating_sub(1))
}

/// A new text box's autofit (`a:bodyPr`'s child).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofit {
    /// The text may overflow (`a:noAutofit`).
    None,
    /// The text shrinks on overflow (`a:normAutofit`).
    Normal,
    /// The box is resized to its text (`a:spAutoFit`).
    Shape,
}

impl Autofit {
    fn tag(self) -> &'static str {
        match self {
            Autofit::None => "noAutofit",
            Autofit::Normal => "normAutofit",
            Autofit::Shape => "spAutoFit",
        }
    }
}

/// What a new shape is: its id (its local id too, stamped), its name, its frame and the
/// language of its text.
#[derive(Debug, Clone, Copy)]
pub struct NewShape<'a> {
    /// Its `cNvPr@id`, from the ledger.
    pub id: u64,
    /// Its name.
    pub name: &'a str,
    /// Its place and size.
    pub frame: Transform,
    /// The language its text takes (`a:endParaRPr@lang`).
    pub language: &'a str,
}

/// Where a connector's end is glued: the `cNvPr@id` of the shape it is on and the index of
/// the site.
pub type Glued<'a> = (&'a str, usize);

/// A new connector (0.1's `connector` and `_write_connections`): `frame` its transform,
/// preset and adjustments; `start` and `end` written as `a:stCxn` and `a:endCxn` (with
/// `a:cxnSpLocks` before them) where glued; styled by the theme as PowerPoint styles a line
/// (the outline `accent1`, the font `tx1`).
#[must_use]
pub fn connector(id: u64, name: &str, frame: &Frame, start: Option<Glued<'_>>, end: Option<Glued<'_>>) -> Element {
    let transform = Transform {
        x: frame.x,
        y: frame.y,
        cx: frame.cx,
        cy: frame.cy,
        rot: frame.rot,
        flip_h: frame.flip_h,
        flip_v: frame.flip_v,
    };
    let properties = p("spPr")
        .with(xfrm(&a_name(), &a_name(), "xfrm", &transform))
        .with(preset_geometry(&a_name(), &frame.preset, &frame.adjustments));
    let mut glue = p("cNvCxnSpPr");
    if start.is_some() || end.is_some() {
        glue.push(a("cxnSpLocks"));
    }
    for (tag, glued) in [("stCxn", start), ("endCxn", end)] {
        if let Some((raw, site)) = glued {
            glue.push(a(tag).with_attr("id", raw).with_attr("idx", &site.to_string()));
        }
    }
    let non_visual = p("nvCxnSpPr").with(stamped(id, name)).with(glue).with(p("nvPr"));
    p("cxnSp")
        .with(non_visual)
        .with(properties)
        .with(style(Style::LINE))
        .close()
}

/// A new autoshape of `preset` with its `a:avLst` `adjustments` (0.1's `autoshape`): styled
/// by the theme as PowerPoint styles one (an `accent1` fill, its outline shaded 15%, its text
/// in the minor font in `lt1`), its text anchored in the middle and centred.
#[must_use]
pub fn autoshape(shape: &NewShape<'_>, preset: &str, adjustments: &[(String, i64)]) -> Element {
    drawn_shape(shape, preset_geometry(&a_name(), preset, adjustments), &Look::Area)
}

/// The presets PowerPoint inserts as lines, without a fill (every autoshape it can insert,
/// inserted and saved: `powerpoint/observations/inserted-shapes.json`).
pub const LINE_LIKE: [&str; 8] = [
    "arc",
    "leftBracket",
    "rightBracket",
    "bracketPair",
    "leftBrace",
    "rightBrace",
    "bracePair",
    "lineInv",
];

/// How the theme styles a new shape.
#[derive(Debug, Clone, Copy)]
pub enum Look<'a> {
    /// Filled, its text in `lt1` (an autoshape).
    Area,
    /// A line without a fill, its text in `tx1`, as PowerPoint styles [`LINE_LIKE`] (measured):
    /// with the references of the theme's default for lines ([`line_default`]) where it has one.
    Line(Option<&'a Element>),
}

/// The style of the theme's own default for new lines (`a:objectDefaults/a:lnDef/a:style`);
/// `None` where it has none, or one that draws no line.
#[must_use]
pub fn line_default(theme: &Element) -> Option<&Element> {
    let style = ["objectDefaults", "lnDef", "style"]
        .into_iter()
        .try_fold(theme, |at, name| child(at, name))?;
    let line = child(style, "lnRef").and_then(|line| attr(line, "idx"))?;
    (line != "0").then_some(style)
}

/// `a:custGeom` or `a:prstGeom` made by `geometry`, which is handed a name in DrawingML's
/// namespace, as a new shape with an autoshape's text (anchored in the middle and centred).
#[must_use]
pub fn drawn_by(shape: &NewShape<'_>, geometry: impl FnOnce(&Name) -> Owned, look: &Look<'_>) -> Element {
    drawn_shape(shape, geometry(&a_name()), look)
}

fn drawn_shape(shape: &NewShape<'_>, geometry: Owned, look: &Look<'_>) -> Element {
    let properties = p("spPr")
        .with(xfrm(&a_name(), &a_name(), "xfrm", &shape.frame))
        .with(geometry);
    let style = match look {
        Look::Area => style(Style::SHAPE),
        Look::Line(None) => style(Style::PLAIN_LINE),
        Look::Line(Some(given)) => style_references(given),
    };
    p("sp")
        .with(non_visual(shape, false))
        .with(properties)
        .with(style)
        .with(text_body(
            p("txBody"),
            &[("rtlCol", "0"), ("anchor", "ctr")],
            None,
            shape.language,
            true,
        ))
        .close()
}

/// A new text box (0.1's `text_box`): no fill, no outline, wrapping on, anchored at the top
/// and aligned left, with `autofit`.
#[must_use]
pub fn text_box(shape: &NewShape<'_>, autofit: Autofit) -> Element {
    let properties = p("spPr")
        .with(xfrm(&a_name(), &a_name(), "xfrm", &shape.frame))
        .with(preset_geometry(&a_name(), "rect", &[]))
        .with(a("noFill"));
    p("sp")
        .with(non_visual(shape, true))
        .with(properties)
        .with(text_body(
            p("txBody"),
            &[("vert", "horz"), ("wrap", "square"), ("rtlCol", "0")],
            Some(autofit),
            shape.language,
            false,
        ))
        .close()
}

/// PowerPoint's own default table style, Medium Style 2 - Accent 1: a new deck's `def`, and
/// the style a new table takes when none is named and the deck names no `def` (0.1's
/// `DEFAULT_TABLE_STYLE`; `Deck::default_table_style` first).
pub const DEFAULT_TABLE_STYLE: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";
/// The name PowerPoint gives a table's frame.
pub const TABLE_NAME: &str = "Table";
/// The `a:ext@uri` of a table column's `a16:colId`.
pub const COLUMN_ID_URI: &str = "{9D8B030D-6E8A-4147-A177-3AD203B41FA5}";
/// The `a:ext@uri` of a table row's `a16:rowId`.
pub const ROW_ID_URI: &str = "{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}";
/// The namespace of `a16:colId` and `a16:rowId`.
pub const A16: &str = "http://schemas.microsoft.com/office/drawing/2014/main";
/// The first number a new table's rows and columns are given (`a16:rowId`, `a16:colId`): the
/// row and column edits number on from the largest (0.1's).
pub const FIRST_GRID_ID: u64 = 10_001;

/// A new `rows` x `columns` table in a graphic frame (0.1's `authoring.table`): its columns
/// and rows sharing the frame evenly ([`even`]), each column and row numbered from
/// [`FIRST_GRID_ID`], each cell an empty paragraph in `language` with an empty `a:tcPr`; a
/// header row and banded rows (`firstRow`, `bandRow`), as PowerPoint inserts one, and the
/// style `style` (a GUID).
#[must_use]
pub fn table(shape: &NewShape<'_>, rows: usize, columns: usize, style: &str) -> Element {
    let mut properties = a("tblPr").with_attr("firstRow", "1").with_attr("bandRow", "1");
    if !style.is_empty() {
        properties.push(a("tableStyleId").with_text(style));
    }
    let mut grid = a("tblGrid");
    for (index, width) in even(shape.frame.cx, columns).into_iter().enumerate() {
        grid.push(grid_id(
            a("gridCol").with_attr("w", &width.to_string()),
            COLUMN_ID_URI,
            "colId",
            FIRST_GRID_ID + index as u64,
        ));
    }
    let mut tbl = a("tbl").with(properties).with(grid);
    for (index, height) in even(shape.frame.cy, rows).into_iter().enumerate() {
        let mut row = a("tr").with_attr("h", &height.to_string());
        for _ in 0..columns {
            let body = text_body(a("txBody"), &[], None, shape.language, false);
            row.push(a("tc").with(body).with(a("tcPr")));
        }
        tbl.push(grid_id(row, ROW_ID_URI, "rowId", FIRST_GRID_ID + index as u64));
    }
    let data = a("graphicData")
        .with_attr("uri", "http://schemas.openxmlformats.org/drawingml/2006/table")
        .with(tbl);
    let locks = p("cNvGraphicFramePr").with(a("graphicFrameLocks").with_attr("noGrp", "1"));
    let non_visual = p("nvGraphicFramePr")
        .with(stamped(shape.id, shape.name))
        .with(locks)
        .with(p("nvPr"));
    p("graphicFrame")
        .with(non_visual)
        .with(xfrm(&p_name(), &a_name(), "xfrm", &shape.frame))
        .with(a("graphic").with(data))
        .close()
}

/// What a new placeholder's text body holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderText<'a> {
    /// One empty paragraph, its end in the language (a slide's placeholder, to fill).
    Empty(&'a str),
    /// The placeholder's name as one run in the language (a layout's, as Slide Master view
    /// shows it and Office's own layouts hold it).
    Name(&'a str),
}

/// What a new placeholder is: its id and name, its `p:ph` type and idx, its own frame (none:
/// it takes its layout's or master's place) and its text.
#[derive(Debug, Clone, Copy)]
pub struct NewPlaceholder<'a> {
    /// Its `cNvPr@id`, from the ledger.
    pub id: u64,
    /// Its name.
    pub name: &'a str,
    /// Its `p:ph@type` (none: a content placeholder).
    pub kind: Option<&'a str>,
    /// Its `p:ph@idx`.
    pub idx: Option<i64>,
    /// Its own place and size.
    pub frame: Option<Transform>,
    /// Its text body.
    pub text: PlaceholderText<'a>,
}

/// A new placeholder (0.1's `outline.draft._new_placeholder` on a slide and
/// `templates.add_placeholder` on a layout): `noGrp`, its `p:ph`, its `spPr` (an `a:xfrm`
/// where it has a frame of its own, else empty) and its text body. Not stamped: 0.1 stamps
/// neither.
#[must_use]
pub fn placeholder(shape: &NewPlaceholder<'_>) -> Element {
    let mut ph = p("ph");
    if let Some(kind) = shape.kind {
        ph.set_attr("type", kind);
    }
    if let Some(idx) = shape.idx {
        ph.set_attr("idx", &idx.to_string());
    }
    let non_visual = p("nvSpPr")
        .with(
            p("cNvPr")
                .with_attr("id", &shape.id.to_string())
                .with_attr("name", shape.name),
        )
        .with(p("cNvSpPr").with(a("spLocks").with_attr("noGrp", "1")))
        .with(p("nvPr").with(ph));
    let mut properties = p("spPr");
    if let Some(frame) = &shape.frame {
        properties.push(xfrm(&a_name(), &a_name(), "xfrm", frame));
    }
    let paragraph = match shape.text {
        PlaceholderText::Empty(language) => a("p").with(a("endParaRPr").with_attr("lang", language)),
        PlaceholderText::Name(language) => a("p").with(
            a("r")
                .with(a("rPr").with_attr("lang", language))
                .with(a("t").with_text(shape.name)),
        ),
    };
    let body = p("txBody").with(a("bodyPr")).with(a("lstStyle")).with(paragraph);
    p("sp").with(non_visual).with(properties).with(body).close()
}

/// The chart namespace (`c:`).
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// A new table or picture `shape` made a placeholder's content, as PowerPoint makes one
/// inserted into it (0.1's `_adopt_placeholder`): a `p:ph` of `kind` and `idx` first in its
/// `p:nvPr`; a picture's locks `noGrp` and `noChangeAspect` (0.1 clears the others). `None`
/// where it has no non-visual properties.
pub fn adopt_placeholder(shape: &mut Owned, kind: Option<&str>, idx: Option<i64>) -> Option<()> {
    let tag = match shape.local() {
        "pic" => "nvPicPr",
        "graphicFrame" => "nvGraphicFramePr",
        _ => "nvSpPr",
    };
    let non_visual = shape.child(tag)?;
    let mut ph = p("ph");
    if let Some(kind) = kind {
        ph.set_attr("type", kind);
    }
    if let Some(idx) = idx {
        ph.set_attr("idx", &idx.to_string());
    }
    non_visual.child("nvPr")?.insert(0, ph);
    if let Some(locks) = non_visual.child("cNvPicPr").and_then(|c| c.child("picLocks")) {
        // 0.1 clears the locks first
        *locks = Owned::like(&locks.name().clone(), "picLocks")
            .with_attr("noGrp", "1")
            .with_attr("noChangeAspect", "1");
    }
    Some(())
}

/// A new chart's graphic frame (0.1's `authoring.chart_frame`, as PowerPoint writes a chart it
/// inserts: no frame locks, an empty `p:nvPr`), its `c:chart` naming the chart part by the
/// relationship `rid`; it declares the `c` prefix (`r` is the slide root's: PowerPoint
/// declares it on `c:chart` too, and adds chartStyle and colors parts, which draw the same
/// without -- `ooxml-oracle/powerpoint/observations/chart-style-parts.json`).
#[must_use]
pub fn chart_frame(shape: &NewShape<'_>, rid: &str) -> Element {
    let chart = Owned::named(Some("c"), "chart", Some(C))
        .declaring("c", C)
        .with_ns_attr(("r", R), "id", rid);
    let non_visual = p("nvGraphicFramePr")
        .with(stamped(shape.id, shape.name))
        .with(p("cNvGraphicFramePr"))
        .with(p("nvPr"));
    p("graphicFrame")
        .with(non_visual)
        .with(xfrm(&p_name(), &a_name(), "xfrm", &shape.frame))
        .with(a("graphic").with(a("graphicData").with_attr("uri", C).with(chart)))
        .close()
}

/// `count` sizes adding up to exactly `total`, as even as whole EMU allow (0.1's `_even`:
/// each boundary rounded half to even).
#[must_use]
pub fn even(total: i64, count: usize) -> Vec<i64> {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "EMU and counts far below 2^52, as 0.1's floats"
    )]
    let boundary = |i: usize| (i as f64 * total as f64 / count as f64).round_ties_even() as i64;
    (0..count).map(|i| boundary(i + 1) - boundary(i)).collect()
}

/// `parent` with its `a:extLst` holding `a16:<tag>` numbered `value` under `uri` (0.1's
/// `_ext_id`).
#[must_use]
pub fn grid_id(parent: Owned, uri: &str, tag: &str, value: u64) -> Owned {
    let id = Owned::named(Some("a16"), tag, Some(A16))
        .declaring("a16", A16)
        .with_attr("val", &value.to_string());
    parent.with(a("extLst").with(a("ext").with_attr("uri", uri).with(id)))
}

/// `root` (a slide's, layout's or master's part) with `shape` last in its shape tree, before
/// the tree's `p:extLst` (0.1's `append_in_order`); `None` where it has no shape tree.
#[must_use]
pub fn with_shape_added(root: &Element, shape: Element) -> Option<Element> {
    with_shapes_added(root, vec![shape])
}

/// `root` with `shapes` last in its shape tree, in their order, as [`with_shape_added`] adds
/// one; `None` where it has no shape tree.
#[must_use]
pub fn with_shapes_added(root: &Element, shapes: Vec<Element>) -> Option<Element> {
    let nodes = child_path(root, &["cSld", "spTree"])?;
    let tree = element_at(root, &nodes)?;
    replaced_at(root, &nodes, appended(tree, shapes))
}

/// `root` with `shape` last in the container (the shape tree, or a group) holding its shape
/// `local`, before the container's `p:extLst` (0.1's `duplicate`: `append_in_order` into
/// the original's parent); `None` where the part has no such shape.
#[must_use]
pub fn with_shape_beside(root: &Element, local: &str, shape: Element) -> Option<Element> {
    let index = ShapeIndex::of_part(root);
    let path = &index.find(local)?.path;
    let (_, parent) = path.split_last()?;
    if parent.is_empty() {
        return with_shape_added(root, shape);
    }
    let nodes = node_path(root, parent)?;
    let group = element_at(root, &nodes)?;
    replaced_at(root, &nodes, appended(group, vec![shape]))
}

/// `container` with `shapes` last among its children, before its `p:extLst`.
fn appended(container: &Element, shapes: Vec<Element>) -> Element {
    let mut nodes = container.children().to_vec();
    let at = nodes
        .iter()
        .position(|n| n.as_element().is_some_and(|e| local(e) == "extLst"))
        .unwrap_or(nodes.len());
    nodes.splice(at..at, shapes.into_iter().map(|shape| Node::Element(Arc::new(shape))));
    container.with_children(Children::from_vec(nodes))
}

/// `shape` (a `p:sp`) as a copy of it is, under the id `id` (0.1's `duplicate` of one shape):
/// its `p:cNvPr@id` that, its identity -- the tools' stamp, PowerPoint's `a16:creationId` --
/// left behind, everything else kept ([`crate::copies::renumbered`]); `None` where it has no
/// `p:cNvPr`.
#[must_use]
pub fn copy_as(shape: &Element, id: u64) -> Option<Element> {
    (crate::copies::shape_count(shape) > 0).then(|| crate::copies::renumbered(shape, &[id]))
}

/// A group of `members`, made together with it: its frame, and its child space with it, the
/// box they take (left, top, width, height), so that each is where it says.
#[must_use]
pub fn group(id: u64, name: &str, (x, y, cx, cy): (i64, i64, i64, i64), members: Vec<Element>) -> Element {
    let pair = |tag: &str, (n1, v1): (&str, i64), (n2, v2): (&str, i64)| {
        a(tag).with_attr(n1, &v1.to_string()).with_attr(n2, &v2.to_string())
    };
    let transform = a("xfrm")
        .with(pair("off", ("x", x), ("y", y)))
        .with(pair("ext", ("cx", cx), ("cy", cy)))
        .with(pair("chOff", ("x", x), ("y", y)))
        .with(pair("chExt", ("cx", cx), ("cy", cy)));
    let non_visual = p("nvGrpSpPr")
        .with(stamped(id, name))
        .with(p("cNvGrpSpPr"))
        .with(p("nvPr"));
    let group = p("grpSp").with(non_visual).with(p("grpSpPr").with(transform)).close();
    let mut nodes = group.children().to_vec();
    nodes.extend(members.into_iter().map(|m| Node::Element(Arc::new(m))));
    group.with_children(Children::from_vec(nodes))
}

/// A new shape's `p:cNvPr`, its id stamped (0.1's `_stamped_cnv_pr`).
fn stamped(id: u64, name: &str) -> Owned {
    let id = id.to_string();
    let stamp = Owned::named(Some(STAMP_PREFIX), "id", Some(STAMP_NAMESPACE))
        .declaring(STAMP_PREFIX, STAMP_NAMESPACE)
        .with_attr("val", &id);
    p("cNvPr")
        .with_attr("id", &id)
        .with_attr("name", name)
        .with(a("extLst").with(a("ext").with_attr("uri", STAMP_URI).with(stamp)))
}

/// `p:nvSpPr` with the shape's stamped `p:cNvPr`.
fn non_visual(shape: &NewShape<'_>, text_box: bool) -> Owned {
    let properties = stamped(shape.id, shape.name);
    let kind = if text_box {
        p("cNvSpPr").with_attr("txBox", "1")
    } else {
        p("cNvSpPr")
    };
    p("nvSpPr").with(properties).with(kind).with(p("nvPr"))
}

/// A new shape's theme references (0.1's `_style` arguments): the line's index and shade,
/// the fill's and the effect's index, the font's colour.
struct Style {
    line: (&'static str, Option<&'static str>),
    fill: &'static str,
    effect: &'static str,
    font: &'static str,
}

impl Style {
    /// An autoshape's.
    const SHAPE: Style = Style {
        line: ("2", Some("15000")),
        fill: "1",
        effect: "0",
        font: "lt1",
    };
    /// A line-like shape's in a theme without a default for lines.
    const PLAIN_LINE: Style = Style {
        line: ("1", None),
        fill: "0",
        effect: "0",
        font: "tx1",
    };
    /// A connector's.
    const LINE: Style = Style {
        line: ("2", None),
        fill: "0",
        effect: "1",
        font: "tx1",
    };
}

/// The references of a theme's default style (`a:style`) as a shape's `p:style`; its fill's
/// index 0, for a line has none.
fn style_references(given: &Element) -> Owned {
    fn copied(element: &Element) -> Owned {
        let mut out = a(local(element));
        for attribute in element.attributes() {
            out.set_attr(attribute.name.local(), &attribute.value);
        }
        element.child_elements().fold(out, |out, c| out.with(copied(c)))
    }
    let mut out = p("style");
    for tag in ["lnRef", "fillRef", "effectRef", "fontRef"] {
        let Some(reference) = child(given, tag) else {
            return style(Style::PLAIN_LINE);
        };
        let mut reference = copied(reference);
        if tag == "fillRef" {
            reference.set_attr("idx", "0");
        }
        out.push(reference);
    }
    out
}

/// `holder` with an autoshape's references, as a theme's default for shapes states them.
pub(crate) fn shape_style(holder: Owned) -> Owned {
    styled(holder, Style::SHAPE)
}

/// A new shape's `p:style` (0.1's `_style`), every reference in `accent1`.
fn style(style: Style) -> Owned {
    styled(p("style"), style)
}

fn styled(holder: Owned, style: Style) -> Owned {
    let scheme = |tag: &str, idx: &str, shade: Option<&str>| {
        let mut colour = a("schemeClr").with_attr("val", "accent1");
        if let Some(shade) = shade {
            colour.push(a("shade").with_attr("val", shade));
        }
        a(tag).with_attr("idx", idx).with(colour)
    };
    holder
        .with(scheme("lnRef", style.line.0, style.line.1))
        .with(scheme("fillRef", style.fill, None))
        .with(scheme("effectRef", style.effect, None))
        .with(
            a("fontRef")
                .with_attr("idx", "minor")
                .with(a("schemeClr").with_attr("val", style.font)),
        )
}

/// A new shape's text body `body` (`p:txBody`, or a table cell's `a:txBody`): one empty
/// paragraph (0.1's `_text_body`).
fn text_body(
    body: Owned,
    attributes: &[(&str, &str)],
    autofit: Option<Autofit>,
    language: &str,
    centred: bool,
) -> Owned {
    let mut properties = a("bodyPr");
    for (name, value) in attributes {
        properties.set_attr(name, value);
    }
    if let Some(autofit) = autofit {
        properties.push(a(autofit.tag()));
    }
    let mut paragraph = a("p");
    if centred {
        paragraph.push(a("pPr").with_attr("algn", "ctr"));
    }
    paragraph.push(a("endParaRPr").with_attr("lang", language));
    body.with(properties).with(a("lstStyle")).with(paragraph)
}

/// A name in PresentationML's namespace with the `p` prefix.
fn p_name() -> Name {
    Arc::new(QName::new(Some("p"), "p", Some(crate::new_parts::P)))
}

/// A name in DrawingML's namespace with the `a` prefix.
fn a_name() -> Name {
    Arc::new(QName::new(Some("a"), "a", Some(A)))
}

#[cfg(test)]
mod tests;
