//! Owns: the deck's looks in a drawing (`look="card"`): found as the SVG is read ([`Known::dress`]), an unknown
//! one refused with the element that asks for it; given to a text that says nothing itself and stands
//! on a shape with one ([`over`]); and put on what was made, each with the record a changed look finds
//! it by ([`Known::put`]): a shape's whole, a text box's its text alone, an icon's its colour and size, the
//! tile's behind one all but the text, a bitmap's the line, corner and shadow.
//!
//! Must not: say where a look goes in an SVG (`svg_design`), or write one (`crate::looks::wear`).

use super::super::emu;
use super::words::{each_text, Words};
use super::{bounds, every, Box4, Host, Kind, Node};
use crate::edit::Working;
use crate::looks::icons;
use crate::looks::wear::{adjustment, DeckLook, Wearer, Wears, ROUNDED, SQUARE};
use crate::looks::words::{IconWords, Piece};
use crate::text::Found;
use ooxml_drawingml::svg_design::{Backing, Colour, Dress, DressText, Form, Own, RunLook, Shape};
use ooxml_drawingml::svg_picture::SvgError;
use ooxml_tools::ToolError;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// How far past a shape's edge a text may reach and still be on it, points.
const PAST: f64 = 0.5;

/// A look as the SVG's reader needs it, and as it is written.
type Both = (Arc<Dress>, DeckLook);

/// The looks a drawing asked for, by the name it asked with.
#[derive(Default)]
pub(super) struct Known {
    named: RefCell<HashMap<String, Option<Both>>>,
    failed: RefCell<Option<ToolError>>,
}

impl Known {
    /// The look `name`, which `element` of the SVG, the argument `field`, asks for; `None` for `none`.
    ///
    /// # Errors
    /// None of that name: [`Known::failed`] says it whole.
    pub(super) fn dress(
        &self,
        working: &mut Working,
        (name, element): (&str, &str),
        field: &str,
    ) -> Result<Option<Arc<Dress>>, SvgError> {
        if let Some(known) = self.named.borrow().get(name) {
            return Ok(known.as_ref().map(|(dress, _)| Arc::clone(dress)));
        }
        let look = DeckLook::named(working, name, field).map_err(|error| {
            let message = format!("{element}: {}", error.message());
            self.failed.replace(Some(error.with_message(message.clone())));
            SvgError(message)
        })?;
        let known = look.map(|look| (Arc::new(look.dress()), look));
        let dress = known.as_ref().map(|(dress, _)| Arc::clone(dress));
        self.named.borrow_mut().insert(name.to_owned(), known);
        Ok(dress)
    }

    /// # Errors
    /// The look that was not found.
    pub(super) fn failed(&self) -> Result<(), ToolError> {
        self.failed.take().map_or(Ok(()), Err)
    }

    /// Each of `nodes`, as they are on the slide, given the look it has; what of one a shape does not
    /// take is said once for all of them. Then the addresses of those on a fill of the drawing's own.
    ///
    /// # Errors
    /// The slide's part.
    pub(super) fn put(
        &self,
        working: &mut Working,
        host: &Host,
        nodes: &[Node],
    ) -> Result<(Vec<String>, Vec<String>), ToolError> {
        let named = self.named.borrow();
        let looks: HashMap<&str, &DeckLook> = named
            .values()
            .flatten()
            .map(|(dress, look)| (dress.name.as_str(), look))
            .collect();
        let mut said: Vec<(String, Vec<String>)> = Vec::new();
        let (mut all, mut filled) = (Vec::new(), Vec::new());
        if !looks.is_empty() {
            every(nodes, &mut all);
        }
        for node in all {
            if let Kind::Picture(picture, _) = &node.kind {
                if let Some(look) = &picture.look {
                    let icon = look.dress.icon.clone().unwrap_or_default();
                    let words = looks.get(look.dress.name.as_str()).map(|known| known.icon());
                    let gave = IconWords {
                        colour: words.and_then(|words| words.colour).filter(|_| look.colour),
                        size: icon.size.filter(|_| look.size),
                        tile: None,
                    };
                    let name = (look.dress.name.as_str(), gave, look.filled);
                    icons::given(working, (&host.part, &node.id.to_string()), name)?;
                }
                if picture.worn.is_none() {
                    continue;
                }
            }
            let Some((dress, own, of)) = worn(node) else { continue };
            let Some(look) = looks.get(dress.name.as_str()) else {
                continue;
            };
            let (size, line) = match &node.kind {
                Kind::Shape(shape, _) => drawn(shape),
                Kind::Picture(picture, _) => ((emu(picture.frame[2]), emu(picture.frame[3])), false),
                _ => ((0, 0), false),
            };
            let found = Found {
                part: host.part.clone(),
                sheet: host.sheet.clone(),
                local: node.id.to_string(),
            };
            let wearer = Wearer {
                found: &found,
                size,
                line: line && of == Wears::Drawn,
                own: &own,
                of,
            };
            if own.contains(&Piece::Fill) {
                filled.push(host.address(&found.local));
            }
            let mut warnings = Vec::new();
            look.worn(working, &wearer, ("", &mut warnings))?;
            if let Some(sides) = tile_of(node).and_then(|tile| tile.sides) {
                icons::reckoned(working, (&host.part, &found.local), sides)?;
            }
            for what in warnings {
                let address = host.address(&found.local);
                match said.iter_mut().find(|(known, _)| *known == what) {
                    Some((_, of)) => of.push(address),
                    None => said.push((what, vec![address])),
                }
            }
        }
        let said = said
            .into_iter()
            .map(|(what, of)| format!("{}{what}", super::listed(of.into_iter())));
        Ok((said.collect(), filled))
    }
}

/// The look `node` has, the pieces that are its own, and what it is.
fn worn(node: &Node) -> Option<(&Arc<Dress>, Vec<Piece>, Wears)> {
    let words = match &node.kind {
        Kind::Shape(shape, words) => match &shape.worn {
            Some(worn) => {
                let of = if worn.tile.is_some() { Wears::Tile } else { Wears::Drawn };
                return Some((&worn.dress, said_of(&worn.own), of));
            }
            None => words.as_ref()?,
        },
        Kind::Text(words) => words,
        Kind::Picture(picture, _) => {
            let worn = picture.worn.as_ref()?;
            return Some((&worn.dress, said_of(&worn.own), Wears::Picture));
        }
        Kind::Group(_) => return None,
    };
    let look = words.look()?;
    let own = look.filled.then_some(Piece::Fill);
    Some((&look.dress, own.into_iter().collect(), Wears::Text))
}

/// `shape` with the corner it gets from its look as it is put on ([`Known::put`]), which its text area
/// depends on.
pub(super) fn cornered(shape: &Shape) -> Cow<'_, Shape> {
    let points = shape.worn.as_ref().filter(|worn| !worn.own.corner);
    let points = points.and_then(|worn| worn.dress.corner);
    let (Some(points), Form::Preset { name, frame, .. }) = (points, &shape.form) else {
        return Cow::Borrowed(shape);
    };
    if *name != SQUARE && *name != ROUNDED {
        return Cow::Borrowed(shape);
    }
    let round = adjustment(points, (emu(frame[2]), emu(frame[3])));
    let mut shown = shape.clone();
    if let Form::Preset { name, corner, .. } = &mut shown.form {
        (*name, *corner) = if round == 0 {
            (SQUARE, None)
        } else {
            (ROUNDED, Some(round))
        };
    }
    Cow::Owned(shown)
}

/// The pieces of a look among `own`.
fn said_of(own: &Own) -> Vec<Piece> {
    let own = [
        (Piece::Fill, own.fill),
        (Piece::Line, own.line),
        (Piece::Corner, own.corner),
        (Piece::Shadow, own.shadow),
    ];
    own.into_iter().filter_map(|(piece, on)| on.then_some(piece)).collect()
}

/// What `node` is as the tile behind an icon.
fn tile_of(node: &Node) -> Option<Backing> {
    match &node.kind {
        Kind::Shape(shape, _) => shape.worn.as_ref()?.tile,
        _ => None,
    }
}

/// The look whose text the text of `node` is under, once it is on the slide.
pub(super) fn under(node: &Node) -> Option<&Dress> {
    worn(node).map(|(dress, ..)| &**dress)
}

/// The width and height of `shape`, EMU, and whether it is a line.
fn drawn(shape: &Shape) -> ((i64, i64), bool) {
    match &shape.form {
        Form::Preset {
            frame: [.., w, h],
            sweep,
            ..
        } => ((emu(*w), emu(*h)), sweep.is_some()),
        Form::Path(path) => ((0, 0), !path.closed()),
        Form::Line(..) => ((0, 0), true),
    }
}

/// Gives each text of `nodes`, laid out, that has no look and stands wholly on a shape with one that
/// look's text, where it says nothing itself: on the topmost shape or picture it touches. One a group of
/// the drawing measured takes its colour alone. Whether any changed.
pub(super) fn over(nodes: &mut [Node]) -> bool {
    let mut all = Vec::new();
    every(nodes, &mut all);
    let worn = |node: &Node| matches!(&node.kind, Kind::Shape(shape, _) if shape.worn.is_some());
    if !all.iter().any(|node| worn(node)) {
        return false;
    }
    let boxes: Vec<Box4> = all.iter().map(|node| bounds(node)).collect();
    let mut looks: HashMap<u64, RunLook> = HashMap::new();
    for (at, node) in all.iter().enumerate() {
        let Kind::Text(words) = &node.kind else { continue };
        if words.block.lines.iter().flatten().any(|run| run.look.is_some()) {
            continue;
        }
        let own = match words.block.degrees == 0.0 {
            true => words.shown(),
            false => bounds(node),
        };
        let below = all.iter().zip(&boxes).take(at).rev();
        let touched = below.filter(|(node, _)| match &node.kind {
            Kind::Shape(shape, _) => shape.fill.is_some(),
            Kind::Picture(..) => true,
            _ => false,
        });
        let meets = |b: &Box4| own[0] < b[2] && b[0] < own[2] && own[1] < b[3] && b[1] < own[3];
        let Some((Kind::Shape(shape, _), b)) = touched.map(|(node, b)| (&node.kind, b)).find(|(_, b)| meets(b)) else {
            continue;
        };
        let inside = b[0] - PAST <= own[0] && b[1] - PAST <= own[1] && own[2] <= b[2] + PAST && own[3] <= b[3] + PAST;
        let Some(worn) = shape.worn.as_ref().filter(|_| inside) else {
            continue;
        };
        if let Some(text) = &worn.dress.text {
            let free = node.place.root.is_none();
            let look = RunLook {
                dress: Arc::clone(&worn.dress),
                size: free && text.size.is_some(),
                bold: free && text.bold.is_some(),
                italic: free && text.italic.is_some(),
                colour: text.colour.is_some(),
                filled: worn.own.fill,
            };
            looks.insert(node.id, look);
        }
    }
    let changed = !looks.is_empty();
    each_text(nodes, &mut |id, words| {
        if let Some((look, text)) = looks.get(&id).and_then(|look| Some((look, look.dress.text.as_ref()?))) {
            given(words, look, text);
        }
    });
    changed
}

/// `words` in what `look` says of `text` and they do not say.
fn given(words: &mut Words, look: &RunLook, text: &DressText) {
    let first = |words: &Words| words.block.lines.iter().flatten().next().map_or(0.0, |run| run.size);
    let before = first(words);
    for run in words.block.lines.iter_mut().flatten() {
        let [size, bold, italic] = run.stated;
        let look = RunLook {
            size: look.size && !size,
            bold: look.bold && !bold,
            italic: look.italic && !italic,
            colour: look.colour && !run.colour.stated,
            ..look.clone()
        };
        if let Some(size) = text.size.filter(|_| look.size) {
            run.size = size;
        }
        if let Some(bold) = text.bold.filter(|_| look.bold) {
            run.bold = bold;
        }
        if let Some(italic) = text.italic.filter(|_| look.italic) {
            run.italic = italic;
        }
        if let Some(colour) = text.colour.clone().filter(|_| look.colour) {
            run.colour = Colour {
                theme: Some(colour),
                stated: true,
                ..run.colour.clone()
            };
        }
        run.look = Some(look);
    }
    // (a text in the middle of its place stays there; lines set for a smaller size are not run together)
    let after = first(words);
    let (sin, cos) = words.block.degrees.to_radians().sin_cos();
    let down = words.block.hang * (after - before);
    words.block.at = (words.block.at.0 - down * sin, words.block.at.1 + down * cos);
    if before > 0.0 {
        let larger = |pitch: f64| if pitch < after { pitch * after / before } else { pitch };
        words.block.pitch = words.block.pitch.map(larger);
    }
}
