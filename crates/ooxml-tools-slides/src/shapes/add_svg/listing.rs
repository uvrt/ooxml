//! Owns: what a drawing's reply lists of the shapes made: a row each (`made`: its ref or its
//! text's start, its id, what it is, its box, its text's size), at most [`ROWS`], the texts first
//! to stay; and the texts that run past, or nearly to, the edge of what they stand on (`edges`), and the groups too small for what they place (`overflow`).
//!
//! Must not: lay text out (`words` holds what the layout said) or change what is made.

use super::once::{self, Edge};
use super::words::Words;
use super::{bounds, Box4, Kind, Node, Put};
use crate::checks::Told;
use ooxml_drawingml::svg_design::{Form, Overflow, Part, Shape};
use ooxml_tools::refs::fold_ref;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// The most rows: as many as a page of `ppt_read_slides` geometry.
const ROWS: usize = 60;
/// The most texts `edges` names.
const EDGES: usize = 12;
/// The characters of a text that name it.
const SHOWN: usize = 24;
/// How far past an edge an eye sees, points.
pub(super) const SEEN: f64 = 0.5;

/// The shapes made, a group before its members, and how the reply names them.
pub(super) struct Listing<'n> {
    all: &'n [&'n Node],
    address: &'n dyn Fn(&Node) -> String,
    /// Each shape's ref, by its address.
    refs: HashMap<String, String>,
    edges: Vec<Edge<'n>>,
}

impl<'n> Listing<'n> {
    pub(super) fn of(
        all: &'n [&'n Node],
        refs: &Map<String, Value>,
        address: &'n dyn Fn(&Node) -> String,
        slide: (f64, f64),
        overflow: &[Overflow],
    ) -> Listing<'n> {
        let mut named = HashMap::new();
        for (name, at) in refs {
            if let Some(at) = at.as_str() {
                named.entry(at.to_owned()).or_insert_with(|| format!("${name}"));
            }
        }
        let mut edges = edges(all, slide, address);
        edges.retain(|edge| !once::by_overflow(edge, overflow));
        Listing {
            all,
            address,
            refs: named,
            edges,
        }
    }

    /// A row for each shape, in drawing order. Of more than [`ROWS`] the texts stay first, then
    /// the shapes with an id: what a caller goes on with.
    pub(super) fn made(&self) -> Vec<Value> {
        let mut kept: Vec<(usize, &Node)> = self.all.iter().copied().enumerate().collect();
        // (a stable sort: among equals the first drawn)
        kept.sort_by_key(|(_, node)| match &node.kind {
            Kind::Text(_) | Kind::Shape(_, Some(_)) => 0,
            _ if !node.ids.is_empty() => 1,
            _ => 2,
        });
        kept.truncate(ROWS);
        kept.sort_by_key(|(at, _)| *at);
        kept.into_iter().map(|(_, node)| self.row(node)).collect()
    }

    /// How many shapes have no row, and the call that reads them; null where all have one.
    pub(super) fn left_out(&self, doc: &str, slide: &str) -> Value {
        match self.all.len().checked_sub(ROWS) {
            None | Some(0) => Value::Null,
            Some(more) => json!({"shapes": more, "try_call": {"tool": "ppt_read_slides",
                "arguments": {"doc": doc, "slides": [slide], "detail": "geometry"}}}),
        }
    }

    pub(super) fn edges(&self) -> Value {
        let listed: Vec<Value> = self.edges.iter().take(EDGES).map(|e| e.said.clone()).collect();
        if listed.is_empty() {
            Value::Null
        } else {
            Value::from(listed)
        }
    }

    pub(super) fn edges_left_out(&self) -> Value {
        let more = self.edges.len().saturating_sub(EDGES);
        Some(more).filter(|n| *n > 0).map_or(Value::Null, Value::from)
    }

    /// The collisions that `overflow` and the edges listed tell.
    pub(super) fn told(&self, overflow: &[Overflow]) -> Vec<Told> {
        once::told(
            self.all,
            overflow,
            self.edges.split_at(EDGES.min(self.edges.len())),
            self.address,
        )
    }

    fn row(&self, node: &Node) -> Value {
        let (kind, frame, words) = match &node.kind {
            Kind::Shape(shape, words) => {
                let (kind, frame) = match &shape.form {
                    Form::Preset { name, frame, .. } => (*name, *frame),
                    Form::Path(_) => ("freeform", sized(bounds(node))),
                    Form::Line(..) => ("line", sized(bounds(node))),
                };
                (kind, frame, words.as_ref())
            }
            Kind::Text(words) => ("text", words.frame(), Some(words)),
            Kind::Picture(picture, _) => ("picture", picture.frame, None),
            Kind::Group(_) => ("group", sized(bounds(node)), None),
        };
        let address = (self.address)(node);
        let name = match self.refs.get(&address) {
            Some(name) => name.clone(),
            None => words.map(start).unwrap_or_default(),
        };
        let mut row = vec![json!(name), json!(address), json!(kind), json!(frame.map(tenths))];
        row.extend(words.map(|w| json!(look(w))));
        Value::from(row)
    }
}

/// Each group with less room than its content needs: the size it needs and the one it has, points, and the
/// largest thing in it, of a table with its tallest row; null where none is.
pub(super) fn overflowing(groups: &[Overflow], refs: &Map<String, Value>, put: &[Put]) -> Value {
    let size = |(w, h): (f64, f64)| json!([tenths(w), tenths(h)]);
    let named = |id: Option<&String>, else_: &str| {
        let own = id.map(|id| fold_ref(id).unwrap_or_else(|| id.clone()));
        own.filter(|name| refs.contains_key(name))
            .map_or_else(|| else_.to_owned(), |name| format!("${name}"))
    };
    let largest = |(part, took): &(Part, (f64, f64))| {
        let (name, row) = match part {
            Part::Shape(id) => (id.clone(), put.iter().find(|p| p.id == *id).and_then(|p| p.tallest)),
            Part::Id(id) => (named(Some(id), id), None),
            Part::Text(text) | Part::Tag(text) => (text.clone(), None),
        };
        let mut out = json!({"part": name, "size": size(*took)});
        if let (Some(out), Some((row, tall))) = (out.as_object_mut(), row) {
            out.insert("tallest_row".to_owned(), json!([row, tenths(tall)]));
        }
        out
    };
    let each = groups.iter().map(|g| {
        let mut out = json!({"group": named(g.id.as_ref(), &g.label), "needs": size(g.needs), "has": size(g.has)});
        if let (Some(out), Some(part)) = (out.as_object_mut(), &g.largest) {
            out.insert("largest".to_owned(), largest(part));
        }
        out
    });
    let all: Vec<Value> = each.collect();
    if all.is_empty() {
        Value::Null
    } else {
        Value::from(all)
    }
}

/// `v` to a tenth, whole where it is.
pub(super) fn tenths(v: f64) -> Value {
    let v = (v * 10.0).round() / 10.0;
    if v.fract() == 0.0 {
        json!(super::super::emu(v) / 12_700)
    } else {
        json!(v)
    }
}

/// A box left, top, right, bottom as left, top, width, height.
fn sized([left, top, right, bottom]: Box4) -> [f64; 4] {
    [left, top, right - left, bottom - top]
}

/// The first characters of a text, its lines one after the other.
fn start(words: &Words) -> String {
    let lines = words.block.lines.iter();
    let lines: Vec<String> = lines.map(|l| l.iter().map(|r| r.text.as_str()).collect()).collect();
    let text = lines.join(" ");
    let mut out: String = text.chars().take(SHOWN).collect();
    if out.len() < text.len() {
        out.push('\u{2026}');
    }
    // (a price is not a ref)
    if out.starts_with('$') {
        return format!("'{out}'");
    }
    out
}

/// A text's sizes and weight, its lines where they wrap or are several, and whether the shape under
/// one that wraps has too little room: `16 bold`, `11/14 part bold`, `14, 2 lines, does not fit`.
fn look(words: &Words) -> String {
    let runs: Vec<_> = words.block.lines.iter().flatten().collect();
    let mut sizes: Vec<f64> = runs.iter().map(|r| (r.size * 10.0).round() / 10.0).collect();
    sizes.sort_by(f64::total_cmp);
    sizes.dedup();
    let sizes: Vec<String> = sizes.iter().map(f64::to_string).collect();
    let mut out = sizes.join("/");
    let bold = runs.iter().filter(|r| r.bold).count();
    if bold > 0 {
        out.push_str(if bold == runs.len() { " bold" } else { " part bold" });
    }
    let lines = words.lines();
    let wraps = words.block.width.is_some();
    if wraps || lines > 1 {
        out.push_str(&format!(", {lines} line{}", if lines == 1 { "" } else { "s" }));
    }
    if wraps && words.fits == Some(false) {
        out.push_str(", does not fit");
    }
    out
}

/// Whether text can stand on `shape`: a filled form, or an outlined one that is closed.
fn holds_text(shape: &Shape) -> bool {
    match &shape.form {
        Form::Preset { degrees, sweep, .. } => {
            *degrees == 0.0 && (shape.fill.is_some() || shape.stroke.is_some() && sweep.is_none())
        }
        Form::Path(_) => shape.fill.is_some(),
        Form::Line(..) => false,
    }
}

/// Each text that runs past an edge of the form it stands on, or nearly to it or to the slide's.
///
/// It stands on the frontmost form under the point it is set at (its first line's start, middle or
/// end): the middle of a text far too long is off its card. A form as large as the slide is the
/// slide. The edge is the one the text grows towards: text set at its start grows right, at its end
/// left, at its middle to the nearer. Near is within half a letter's size of the edge and half the
/// margin the text has at its other side: a small margin that is the same on both sides is meant.
/// Text that wraps grows down, and is told only once past. Past the slide is `checks.off_slide`.
fn edges<'n>(all: &[&'n Node], slide: (f64, f64), address: &dyn Fn(&Node) -> String) -> Vec<Edge<'n>> {
    let boxes: Vec<Box4> = all.iter().map(|n| bounds(n)).collect();
    let mut out = Vec::new();
    for (at, node) in all.iter().enumerate() {
        let Kind::Text(words) = &node.kind else { continue };
        if words.block.degrees != 0.0 {
            continue;
        }
        let [left, top, right, bottom] = words.shown();
        let holding = |(x, y): (f64, f64)| {
            let below = all.iter().zip(&boxes).take(at).rev();
            let mut under = below.filter(|(_, b)| b[0] <= x && x <= b[2] && b[1] <= y && y <= b[3]);
            under.find_map(|(n, b)| match &n.kind {
                Kind::Shape(shape, _) if holds_text(shape) => Some((*n, *b)),
                // (an SVG is mostly see-through: a text over one stands on what is behind it)
                Kind::Picture(picture, _) if !picture.vector && picture.degrees == 0.0 => Some((*n, *b)),
                _ => None,
            })
        };
        let set_at = (words.block.at.0, words.block.at.1 - words.size() * 0.3);
        let wraps = words.block.width.is_some();
        let middle = ((left + right) / 2.0, (top + bottom) / 2.0);
        // (text that wraps and is too tall for a form it is centred over begins above it)
        let form = holding(set_at)
            .or_else(|| holding(middle).filter(|_| wraps))
            .filter(|(_, b)| b[2] - b[0] < 0.9 * slide.0 || b[3] - b[1] < 0.9 * slide.1);
        let (of, edge) = match form {
            Some((form, b)) => (address(form), b),
            None => ("slide".to_owned(), [0.0, 0.0, slide.0, slide.1]),
        };
        let (side, room, other) = if wraps {
            ("bottom", edge[3] - bottom, 0.0)
        } else {
            let (before, after) = (left - edge[0], edge[2] - right);
            match words.block.side {
                1 => ("left", before, after),
                0 if before < after => ("left", before, after),
                _ => ("right", after, before),
            }
        };
        let said = if room < -SEEN {
            if form.is_none() {
                continue;
            }
            ("past", -room)
        } else if room < words.size().min(other) / 2.0 {
            ("spare", room.max(0.0))
        } else {
            continue;
        };
        let mut entry = json!({"shape": address(node), "of": of});
        if let Some(entry) = entry.as_object_mut() {
            if side != "right" {
                entry.insert("side".to_owned(), json!(side));
            }
            entry.insert(said.0.to_owned(), tenths(said.1));
        }
        out.push(Edge {
            text: node,
            form: form.map(|(form, _)| form),
            down: wraps,
            past: (said.0 == "past").then_some(said.1),
            said: entry,
        });
    }
    out
}
