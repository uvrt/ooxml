//! Owns: a drawing's text on the slide: laid out once as it is to know its height and its line
//! distance, then each text box put so that its baselines are the SVG's; and a text that stands
//! in the middle of a shape moved into it, where it then shows the same lines in the same
//! place -- its line breaks kept, so that a wider shape keeps its lines, and wrapping on, so that
//! new text stays inside. A text that stays apart over a shape is counted, with why.
//!
//! Must not: lay text out itself (`ooxml_slides_layout` does).

use super::super::emu;
use super::{Kind, Node};
use crate::edit::Working;
use crate::text::spec::with_lines;
use ooxml_drawingml::svg_design::{Form, Shape, TextBlock};
use ooxml_drawingml::text_format::{FrameFormat, ParagraphFormat, RunFormat};
use ooxml_slides::new_shapes::{text_box, Autofit, NewShape};
use ooxml_slides_layout::fit::TextFit;
use ooxml_tools::ToolError;
use ooxml_xml::Element;
use std::collections::{BTreeMap, HashMap};

/// Points in a pixel of the layout.
const PIXEL: f64 = 0.75;
/// EMU per point.
const EMU: f64 = 12_700.0;
/// How wide a text of several lines is laid out to be measured, points.
const UNMEASURED: f64 = 20_000.0;
/// PowerPoint's own insets, points: at the sides, above and below.
const INSETS: (f64, f64) = (7.2, 3.6);

/// Lays `nodes` out on the slide: each one's text by its shape's id.
type Trial<'t> = &'t dyn Fn(&mut Working, &[Node]) -> Result<HashMap<u64, Laid>, ToolError>;

/// A text laid out, in points.
#[derive(Debug, Clone, Default)]
pub(super) struct Laid {
    width: f64,
    height: f64,
    /// Its first baseline below its box's top.
    first: f64,
    /// Its first baseline on the slide.
    baseline: f64,
    /// Each baseline below the first.
    lines: Vec<f64>,
}

impl Laid {
    pub(super) fn of(fit: &TextFit) -> Option<Laid> {
        let column = fit.layout.columns.first()?;
        let first = column.y_start * PIXEL;
        let top = fit.frame.offset_y / EMU;
        Some(Laid {
            width: column.lines.iter().map(|l| l.width).fold(0.0, f64::max) * PIXEL,
            height: column.text_height * PIXEL,
            first,
            baseline: top + first,
            lines: column.lines.iter().map(|l| l.baseline * PIXEL).collect(),
        })
    }
}

/// A text's lines, how far apart they are set, and how they were laid out.
#[derive(Debug, Clone)]
pub(super) struct Words {
    pub block: TextBlock,
    /// Line spacing, times single.
    spacing: Option<f64>,
    laid: Laid,
}

impl Words {
    pub(super) fn new(block: TextBlock) -> Words {
        Words {
            block,
            spacing: None,
            laid: Laid::default(),
        }
    }

    /// The largest size in it, points.
    fn size(&self) -> f64 {
        self.block.lines.iter().flatten().map(|r| r.size).fold(1.0, f64::max)
    }

    /// Its text box's frame before it is turned: left, top, width, height. One of several lines
    /// wraps, as wide as the longest and a letter more; one line runs on.
    pub(super) fn frame(&self) -> [f64; 4] {
        let more = match (self.block.lines.len(), self.laid.width > 0.0) {
            (1, _) => 0.0,
            (_, true) => self.size(),
            // (not laid out yet: wide enough that no line wraps)
            (_, false) => UNMEASURED,
        };
        let (w, h) = (self.laid.width + more, self.laid.height);
        let left = -w * f64::from(self.block.side + 1) / 2.0;
        // from its place on the first baseline to its middle, turned with it
        let (dx, dy) = (left + w / 2.0, h / 2.0 - self.laid.first);
        let (sin, cos) = self.block.degrees.to_radians().sin_cos();
        let middle = (
            self.block.at.0 + dx * cos - dy * sin,
            self.block.at.1 + dx * sin + dy * cos,
        );
        [middle.0 - w / 2.0, middle.1 - h / 2.0, w, h]
    }

    /// `shape` with these lines in it.
    fn within(&self, shape: &Element, align: &'static str, frame: &FrameFormat) -> Option<Element> {
        let mut lines = Vec::new();
        for line in &self.block.lines {
            let mut runs = Vec::new();
            for run in line {
                let format = RunFormat {
                    bold: run.bold.then_some(true),
                    italic: run.italic.then_some(true),
                    underline: run.underline.then_some(true),
                    strike: run.strike.then_some(true),
                    size: Some(run.size),
                    font: run.families.first().cloned(),
                    colour: Some(super::paint::spec(&run.colour).ok()?),
                    ..RunFormat::default()
                };
                runs.push((run.text.clone(), format));
            }
            lines.push(runs);
        }
        let format = ParagraphFormat {
            align: Some(align),
            line_spacing: self.spacing,
            ..ParagraphFormat::default()
        };
        with_lines(shape, &lines, &format, frame)
    }

    /// The text box of these lines.
    pub(super) fn text_box(&self, node: &Node, language: &str) -> Option<Element> {
        let shape = NewShape {
            id: node.id,
            name: &node.name,
            frame: super::paint::framed(self.frame(), self.block.degrees),
            language,
        };
        let frame = FrameFormat {
            insets: Some([0; 4]),
            anchor: Some("t"),
            wrap: Some(self.block.lines.len() > 1),
            ..FrameFormat::default()
        };
        let align = match self.block.side {
            0 => "ctr",
            1 => "r",
            _ => "l",
        };
        self.within(&text_box(&shape, Autofit::None), align, &frame)
    }

    /// The element of `shape` with these lines in its middle; its insets PowerPoint's own, less
    /// where the text needs the room.
    pub(super) fn inside(&self, element: &Element, shape: &Shape) -> Option<Element> {
        let (across, down) = room(shape);
        let inset = |room: f64, text: f64, own: f64| emu(((room - text) / 2.0 - 0.5).clamp(0.0, own));
        let (side, end) = (
            inset(across, self.laid.width, INSETS.0),
            inset(down, self.laid.height, INSETS.1),
        );
        let frame = FrameFormat {
            insets: Some([side, end, side, end]),
            anchor: Some("ctr"),
            wrap: Some(true),
            ..FrameFormat::default()
        };
        self.within(element, "ctr", &frame)
    }
}

/// How wide and tall the text area of `shape` is, points.
fn room(shape: &Shape) -> (f64, f64) {
    let shorter = std::f64::consts::FRAC_1_SQRT_2;
    match &shape.form {
        Form::Preset {
            name,
            frame: [.., w, h],
            corner,
            ..
        } => {
            let share = match *name {
                "ellipse" => shorter,
                "diamond" => 0.5,
                _ => 1.0,
            };
            // (a rounded rectangle's text area begins where its corners' arcs are halfway)
            #[allow(clippy::cast_precision_loss, reason = "at most half of 100,000")]
            let arc = corner.unwrap_or(0) as f64 / 100_000.0 * w.min(*h) * 2.0 * (1.0 - shorter);
            (w * share - arc, h * share - arc)
        }
        Form::Path(path) => {
            let [x0, y0, x1, y1] = super::extent(path);
            (x1 - x0, y1 - y0)
        }
        Form::Line(..) => (0.0, 0.0),
    }
}

/// Why each text that stands over a shape is not in it, with how many.
pub(super) type Stayed = BTreeMap<&'static str, usize>;

/// `nodes` with every text where the SVG has it, those that stand in a shape in it (none where
/// `apart`); and why the others over a shape stay apart.
pub(super) fn settled(
    working: &mut Working,
    mut nodes: Vec<Node>,
    slide: (f64, f64),
    apart: bool,
    trial: Trial<'_>,
) -> Result<(Vec<Node>, Stayed), ToolError> {
    let mut all = Vec::new();
    super::every(&nodes, &mut all);
    if !all.iter().any(|n| matches!(n.kind, Kind::Text(_))) {
        return Ok((nodes, Stayed::new()));
    }
    let laid = trial(working, &nodes)?;
    let mut spaced = false;
    each_text(&mut nodes, &mut |id, words| {
        words.laid = laid.get(&id).cloned().unwrap_or_default();
        if let (Some(pitch), Some(natural)) = (words.block.pitch, words.laid.lines.get(1)) {
            words.spacing = Some((pitch / natural * 1000.0).round() / 1000.0).filter(|s| *s != 1.0 && *s > 0.0);
            spaced |= words.spacing.is_some();
        }
    });
    if spaced {
        let laid = trial(working, &nodes)?;
        each_text(&mut nodes, &mut |id, words| {
            words.laid = laid.get(&id).cloned().unwrap_or_default();
        });
    }
    // (moving text into the shape it stands in is the next step)
    let _ = (slide, apart);
    Ok((nodes, Stayed::new()))
}

fn each_text(nodes: &mut [Node], change: &mut dyn FnMut(u64, &mut Words)) {
    for node in nodes {
        match &mut node.kind {
            Kind::Text(words) => change(node.id, words),
            Kind::Group(members) => each_text(members, change),
            Kind::Shape(..) => {}
        }
    }
}
