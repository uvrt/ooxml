//! Owns: a drawing's text on the slide: laid out once as it is to know its height and its line
//! distance, then each text box put so that its baselines are the SVG's; and a text that stands
//! in the middle of a shape, or is the one thing in the box of a group, moved into it, where it then
//! shows the same lines in the same place ([`Stand`]) -- its line breaks kept, so that a wider shape keeps its lines, and wrapping on, so that
//! new text stays inside. A text that stays apart over a shape is counted, with why. One with a
//! width of its own wraps there in a box as wide, or in its shape at that width, and its lines
//! and height are what the layout says of it.
//!
//! Must not: lay text out itself (`ooxml_slides_layout` does).

use super::super::emu;
use super::looks::{cornered, over};
use super::paint::Unnamed;
use super::{bounds, Box4, Kind, Node};
use crate::edit::Working;
use crate::text::spec::with_lines;
use ooxml_drawingml::layout::Anchor;
use ooxml_drawingml::svg_design::{Alt, Dress, Form, Measured, Place, RunLook, Shape, TextBlock};
use ooxml_drawingml::text_format::{FrameFormat, ParagraphFormat, RunFormat};
use ooxml_slides::new_shapes::{text_box, Autofit, NewShape};
use ooxml_slides_layout::fit::TextFit;
use ooxml_tools::ToolError;
use ooxml_xml::Element;
use std::collections::{BTreeMap, HashMap};
use std::mem::take;

/// Points in a pixel of the layout.
const PIXEL: f64 = 0.75;
/// EMU per point.
const EMU: f64 = 12_700.0;
/// How wide a text of several lines is laid out to be measured, points.
const UNMEASURED: f64 = 20_000.0;
/// PowerPoint's own insets, points: at the sides, above and below.
const INSETS: (f64, f64) = (7.2, 3.6);

/// What a line has to spare in its shape, points, so that one as wide as its room does not wrap where
/// PowerPoint sets it a little wider.
const SPARE: f64 = 1.0;
/// How far a text may reach past its shape's text area and be in it, points.
const PAST: f64 = 0.5;

/// Where a text stands in its shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stand {
    align: &'static str,
    anchor: &'static str,
    /// Left, top, right, bottom, points.
    insets: [f64; 4],
}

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
    /// Where its letters begin on the slide, furthest left.
    left: f64,
    /// Each baseline below the first.
    lines: Vec<f64>,
}

impl Laid {
    pub(super) fn of(fit: &TextFit) -> Option<Laid> {
        let column = fit.layout.columns.first()?;
        let first = column.y_start * PIXEL;
        let top = (fit.frame.offset_y + fit.area_offset.1) / EMU;
        let from = (fit.frame.offset_x + fit.area_offset.0) / EMU;
        let begins = column.lines.iter().map(|line| match line.anchor {
            Anchor::Start => line.x,
            Anchor::Middle => line.x - line.width / 2.0,
            Anchor::End => line.x - line.width,
        });
        Some(Laid {
            width: column.lines.iter().map(|l| l.width).fold(0.0, f64::max) * PIXEL,
            height: column.text_height * PIXEL,
            first,
            baseline: top + first,
            left: from + begins.reduce(f64::min).unwrap_or(0.0) * PIXEL,
            lines: column.lines.iter().map(|l| l.baseline * PIXEL).collect(),
        })
    }
}

/// A text's lines, how far apart they are set, and how they were laid out.
#[derive(Debug, Clone)]
pub(super) struct Words {
    pub block: TextBlock,
    /// The faces its runs that name none are in.
    pub unnamed: Unnamed,
    /// Whether the shape it stands over has room for it, where that was looked at.
    pub fits: Option<bool>,
    /// Where it stands in the shape it went into.
    stand: Option<Stand>,
    /// Line spacing, times single.
    spacing: Option<f64>,
    laid: Laid,
}

impl Words {
    pub(super) fn new(block: TextBlock) -> Words {
        Words {
            block,
            unnamed: Unnamed::default(),
            fits: None,
            stand: None,
            spacing: None,
            laid: Laid::default(),
        }
    }

    /// The look its text has, where some of that is the look's.
    pub(super) fn look(&self) -> Option<&RunLook> {
        let mut looks = self.block.lines.iter().flatten().filter_map(|run| run.look.as_ref());
        looks.find(|look| look.size || look.bold || look.italic || look.colour)
    }

    /// The largest size in it, points.
    pub(super) fn size(&self) -> f64 {
        self.block.lines.iter().flatten().map(|r| r.size).fold(1.0, f64::max)
    }

    /// How many lines it takes.
    pub(super) fn lines(&self) -> usize {
        self.laid.lines.len()
    }

    /// Its text box's frame before it is turned: left, top, width, height. One of several lines
    /// wraps, as wide as the longest and a letter more; one line runs on; one with a width of its
    /// own is as wide as that.
    pub(super) fn frame(&self) -> [f64; 4] {
        let more = match (self.block.lines.len(), self.laid.width > 0.0) {
            (1, _) => 0.0,
            (_, true) => self.size(),
            // (not laid out yet: wide enough that no line wraps)
            (_, false) => UNMEASURED,
        };
        let w = self.block.width.unwrap_or(self.laid.width + more);
        let h = self.laid.height;
        let left = -w * f64::from(self.block.side + 1) / 2.0;
        // from its place on the first baseline to its middle, turned with it
        let (dx, dy) = (left + w / 2.0, h / 2.0 - self.laid.first);
        let (sin, cos) = self.block.degrees.to_radians().sin_cos();
        let (x, y) = (self.block.at.0 - w / 2.0, self.block.at.1 - h / 2.0);
        [x + dx * cos - dy * sin, y + dx * sin + dy * cos, w, h]
    }

    /// Where its letters are, unturned: left, top, right, bottom.
    pub(super) fn shown(&self) -> Box4 {
        let [_, top, _, height] = self.frame();
        let width = self.laid.width;
        let left = self.block.at.0 - width * f64::from(self.block.side + 1) / 2.0;
        [left, top, left + width, top + height]
    }

    /// `shape` with these lines in it, a run that names no face in `unnamed`; what a run has from the
    /// look of the shape (`worn`) left to that, and what it has against it said.
    fn within(
        &self,
        shape: &Element,
        (unnamed, worn): (Option<&String>, Option<&Dress>),
        align: &'static str,
        frame: &FrameFormat,
    ) -> Option<Element> {
        let mut lines = Vec::new();
        let text = worn.and_then(|dress| dress.text.as_ref());
        for line in &self.block.lines {
            let mut runs = Vec::new();
            for run in line {
                let same = |look: &&RunLook| worn.is_some_and(|dress| dress.name == look.dress.name);
                let look = run.look.as_ref().filter(same);
                let stated = |on: bool, looks: Option<bool>, of_look: bool| match looks {
                    Some(_) => (!of_look).then_some(on),
                    None => on.then_some(true),
                };
                let format = RunFormat {
                    bold: stated(run.bold, text.and_then(|t| t.bold), look.is_some_and(|l| l.bold)),
                    italic: stated(run.italic, text.and_then(|t| t.italic), look.is_some_and(|l| l.italic)),
                    underline: run.underline.then_some(true),
                    strike: run.strike.then_some(true),
                    size: (!look.is_some_and(|l| l.size)).then_some(run.size),
                    // (none is what the shape's text has anyway)
                    spacing: run.spacing.filter(|s| *s != 0.0),
                    font: run.families.first().or(unnamed).cloned(),
                    colour: match look.is_some_and(|l| l.colour) {
                        true => None,
                        false => Some(super::paint::spec(&run.colour).ok()?),
                    },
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
    pub(super) fn text_box(&self, node: &Node, language: &str, worn: Option<&Dress>) -> Option<Element> {
        let shape = NewShape {
            id: node.id,
            name: &node.name,
            frame: super::paint::framed(self.frame(), self.block.degrees),
            language,
        };
        let frame = FrameFormat {
            insets: Some([0; 4]),
            anchor: Some("t"),
            wrap: Some(self.block.lines.len() > 1 || self.block.width.is_some()),
            ..FrameFormat::default()
        };
        let align = match self.block.side {
            0 => "ctr",
            1 => "r",
            _ => "l",
        };
        let made = text_box(&shape, Autofit::None);
        self.within(&made, (self.unnamed.text_box.as_ref(), worn), align, &frame)
    }

    /// Where it stands in `shape`, whose box is `b`: its side and its height there as it was drawn, in the
    /// middle where it is `centred` across, and down. A line elsewhere is at the side its group `put` it, or
    /// at the nearer one where nothing did or no room is left to spare on the other. In the middle the insets are PowerPoint's own, less
    /// where the text needs the room -- or what leaves it the width it has of its own.
    fn stand(&self, shape: &Shape, b: &Box4, (centred, put): ([bool; 2], Option<i8>)) -> Stand {
        let (across, down) = room(shape);
        let (w, h) = (self.block.width.unwrap_or(self.laid.width), self.laid.height);
        let [left, top, ..] = match self.block.width {
            Some(_) => self.frame(),
            None => self.shown(),
        };
        let left = left - ((b[0] + b[2]) - across) / 2.0;
        let top = top - ((b[1] + b[3]) - down) / 2.0;
        let (right, bottom) = (across - left - w, down - top - h);
        let middle = |room: f64, text: f64, own: f64| ((room - text - SPARE) / 2.0).clamp(0.0, own);
        // (on the side it does not stand at it has room to spare)
        let free = |near: f64, far: f64| near.min(far - SPARE);
        let side = self.block.side;
        let one = self.block.lines.len() == 1 && self.block.width.is_none();
        let at_left = match put {
            _ if !one => side < 0,
            Some(-1) if right >= SPARE => true,
            Some(1) if left >= SPARE => false,
            _ => left <= right,
        };
        let drawn = match side {
            0 => "ctr",
            1 => "r",
            _ => "l",
        };
        let (align, [left, right]) = if self.block.width.is_some() {
            let even = ((across - w) / 2.0).max(0.0);
            (
                drawn,
                if centred[0] && side == 0 {
                    [even; 2]
                } else {
                    [left, right]
                },
            )
        } else if centred[0] && (one || side == 0) {
            ("ctr", [middle(across, w, INSETS.0); 2])
        } else if !one && side == 0 {
            ("ctr", [left - SPARE / 2.0, right - SPARE / 2.0])
        } else if at_left {
            ("l", [left, free(left, right)])
        } else {
            ("r", [free(right, left), right])
        };
        let (anchor, [top, bottom]) = if centred[1] {
            ("ctr", [middle(down, h, INSETS.1); 2])
        } else if top < bottom {
            ("t", [top, free(top, bottom)])
        } else {
            ("b", [free(bottom, top), bottom])
        };
        Stand {
            align,
            anchor,
            insets: [left, top, right, bottom].map(|inset| inset.max(0.0)),
        }
    }

    /// `element`, a shape, with these lines in it where they stand.
    pub(super) fn inside(&self, element: &Element, worn: Option<&Dress>) -> Option<Element> {
        let Stand { align, anchor, insets } = self.stand?;
        let frame = FrameFormat {
            insets: Some(insets.map(emu)),
            anchor: Some(anchor),
            wrap: Some(true),
            ..FrameFormat::default()
        };
        self.within(element, (self.unnamed.shape.as_ref(), worn), align, &frame)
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
    measured(working, &mut nodes, trial)?;
    if over(&mut nodes) {
        measured(working, &mut nodes, trial)?;
    }
    if apart {
        return Ok((nodes, Stayed::new()));
    }
    let (mut moves, mut why, mut fits) = moves(&nodes, slide);
    if !moves.is_empty() {
        let laid = trial(working, &moved(nodes.clone(), &moves))?;
        let mut texts = HashMap::new();
        each_text(&mut nodes, &mut |id, words| {
            texts.insert(id, words.clone());
        });
        moves.retain(|text, (shape, _)| {
            let both = texts.get(text).zip(laid.get(shape));
            let stays = both.is_some_and(|(before, after)| same(before, after));
            if !stays {
                fits.insert(*text, false);
                why.push("it does not fit in the shape's text area");
            }
            stays
        });
    }
    each_text(&mut nodes, &mut |id, words| words.fits = fits.get(&id).copied());
    let mut stayed = Stayed::new();
    for reason in why {
        *stayed.entry(reason).or_default() += 1;
    }
    Ok((moved(nodes, &moves), stayed))
}

/// Lays the texts of `nodes` out as they are, their lines as far apart as the SVG says.
fn measured(working: &mut Working, nodes: &mut [Node], trial: Trial<'_>) -> Result<(), ToolError> {
    let mut spaced = false;
    each_text(nodes, &mut |_, words| words.spacing = None);
    let laid = trial(working, nodes)?;
    each_text(nodes, &mut |id, words| {
        words.laid = laid.get(&id).cloned().unwrap_or_default();
        if let (Some(pitch), Some(natural)) = (words.block.pitch, words.laid.lines.get(1)) {
            words.spacing = Some((pitch / natural * 1000.0).round() / 1000.0).filter(|s| *s != 1.0 && *s > 0.0);
            spaced |= words.spacing.is_some();
        }
    });
    if spaced {
        let laid = trial(working, nodes)?;
        each_text(nodes, &mut |id, words| {
            words.laid = laid.get(&id).cloned().unwrap_or_default();
        });
    }
    Ok(())
}

/// Each of `blocks` laid out where it stands, for the groups of the drawing that place it: as what
/// is made of it later is, in the faces it gets then (`dressed`), its shape's id above `last`, the
/// slide's greatest.
pub(super) fn sized(
    working: &mut Working,
    blocks: &[TextBlock],
    last: u64,
    dressed: &mut dyn FnMut(Vec<Node>) -> Vec<Node>,
    trial: Trial<'_>,
) -> Result<Vec<Measured>, ToolError> {
    let node = |(id, block): (u64, &TextBlock)| Node {
        id,
        name: String::new(),
        ids: Vec::new(),
        alt: Alt::default(),
        kind: Kind::Text(Words::new(block.clone())),
        place: Place::default(),
    };
    let mut nodes = dressed((last + 1..).zip(blocks).map(node).collect());
    measured(working, &mut nodes, trial)?;
    let mut out = Vec::new();
    each_text(&mut nodes, &mut |_, words| {
        out.push(Measured {
            frame: words.frame(),
            width: words.laid.width,
            first: words.laid.first,
        });
    });
    Ok(out)
}

/// How far a text may move as it goes into a shape: what an eye does not see.
fn leeway(words: &Words) -> f64 {
    (words.size() * 0.1).max(2.0)
}

/// Whether `after`, in a shape, shows the lines `before` had, where they were.
fn same(before: &Words, after: &Laid) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= leeway(before) + 0.01;
    after.lines.len() == before.laid.lines.len()
        && near(after.baseline, before.block.at.1)
        && near(after.left, before.shown()[0])
}

pub(super) fn each_text(nodes: &mut [Node], change: &mut dyn FnMut(u64, &mut Words)) {
    for node in nodes {
        match &mut node.kind {
            Kind::Text(words) => change(node.id, words),
            Kind::Group(members) => each_text(members, change),
            Kind::Shape(..) | Kind::Picture(..) => {}
        }
    }
}

/// The shape each text goes into and where it stands there, by their ids.
type Moves = HashMap<u64, (u64, Stand)>;

/// Which text goes into which shape, why those over a shape do not, and whether the shape under each
/// has room for it.
fn moves(nodes: &[Node], slide: (f64, f64)) -> (Moves, Vec<&'static str>, HashMap<u64, bool>) {
    let mut all = Vec::new();
    super::every(nodes, &mut all);
    let all: Vec<(&Node, Box4)> = all.into_iter().map(|n| (n, bounds(n))).collect();
    let (mut moves, mut why, mut fits) = (HashMap::new(), Vec::new(), HashMap::new());
    let meet = |a: &Box4, b: &Box4| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    for (at, (node, own)) in all.iter().enumerate() {
        let Kind::Text(words) = &node.kind else { continue };
        // the frontmost shape under its middle; one the size of the slide is a background
        let middle = ((own[0] + own[2]) / 2.0, (own[1] + own[3]) / 2.0);
        let holds = |b: &Box4| b[0] <= middle.0 && middle.0 <= b[2] && b[1] <= middle.1 && middle.1 <= b[3];
        let below = all.iter().enumerate().take(at).rev();
        let under = below.clone().find_map(|(n, (shape, b))| match &shape.kind {
            Kind::Shape(look, _) if look.fill.is_some() && holds(b) => Some((n, shape.id, look, b)),
            _ => None,
        });
        let Some((place, shape, look, b)) = under else { continue };
        if b[2] - b[0] >= 0.9 * slide.0 && b[3] - b[1] >= 0.9 * slide.1 {
            continue;
        }
        let between = below
            .take_while(|(n, _)| *n > place)
            .any(|(_, (other, o))| matches!(other.kind, Kind::Shape(..) | Kind::Picture(..)) && meet(o, own));
        let turned =
            words.block.degrees != 0.0 || matches!(&look.form, Form::Preset { degrees, .. } if *degrees != 0.0);
        let texts = |n: &Node| n.id != node.id && matches!(n.kind, Kind::Text(_));
        let company = all.iter().any(|(other, o)| texts(other) && meet(o, b));
        let off = (
            (b[0] + b[2]) / 2.0 - middle.0,
            (b[1] + b[3]) / 2.0 - words.laid.height / 2.0 + words.laid.first - words.block.at.1,
        );
        let leeway = leeway(words);
        let centred = [off.0.abs() <= leeway, off.1.abs() <= leeway];
        let shown = cornered(look);
        let (across, down) = room(&shown);
        let wide = words.block.width.unwrap_or(words.laid.width);
        // (one with a group's box to itself stands where it was put there)
        let alone = node.place.alone.is_some();
        let far = |off: f64, room: f64, text: f64| alone && off.abs() > (room - text) / 2.0 + PAST.max(leeway);
        let held = wide <= across
            && words.laid.height <= down
            && !far(off.0, across, wide)
            && !far(off.1, down, words.laid.height);
        fits.insert(node.id, held);
        let reason = if turned {
            "it or the shape is turned"
        } else if company {
            "several texts stand over the shape"
        } else if between {
            "something is drawn between it and the shape"
        } else if !alone && (centred != [true; 2] || words.block.side != 0 && words.block.lines.len() > 1) {
            "it is not centred in the shape (text-anchor=\"middle\" at its middle)"
        } else if !held {
            "it does not fit in the shape's text area"
        } else {
            moves.insert(node.id, (shape, words.stand(&shown, b, (centred, node.place.alone))));
            continue;
        };
        why.push(reason);
    }
    (moves, why, fits)
}

/// `nodes` with each text of `moves` in its shape, whose ids it leaves there; a group left with
/// one member is that member.
fn moved(mut nodes: Vec<Node>, moves: &Moves) -> Vec<Node> {
    type Texts = HashMap<u64, (Words, Vec<String>, Alt)>;
    fn taken(nodes: &mut Vec<Node>, moves: &Moves, out: &mut Texts) {
        nodes.retain_mut(|node| {
            match (&mut node.kind, moves.get(&node.id)) {
                (Kind::Text(words), Some((shape, stand))) => {
                    words.stand = Some(*stand);
                    out.insert(*shape, (words.clone(), take(&mut node.ids), take(&mut node.alt)));
                    return false;
                }
                (Kind::Group(members), _) => taken(members, moves, out),
                _ => {}
            }
            true
        });
    }
    fn given(nodes: &mut [Node], texts: &mut Texts) {
        for node in nodes {
            match &mut node.kind {
                Kind::Shape(_, inside) => {
                    if let Some((words, ids, alt)) = texts.remove(&node.id) {
                        node.ids.extend(ids);
                        node.alt.over(alt);
                        *inside = Some(words);
                    }
                }
                Kind::Group(members) => {
                    given(members, texts);
                    let one = members.len() == 1;
                    if let Some(mut only) = members.pop_if(|_| one) {
                        // (it goes by the group's name: what a person called the whole)
                        only.ids.splice(0..0, take(&mut node.ids));
                        only.name = take(&mut node.name);
                        node.alt.over(take(&mut only.alt));
                        only.alt = take(&mut node.alt);
                        *node = only;
                    }
                }
                Kind::Text(_) | Kind::Picture(..) => {}
            }
        }
    }
    if !moves.is_empty() {
        let mut texts = HashMap::new();
        taken(&mut nodes, moves, &mut texts);
        given(&mut nodes, &mut texts);
    }
    nodes
}
