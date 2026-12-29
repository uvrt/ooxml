//! Owns: a text as the deck has it, in the form `ppt_set_text` writes it ([`Said`], from
//! `ooxml_drawingml::text_edit::stated`): formats as the tools' arguments name them ([`Format`]), a
//! link by its address, a symbol by its face and code; and what else the text has, for which that
//! form has no word (`kept`). `ppt_read_slides`' `write` gives it, and `ppt_set_text`
//! leaves a text alone that is sent as it is there ([`is_there`]), so what has no word is not lost.
//!
//! Must not: write a text, name a format for a reply, or resolve what the place gives.

use super::cells::table_of;
use super::facts::body_text;
use super::holder::{cell_text_body, Place};
use super::links::part_of;
use super::spec::Spec;
use super::styles::{Paragraph, Run};
use crate::args::{Align, Bullet, Format};
use crate::edit::Working;
use crate::read::geometry::PERCENT;
use ooxml_colour::spec::{ColourSpec, SpecKind};
use ooxml_drawingml::text_edit::{stated, Stated, StatedPiece};
use ooxml_drawingml::text_format::BulletFormat;
use ooxml_opc::Relationships;
use ooxml_slides::new_parts::notes;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::PartKind;
use ooxml_tools::ToolError;
use ooxml_xml::view::child;
use ooxml_xml::Element;
use std::sync::Arc;

mod kept;

/// What a link that is no address is called.
const JUMP: &str = "a link within the deck";

/// A text as its form says it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Said {
    pub lines: Vec<Line>,
}

/// A paragraph: its text in one format after another, what it states itself, what else it has.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Line {
    pub pieces: Vec<Piece>,
    pub format: Format,
    kept: Vec<String>,
}

/// Text in one format; a symbol's characters, as many as there are.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Piece {
    pub text: String,
    pub format: Format,
    kept: Vec<String>,
}

impl Piece {
    fn of(read: StatedPiece, links: &Relationships) -> Piece {
        let (format, mut kept) = (read.format, read.kept);
        let address = format.hyperlink.flatten().and_then(|id| {
            let link = links.get(&id).filter(|link| link.external && !link.target.is_empty());
            if link.is_none() {
                kept.push(JUMP.to_owned());
            }
            link.map(|link| link.target.clone())
        });
        let code = read.text.chars().next().map(u32::from).unwrap_or_default();
        Piece {
            format: Format {
                bold: format.bold,
                italic: format.italic,
                underline: format.underline,
                size: format.size,
                font: format.font,
                color: format.colour.as_ref().map(colour_said),
                hyperlink: address,
                symbol: format.symbol.map(|face| format!("{} {code:04X}", face.typeface)),
                ..Format::default()
            },
            text: read.text,
            kept,
        }
    }
}

impl Line {
    fn of(read: Stated, links: &Relationships) -> Line {
        let format = read.format;
        Line {
            pieces: read.pieces.into_iter().map(|piece| Piece::of(piece, links)).collect(),
            format: Format {
                align: format.align.map(|align| match align {
                    "ctr" => Align::Center,
                    "r" => Align::Right,
                    "just" => Align::Justify,
                    _ => Align::Left,
                }),
                bullet: format.bullet.map(|bullet| match bullet {
                    BulletFormat::None => Bullet::None,
                    BulletFormat::Char { .. } => Bullet::Bullet,
                    BulletFormat::Number => Bullet::Number,
                }),
                level: format.level,
                space_before: format.space_before,
                space_after: format.space_after,
                line_spacing: format.line_spacing,
                ..Format::default()
            },
            kept: read.kept,
        }
    }

    /// As `ppt_set_text` takes it once the names of its formats are resolved.
    pub(super) fn given(&self) -> Paragraph {
        let run = |piece: &Piece| {
            let format = piece.format.clone();
            Run {
                text: piece.text.clone(),
                bold: format.bold,
                italic: format.italic,
                underline: format.underline,
                size: format.size,
                font: format.font,
                color: format.color,
                hyperlink: format.hyperlink,
                symbol: format.symbol,
            }
        };
        Paragraph {
            runs: self.pieces.iter().map(run).collect(),
            align: self.format.align,
            bullet: self.format.bullet,
            level: self.format.level,
            space_before: self.format.space_before,
            space_after: self.format.space_after,
            line_spacing: self.format.line_spacing,
        }
    }
}

impl Said {
    /// The text of `body`, whose part has the relationships `links`.
    pub(crate) fn of(body: &Element, links: &Relationships) -> Said {
        Said::read(stated(body), links)
    }

    /// The text read as `lines`, whose part has the relationships `links`.
    pub(super) fn read(lines: Vec<Stated>, links: &Relationships) -> Said {
        Said {
            lines: lines.into_iter().map(|line| Line::of(line, links)).collect(),
        }
    }
}

/// A colour as a tool takes it: `accent2`, `tx1 lumMod=75%`, `#595959`.
fn colour_said(colour: &ColourSpec) -> String {
    let mut out = match colour.kind() {
        SpecKind::Rgb => format!("#{}", colour.value()),
        SpecKind::Scheme => colour.value().to_owned(),
    };
    for (name, value) in colour.modifiers() {
        #[allow(clippy::cast_precision_loss, reason = "a modifier is far below 2^52")]
        out.push_str(&match value {
            Some(value) if PERCENT.contains(name) => format!(" {name}={}%", *value as f64 / 1000.0),
            Some(value) => format!(" {name}={value}"),
            None => format!(" {name}"),
        });
    }
    out
}

/// Whether `place` has the plain `text`, or what `spec` states, now: then there is nothing to write. A
/// layout's text is always written, which marks it as its placeholder's prompt.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn is_there(working: &mut Working, place: &Place<'_>, text: &str, spec: &Spec) -> Result<bool, ToolError> {
    let part = part_of(place);
    if working.deck().kind_of(part) == Some(PartKind::Layout) {
        return Ok(false);
    }
    if let Place::Shape { found, .. } = place {
        working.reads_shape(part, &found.local);
    }
    let tree = working.tree(part)?;
    let root = tree.root();
    let path = match place {
        Place::Shape { found, .. } => working.index(&tree).find(&found.local).map(|shape| shape.path.clone()),
        Place::Notes(_) => notes::body_path(root),
    };
    let Some(shape) = path.and_then(|path| shape_at(root, &path)) else {
        return Ok(false);
    };
    let body = match place {
        Place::Shape { cells: [cell, ..], .. } => table_of(shape).and_then(|table| cell_text_body(table, *cell)),
        _ => child(shape, "txBody").map(|body| Arc::new(body.clone())),
    };
    let Some(body) = body else {
        return Ok(false);
    };
    if !spec.has_paragraphs() {
        return Ok(body_text(Some(&body)) == text);
    }
    let lines = stated(&body);
    let mut pieces = lines.iter().flat_map(|line| &line.pieces);
    let links = if pieces.any(|piece| piece.format.hyperlink.is_some()) {
        working.depends_on(&ooxml_opc::name::rels_for(part));
        working.package_now()?.relationships(part).unwrap_or_default()
    } else {
        Relationships::default()
    };
    let there: Vec<Paragraph> = Said::read(lines, &links).lines.iter().map(Line::given).collect();
    Ok(Spec::of(Some(&there), None).is_ok_and(|there| there.states_the_same(spec)))
}
