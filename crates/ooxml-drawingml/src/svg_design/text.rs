//! Owns: a `text` element's lines: its runs with their formats, white space as SVG collapses
//! it, a `tspan` with a place of its own a line of its own; lines the same way under each other
//! at one distance one block of text, as a person would type them, the others each their own;
//! and how wide it may get before it wraps (`inline-size`).
//!
//! Must not: measure text or wrap it (a block says where its first baseline is, how far the next
//! and how wide a line may be).

use super::geometry::FAR;
use super::values::cut;
use super::{flow, Alt, Around, Filled, Item, Made, Place, Reader, Run, RunLook, TextBlock};
use crate::freeform::{Point, MAX_COORDINATE};
use ooxml_xml::Node;

/// How far below a baseline each `dominant-baseline` lies, times the font size.
const BASELINES: [(&str, f64); 8] = [
    ("middle", 0.26),
    ("central", 0.35),
    ("hanging", 0.76),
    ("text-before-edge", 0.9),
    ("text-top", 0.9),
    ("mathematical", 0.5),
    ("text-after-edge", -0.22),
    ("ideographic", -0.22),
];

/// Generous limits on how one line follows another in a block, times the font size.
const PITCH: std::ops::Range<f64> = 0.7..3.0;

/// A line of a `text`, in its own units.
struct Line {
    x: f64,
    y: f64,
    side: i8,
    size: f64,
    /// How far its baseline is below its place, times its size.
    hang: f64,
    runs: Vec<Run>,
}

/// The pen while a `text` is read.
#[derive(Default)]
struct Pen {
    lines: Vec<Line>,
    x: f64,
    y: f64,
    /// Whether the next text goes on in the last line.
    going: bool,
    /// Whether a value was put in its text.
    filled: bool,
}

impl Reader<'_, '_> {
    /// What the `text` element `at` makes.
    pub(super) fn text(&mut self, at: usize, own: &Around, label: &str) -> Vec<Item> {
        let mut pen = Pen::default();
        self.spans(at, own, label, &mut pen);
        for line in &mut pen.lines {
            if let Some(last) = line.runs.last_mut() {
                last.trim_end();
            }
            line.runs.retain(|r| !r.text.is_empty());
        }
        pen.lines.retain(|l| !l.runs.is_empty());
        if pen.lines.is_empty() {
            if pen.filled {
                self.note(label, "the values its references name are white space only", true);
            }
            return Vec::new();
        }
        if self.shadow(at, own, label).is_some() {
            self.note(label, "text is made without a shadow", true);
        }
        let out = |at: Point| !(at.0.abs() <= MAX_COORDINATE && at.1.abs() <= MAX_COORDINATE);
        let far = |l: &Line| out(own.matrix.at((l.x, l.y)));
        if pen.lines.iter().any(far) {
            self.note(label, FAR, true);
            pen.lines.retain(|l| !far(l));
        }
        let [a, b, ..] = own.matrix.0;
        let degrees = b.atan2(a).to_degrees();
        let turned = own.matrix.turned();
        if turned.is_none_or(|t| (t.across / t.down - 1.0).abs() > 0.02) {
            self.note(
                label,
                "slanted or stretched text is made upright, at its mean size",
                false,
            );
        }
        let width = self.width(at, own);
        // (`line-height` sets how far wrapped lines are apart; SVG reads it in no others)
        let leading = width
            .or(own.spot.map(|_| 0.0))
            .and_then(|_| leading(own))
            .map(|l| l * own.matrix.scale());
        let mut lines = blocks(pen.lines, width.is_some());
        if own.spot.is_some() && lines.len() > 1 {
            self.note(
                label,
                "a line's own place is not kept in a text its group places",
                false,
            );
            lines = flow::one_block(lines);
        }
        lines
            .into_iter()
            .filter_map(|lines| {
                let first = lines.first()?;
                let second = lines.get(1).map(|l| (l.y - first.y) * own.matrix.scale());
                let block = own.held(TextBlock {
                    side: first.side,
                    at: own.matrix.at((first.x, first.y)),
                    pitch: leading.or(second),
                    width,
                    degrees: if degrees.abs() < 0.005 { 0.0 } else { degrees },
                    hang: first.hang,
                    lines: lines.into_iter().map(|l| l.runs).collect(),
                });
                // (where its group puts it too)
                if out(block.at) {
                    self.note(label, FAR, true);
                    return None;
                }
                Some(Item {
                    ids: Vec::new(),
                    label: label.to_owned(),
                    alt: Alt::default(),
                    made: Made::Text(block),
                    place: Place::default(),
                })
            })
            .collect()
    }

    /// How wide the lines of the `text` element `at` may be, points; `None`: as wide as they are.
    fn width(&self, at: usize, own: &Around) -> Option<f64> {
        if own.get("white-space").is_some_and(|w| matches!(w, "nowrap" | "pre")) {
            return None;
        }
        let width = own.length(self.said(at, "inline-size")?, own.view.0)? * own.matrix.scale();
        (width > 0.0 && width <= MAX_COORDINATE).then_some(width)
    }

    /// The text of `at` and of the spans in it, put down by `pen`.
    fn spans(&mut self, at: usize, own: &Around, label: &str, pen: &mut Pen) {
        self.seen += 1;
        if self.limited(0).is_err() {
            return;
        }
        self.one_by_one(at, label);
        let size = own.font_size();
        let first = |name: &str, whole: f64| {
            let value = self.said(at, name)?;
            own.length(value.split([',', ' ']).next()?, whole)
        };
        let (x, y) = (first("x", own.view.0), first("y", own.view.1));
        let (dx, dy) = (
            first("dx", own.view.0).unwrap_or(0.0),
            first("dy", own.view.1).unwrap_or(0.0),
        );
        if x.is_some() || y.is_some() || pen.lines.is_empty() || (dy.abs() > 0.7 * size && !pen.going) {
            pen.x = x.unwrap_or(pen.x) + dx;
            pen.y = y.unwrap_or(pen.y) + dy;
            pen.going = false;
        } else if dx != 0.0 || dy != 0.0 {
            self.note(label, "a small shift within a line is not made", false);
        }
        let Some(node) = self.document.node(at) else { return };
        let part = node.tag() != "text";
        let (element, mut children) = (node.element, node.children.clone().into_iter());
        for child in element.children().iter() {
            match child {
                Node::Element(_) => {
                    let Some(at) = children.next() else { continue };
                    let tag = self.document.node(at).map_or("", |n| n.tag()).to_owned();
                    // (HTML's line breaks, which are written in a text its group places)
                    let block = matches!(self.said(at, "display"), Some("block"));
                    if own.spot.is_some() && (tag == "br" || block) && !pen.lines.is_empty() {
                        pen.y += leading(own).unwrap_or(1.2 * size);
                        pen.going = false;
                    }
                    if tag == "br" && own.spot.is_some() {
                        continue;
                    }
                    if !matches!(tag.as_str(), "tspan" | "a") {
                        if matches!(tag.as_str(), "title" | "desc") {
                            if part {
                                self.note(label, "a title in a line is not made: give the text one", true);
                            }
                        } else if !tag.is_empty() {
                            self.note(label, "text on a path, or an animation in text, is not made", true);
                        }
                        continue;
                    }
                    if self.said(at, "display") == Some("none") {
                        continue;
                    }
                    let inner = self.within(at, own);
                    self.unread(at, label);
                    self.spans(at, &inner, label, pen);
                }
                _ => {
                    if let Some(text) = child.as_text() {
                        let text = self.with_values(text);
                        pen.filled |= !text.values.is_empty();
                        self.put(&text, own, label, pen);
                    }
                }
            }
        }
    }

    /// `text` put down where `pen` is, under `white-space: pre` (and the like) each of its lines
    /// on one of its own.
    fn put(&mut self, text: &Filled, own: &Around, label: &str, pen: &mut Pen) {
        let broken = matches!(
            own.get("white-space"),
            Some("pre" | "pre-line" | "pre-wrap" | "break-spaces")
        );
        let mut from = 0;
        for (n, line) in text.text.split(|c| broken && c == '\n').enumerate() {
            if n > 0 {
                pen.y += leading(own).unwrap_or(1.2 * own.font_size());
                pen.going = false;
            }
            let to = from + line.chars().count();
            let line = Filled {
                text: line.to_owned(),
                values: cut(&text.values, &(from..to), |at| at),
            };
            self.put_line(&line, own, label, pen);
            from = to + 1;
        }
    }

    /// `text`, all on one line, put down where `pen` is.
    fn put_line(&mut self, text: &Filled, own: &Around, label: &str, pen: &mut Pen) {
        self.letters += text.text.len();
        if self.limited(0).is_err() || matches!(own.get("visibility"), Some("hidden" | "collapse")) {
            return;
        }
        let kept = own.get("space") == Some("preserve")
            || matches!(own.get("white-space"), Some("pre" | "pre-wrap" | "break-spaces"));
        let ended = !pen.going
            || pen
                .lines
                .last()
                .and_then(|l| l.runs.last())
                .is_none_or(|r| r.text.ends_with(' '));
        let mut out = String::with_capacity(text.text.len());
        let transform = own.get("text-transform");
        // where each character of the text went in what is shown, and how long that is, characters
        let (mut places, mut length) = (Vec::new(), 0);
        for c in text.text.chars() {
            if !text.values.is_empty() {
                places.push(length);
            }
            let space = matches!(c, ' ' | '\t' | '\n' | '\r');
            if !space {
                let first = || out.chars().next_back().is_none_or(char::is_whitespace);
                // (a letter may become two: ß is SS)
                length += match transform {
                    Some("uppercase") => c.to_uppercase().count(),
                    Some("lowercase") => c.to_lowercase().count(),
                    Some("capitalize") if first() => c.to_uppercase().count(),
                    _ => 1,
                };
                out.push(c);
            } else if kept || !(out.ends_with(' ') || (out.is_empty() && ended)) {
                out.push(' ');
                length += 1;
            }
        }
        let place = |at: usize| places.get(at).copied().unwrap_or(length);
        let values = cut(&text.values, &(0..places.len()), place);
        let text = match transform {
            Some("uppercase") => out.to_uppercase(),
            Some("lowercase") => out.to_lowercase(),
            Some("capitalize") => capitals(&out),
            _ => out,
        };
        if text.is_empty() {
            return;
        }
        let size = own.font_size();
        let Some(colour) = self.ink(own, label) else {
            return self.note(label, "text without a fill does not show", true);
        };
        if own.get("stroke").is_some_and(|s| s != "none") {
            self.note(label, "text is made without its outline", false);
        }
        let run = Run {
            values,
            ..self.run(text, colour, own, label)
        };
        if !pen.going {
            let below = own
                .get("dominant-baseline")
                .and_then(|b| BASELINES.iter().find(|(name, _)| *name == b))
                .map_or(0.0, |(_, share)| share * size);
            pen.lines.push(Line {
                x: pen.x,
                y: pen.y + below,
                side: match own.get("text-anchor") {
                    Some("middle") => 0,
                    Some("end") => 1,
                    _ => -1,
                },
                size,
                hang: below / size.max(1e-9),
                runs: Vec::new(),
            });
            pen.going = true;
        }
        if let Some(line) = pen.lines.last_mut() {
            line.runs.push(run);
        }
    }

    /// The colour of a text in `own`: its look's, or its fill's; `None` where it has none.
    fn ink(&mut self, own: &Around, label: &str) -> Option<super::Colour> {
        let looks = own.word_colour().and_then(|colour| self.colour(&colour, own));
        match looks {
            Some(colour) => Some(super::Colour {
                alpha: colour.alpha * own.opacity,
                ..colour
            }),
            None => self.flat("fill", own, label),
        }
    }

    /// `text` in the format `own` gives it.
    fn run(&mut self, text: String, colour: super::Colour, own: &Around, label: &str) -> Run {
        let weight = match own.get("font-weight") {
            None | Some("normal") => 400.0,
            Some("bold" | "bolder") => 700.0,
            Some(other) => other.parse().unwrap_or(400.0),
        };
        if ![400.0, 600.0, 700.0].contains(&weight) {
            self.note(
                label,
                "a weight is regular below 600, bold from there: name a face for another",
                false,
            );
        }
        let families = own
            .get("font-family")
            .map(svgtypes::parse_font_families)
            .and_then(Result::ok);
        let lines = own.get("text-decoration").unwrap_or_default();
        // (tenths of a point, as a person would type it)
        let size = (own.font_size() * own.matrix.scale() * 10.0).round() / 10.0;
        // (hundredths of a point, as a file has it)
        let spacing = own.get("letter-spacing").and_then(|v| v.parse::<f64>().ok());
        let spacing = spacing.map(|v| (v * own.matrix.scale() * 100.0).round() / 100.0);
        Run {
            text,
            families: families
                .unwrap_or_default()
                .into_iter()
                .map(|f| f.to_string().trim_matches('"').to_owned())
                .collect(),
            size: size.clamp(1.0, 4000.0),
            bold: weight >= 600.0,
            italic: matches!(own.get("font-style"), Some("italic" | "oblique")),
            underline: lines.contains("underline"),
            strike: lines.contains("line-through"),
            spacing: spacing.map(|v| v.clamp(-4000.0, 4000.0)),
            colour,
            values: Vec::new(),
            stated: ["font-size", "font-weight", "font-style"].map(|name| own.get(name).is_some()),
            look: own.words.clone().map(|look| RunLook {
                colour: look.colour && own.opacity >= 1.0,
                ..look
            }),
        }
    }

    /// Notes it where `at` places its letters one by one.
    fn one_by_one(&mut self, at: usize, label: &str) {
        let several = |v: &str| v.split([',', ' ']).filter(|p| !p.is_empty()).count() > 1;
        if ["x", "y", "dx", "dy"]
            .iter()
            .any(|n| self.said(at, n).is_some_and(several))
        {
            self.note(label, "letters placed one by one are one text", false);
        }
    }
}

/// How far `line-height` puts one line under another, in the element's own units.
fn leading(own: &Around) -> Option<f64> {
    let said = own.get("line-height")?;
    let times = said.parse::<f64>().ok().map(|n| n * own.font_size());
    times
        .or_else(|| own.length(said, own.font_size()))
        .filter(|l| l.is_finite() && *l > 0.0)
}

/// `lines` in blocks: those under each other the same way, at one distance -- at any where they
/// `wrap`, as each then follows the last line of the one before.
fn blocks(lines: Vec<Line>, wrap: bool) -> Vec<Vec<Line>> {
    let mut out: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        if let Some(block) = out.last_mut() {
            let follows = block.last().is_some_and(|last| {
                let pitch = line.y - last.y;
                let before = block
                    .len()
                    .checked_sub(2)
                    .and_then(|n| block.get(n))
                    .map(|b| last.y - b.y);
                line.side == last.side
                    && (line.x - last.x).abs() <= 0.05 * line.size
                    && PITCH.contains(&(pitch / line.size.max(last.size)))
                    && (wrap || before.is_none_or(|b| (pitch - b).abs() <= 0.06 * line.size))
                    && (wrap || (line.size / last.size - 1.0).abs() < 0.01)
            });
            if follows {
                block.push(line);
                continue;
            }
        }
        out.push(vec![line]);
    }
    out
}

/// `text` with each word's first letter a capital.
fn capitals(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if out.chars().next_back().is_none_or(char::is_whitespace) {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}
