//! Owns: the shape each of `ppt_tiles`' is made like ([`Pattern`]): a plain rectangle as
//! `ppt_add_shape` makes one (in the look the theme defines for shapes, and one of the deck's over it), or a copy of
//! the shape `like` names -- its geometry, fill, outline, effects and text frame, line k of the text in its paragraph k's format (the
//! paragraph's and its first run's; later lines in its last paragraph's) -- never its id,
//! alt text, link, kept values, turn or autofit: a tile's size is its cell's; and a shape
//! there already given a row's text by the same rule, in its own paragraphs' format
//! ([`filled`]).
//!
//! Must not: place a tile or write a value's record.

use super::WHERE;
use crate::edit::Working;
use crate::looks::wear::{DeckLook, Wearer, Wears};
use crate::place::Host;
use crate::read::compact::kind_word;
use crate::shapes::glued::drawingml_like;
use crate::shapes::new_look::{begun_under, theme_part};
use crate::text::{resolve_at, Found};
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::text_edit::{blank_like, paragraph_like};
use ooxml_drawingml::text_format::shape_body;
use ooxml_drawingml::transform::{of_properties, set_extent, set_offset};
use ooxml_slides::copies::{renumbered, with_relationships_from, Origin};
use ooxml_slides::default_text::Made;
use ooxml_slides::new_shapes::{autoshape, default_name, shape_name, with_shape_added, NewShape, TEXT_BOX_NAME};
use ooxml_slides::reshape::shape_at;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;
use serde_json::Value;
use std::sync::Arc;

/// What each tile is a copy of.
pub(super) struct Pattern {
    /// The shape, its text and all that is its own left out.
    shape: Element,
    /// Its paragraphs, each with its first run alone: a line's format.
    lines: Vec<Element>,
    /// What its copies' names start with.
    name: &'static str,
}

fn refused(message: String) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        message,
        WayOut::one(Value::from("ppt_add_shape")),
    )
    .at("like")
}

impl Pattern {
    /// A plain rectangle's, or that of the shape `like` names, what it relates to (a picture
    /// fill) carried to `host`'s part.
    ///
    /// # Errors
    /// `like` not found, or no autoshape or text box; one filled by its group.
    pub(super) fn of(
        working: &mut Working,
        host: &Host,
        (like, look): (Option<&str>, Option<&DeckLook>),
        language: &str,
    ) -> Result<Pattern, ToolError> {
        let plain = autoshape(
            &NewShape {
                id: 0,
                name: "",
                frame: Transform::default(),
                language,
            },
            "rect",
            &[],
        );
        let Some(like) = like else {
            let theme = theme_part(working, &host.part);
            let said = look.map(DeckLook::of_runs).unwrap_or_default();
            let (plain, _) = begun_under(working, &host.part, theme.as_deref(), (Made::Shape, &said), &plain)?;
            return Ok(Pattern::from(&plain, &plain, shape_name("rect")));
        };
        let source = resolve_at(working.deck(), like, "like")?;
        working.reads_shape(&source.part, &source.local);
        let shape = source
            .element(working.deck())
            .ok_or_else(|| ToolError::internal(format!("{like} went missing"), WHERE))?;
        let placeholder = child(&shape, "nvSpPr")
            .and_then(|n| child(n, "nvPr"))
            .and_then(|n| child(n, "ph"));
        let kind = if placeholder.is_some() {
            "placeholder"
        } else {
            kind_word(local(&shape))
        };
        if kind != "shape" {
            return Err(refused(format!(
                "{like} is a {kind}: like takes an autoshape or a text box"
            )));
        }
        if child(&shape, "spPr").is_some_and(|p| child(p, "grpFill").is_some()) {
            return Err(refused(format!(
                "{like} has its group's fill, which a copy outside the group has not"
            )));
        }
        let text_box = child(&shape, "nvSpPr")
            .and_then(|n| child(n, "cNvSpPr"))
            .is_some_and(|p| attr(p, "txBox") == Some("1"));
        let preset = child(&shape, "spPr")
            .and_then(|p| child(p, "prstGeom"))
            .and_then(|g| attr(g, "prst"));
        let name = if text_box {
            TEXT_BOX_NAME
        } else {
            shape_name(preset.unwrap_or_default())
        };
        let mut pattern = Pattern::from(&shape, &plain, name);
        // the paragraphs go along, for a picture bullet's relationship
        let mut whole = Owned::open(&pattern.shape);
        if let Some(body) = shape_body(&mut whole, true) {
            pattern.lines.iter().for_each(|line| body.push(Owned::open(line)));
        }
        let package = working.package_now()?;
        let carried = with_relationships_from(&package, &host.part, &whole.close(), Origin::Here(&source.part))
            .map_err(|e| refused(format!("{like} cannot be copied: {e}")))?;
        carried.read.iter().for_each(|read| working.depends_on(read));
        working.adopt(&carried.package)?;
        pattern.lines = paragraphs(&carried.shape);
        pattern.shape = without_paragraphs(&carried.shape);
        Ok(pattern)
    }

    /// `shape`'s, without what is its own; `plain`'s text body where it has none.
    fn from(shape: &Element, plain: &Element, name: &'static str) -> Pattern {
        let mut lines = paragraphs(shape);
        if lines.is_empty() {
            lines = paragraphs(plain);
        }
        let mut own = Owned::open(&without_paragraphs(shape));
        if let Some(non_visual) = own.child("nvSpPr") {
            if let Some(properties) = non_visual.child("cNvPr") {
                ["descr", "title", "hidden"]
                    .iter()
                    .for_each(|name| properties.remove_attr(name));
                without(properties, &["hlinkClick", "hlinkHover", "extLst"]);
            }
            if let Some(properties) = non_visual.child("nvPr") {
                without(properties, &["custDataLst"]);
            }
        }
        if let Some(frame) = shape_body(&mut own, true).and_then(|b| b.child("bodyPr")) {
            without(frame, &["normAutofit", "spAutoFit"]);
        }
        Pattern {
            shape: own.close(),
            lines,
            name,
        }
    }

    /// It in `look`, as the tile `id` of `size` has it, which is put on `host`'s part for that.
    ///
    /// # Errors
    /// The part.
    pub(super) fn wear(
        &mut self,
        working: &mut Working,
        host: &Host,
        (look, id, size): (&DeckLook, u64, (i64, i64)),
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let lost = || ToolError::internal("a tile went missing", WHERE);
        let frame = Transform {
            cx: size.0,
            cy: size.1,
            ..Transform::default()
        };
        let tree = working.tree(&host.part)?;
        let root = with_shape_added(tree.root(), self.tile(id, &frame, "")).ok_or_else(lost)?;
        working.put(&host.part, tree.with_root(Arc::new(root)));
        let found = Found {
            part: host.part.clone(),
            sheet: host.sheet.clone(),
            local: id.to_string(),
        };
        let wearer = Wearer {
            found: &found,
            size,
            line: false,
            own: &[],
            of: Wears::Shape,
        };
        look.worn(working, &wearer, (&host.address(&found.local), warnings))?;
        let tree = working.tree(&host.part)?;
        let place = working.index(&tree).find(&found.local).map(|one| one.path.clone());
        let made = place.and_then(|path| shape_at(tree.root(), &path)).ok_or_else(lost)?;
        self.shape = without_paragraphs(made);
        Ok(())
    }

    /// How many lines have a format of their own.
    pub(super) fn lines(&self) -> usize {
        self.lines.len()
    }

    /// The tile `id` at `frame`, its text `text`.
    pub(super) fn tile(&self, id: u64, frame: &Transform, text: &str) -> Element {
        let copy = renumbered(&self.shape, &[id]);
        let a = drawingml_like(&copy);
        let mut tile = Owned::open(&copy);
        if let Some(properties) = tile.child("nvSpPr").and_then(|n| n.child("cNvPr")) {
            properties.set_attr("name", &default_name(self.name, id));
        }
        if let Some(properties) = tile.child("spPr") {
            let transform = of_properties(properties, &a);
            transform.remove_attr("rot");
            set_offset(transform, &a, Some(frame.x), Some(frame.y), frame);
            set_extent(transform, &a, Some(frame.cx), Some(frame.cy), frame);
        }
        write_lines(&mut tile, &self.lines, text);
        tile.close()
    }
}

/// `shape` with its text `text`, line k in its own paragraph k's format, as a tile takes its
/// pattern's: its place, look, text frame and all else its own as they are.
pub(super) fn filled(shape: &Element, text: &str) -> Element {
    let mut lines = paragraphs(shape);
    if lines.is_empty() {
        lines.push(Owned::like(&drawingml_like(shape), "p").close());
    }
    let mut filled = Owned::open(&without_paragraphs(shape));
    write_lines(&mut filled, &lines, text);
    filled.close()
}

/// How many paragraphs `shape`'s text has: the lines with a format of their own.
pub(super) fn lines_of(shape: &Element) -> usize {
    paragraphs(shape).len().max(1)
}

/// `text` as `shape`'s paragraphs (it has none): line k like `lines`' k-th, later ones like
/// its last; one with no text keeps its format for the next text put there.
fn write_lines(shape: &mut Owned, lines: &[Element], text: &str) {
    let Some(body) = shape_body(shape, true) else {
        return;
    };
    for (at, line) in text.split('\n').enumerate() {
        if let Some(like) = lines.get(at).or(lines.last()) {
            let made = if line.is_empty() {
                blank_like(like)
            } else {
                paragraph_like(like, line)
            };
            body.push(Owned::open(&made));
        }
    }
}

/// `element` without its children named `names`.
fn without(element: &mut Owned, names: &[&str]) {
    for name in names {
        while let Some(at) = element.place(name) {
            element.remove(at);
        }
    }
}

fn without_paragraphs(shape: &Element) -> Element {
    let mut shape = Owned::open(shape);
    if let Some(body) = shape.child("txBody") {
        without(body, &["p"]);
    }
    shape.close()
}

/// `shape`'s paragraphs, each with its first run (or field) alone, no link on it.
fn paragraphs(shape: &Element) -> Vec<Element> {
    let Some(body) = child(shape, "txBody") else {
        return Vec::new();
    };
    let one_run = |paragraph: &Element| {
        let mut paragraph = Owned::open(paragraph);
        let runs = [paragraph.places("r"), paragraph.places("fld")].concat();
        let first = runs.iter().min().copied();
        let mut others: Vec<usize> = runs.into_iter().filter(|at| Some(*at) != first).collect();
        others.sort_unstable();
        for at in others.into_iter().rev() {
            paragraph.remove(at);
        }
        if let Some(properties) = first.and_then(|at| paragraph.at(at)).and_then(|r| r.child("rPr")) {
            without(properties, &["hlinkClick", "hlinkMouseOver"]);
        }
        paragraph.close()
    };
    body.child_elements()
        .filter(|p| local(p) == "p")
        .map(|p| one_run(p))
        .collect()
}
