//! Owns: `ppt_set_text`'s text spec -- `paragraphs` (each its runs and its formatting) and
//! `frame` -- read from an item ([`Spec::of`]) and written as pptx-agent 0.1's `apply_spec`
//! writes it ([`write_spec`]): the plain text first (as `text` writes it, each surviving
//! character keeping its formatting), each paragraph then cut into its runs
//! (`ooxml_drawingml::text_edit::resegment`), each run's stated formatting (a symbol run's
//! symbol face, its character made ready by `one_text`, `super::symbol`), each paragraph's
//! (a character bullet last, hung as PowerPoint hangs it), then the frame.
//!
//! Must not: resolve a target or write the plain text (the tool does), or write DrawingML
//! itself (`text_format` and `text_edit` do).

use super::format_text::{char_bullets, frame_pass};
use super::holder::{change_bodies, Place, Scope};
use super::links::{no_address, part_of, related, unused_dropped};
use crate::args::{Align, Anchor, Autofit, Bullet, Paragraph, Run, TextFrame};
use crate::edit::Working;
use ooxml_colour::spec::{self, ColourSpec, SpecError, DECK_SCHEMES};
use ooxml_drawingml::text_edit::{replace_body_text, resegment};
use ooxml_drawingml::text_format::{
    format_frame, format_paragraph, format_run, paragraph_places, run_places, AutofitMode, BulletFormat, FrameFormat,
    ParagraphFormat, RunFormat,
};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::Owned;
use serde_json::Value;

/// EMU per point.
const EMU_PER_POINT: f64 = 12_700.0;
/// A line break in a run's text.
const LINE_BREAK: char = '\u{b}';

/// One paragraph of a spec, as it is written.
#[derive(Debug, Clone, PartialEq)]
struct SpecParagraph {
    /// Its text cut into runs and breaks (`\v`).
    pieces: Vec<String>,
    /// Each text piece's run formatting, in order (its hyperlink related when written).
    runs: Vec<RunFormat>,
    /// Each text piece's hyperlink address, in order.
    links: Vec<Option<String>>,
    /// Its formatting, without a character bullet.
    format: ParagraphFormat,
    /// Whether it gets a character bullet.
    char_bullet: bool,
}

/// A text spec as it is written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spec {
    paragraphs: Vec<SpecParagraph>,
    /// The frame, where the item states one.
    pub frame: FrameFormat,
}

impl Spec {
    /// The spec `paragraphs` (none: `text` alone) and `frame` state; a spec of no paragraphs
    /// is one empty paragraph (0.1's `TextSpec`).
    ///
    /// # Errors
    /// A refusal for a run's colour that is not one ([`deck_colour`]) or an empty hyperlink.
    pub(crate) fn of(paragraphs: Option<&[Paragraph]>, frame: Option<&TextFrame>) -> Result<Spec, ToolError> {
        let mut out: Vec<SpecParagraph> = paragraphs
            .unwrap_or_default()
            .iter()
            .map(paragraph)
            .collect::<Result<_, _>>()?;
        if paragraphs.is_some() && out.is_empty() {
            out.push(paragraph(&Paragraph {
                runs: Vec::new(),
                align: None,
                bullet: None,
                level: None,
                space_before: None,
                space_after: None,
                line_spacing: None,
            })?);
        }
        Ok(Spec {
            paragraphs: out,
            frame: frame.map(frame_format).unwrap_or_default(),
        })
    }

    /// The plain text its paragraphs write (`\n` between them).
    pub(crate) fn text(&self) -> String {
        self.paragraphs
            .iter()
            .map(|p| p.pieces.concat())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Whether it states paragraphs (not plain text alone).
    pub(crate) fn has_paragraphs(&self) -> bool {
        !self.paragraphs.is_empty()
    }
}

/// A paragraph argument as it is written: its runs cut at line breaks (0.1's `apply_spec`).
fn paragraph(given: &Paragraph) -> Result<SpecParagraph, ToolError> {
    let mut pieces = Vec::new();
    let mut runs = Vec::new();
    let mut links = Vec::new();
    for run in &given.runs {
        for (position, part) in run.text.split(LINE_BREAK).enumerate() {
            if position > 0 {
                pieces.push(LINE_BREAK.to_string());
            }
            if !part.is_empty() {
                pieces.push(part.to_owned());
                runs.push(run_format(run).map_err(colour_refusal)?);
                if run.hyperlink.as_deref() == Some("") {
                    return Err(no_address());
                }
                links.push(run.hyperlink.clone());
            }
        }
    }
    Ok(SpecParagraph {
        pieces,
        runs,
        links,
        format: ParagraphFormat {
            align: given.align.map(|a| match a {
                Align::Left => "l",
                Align::Center => "ctr",
                Align::Right => "r",
                Align::Justify => "just",
            }),
            level: given.level,
            space_before: given.space_before,
            space_after: given.space_after,
            line_spacing: given.line_spacing,
            bullet: match given.bullet {
                Some(Bullet::None) => Some(BulletFormat::None),
                Some(Bullet::Number) => Some(BulletFormat::Number),
                Some(Bullet::Bullet) | None => None,
            },
        },
        char_bullet: given.bullet == Some(Bullet::Bullet),
    })
}

/// A run argument's stated formatting (its hyperlink related when written).
fn run_format(run: &Run) -> Result<RunFormat, SpecError> {
    Ok(RunFormat {
        bold: run.bold,
        italic: run.italic,
        underline: run.underline,
        strike: None,
        size: run.size,
        spacing: None,
        font: run.font.clone(),
        symbol: run
            .symbol
            .as_deref()
            .and_then(|s| super::symbol::Symbol::parse(s, "").ok().flatten())
            .map(|s| s.face()),
        colour: run.color.as_deref().map(deck_colour).transpose()?,
        hyperlink: None,
    })
}

/// The colour a deck's specification names (0.1's `Color.parse`): [`ooxml_colour::spec`],
/// its theme colours the deck's (`phClr` among them).
///
/// # Errors
/// [`SpecError`] for text that is not a colour.
pub(crate) fn deck_colour(given: &str) -> Result<ColourSpec, SpecError> {
    spec::parse(given, DECK_SCHEMES)
}

/// A colour refused as 0.1 refuses it: `invalid_arguments`, the parser's words, the forms a
/// colour takes as the way out.
pub(crate) fn colour_refusal(error: SpecError) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        error.0,
        WayOut::names(["accent1", "tx1 lumMod=75%", "1F4E79"]).unwrap_or_else(|| WayOut::one(Value::from("accent1"))),
    )
}

/// A frame argument as a body's frame formatting.
fn frame_format(frame: &TextFrame) -> FrameFormat {
    let emu = |points: f64| (points * EMU_PER_POINT).round_ties_even() as i64;
    FrameFormat {
        insets: frame
            .insets
            .as_ref()
            .map(|i| [emu(i.left), emu(i.top), emu(i.right), emu(i.bottom)]),
        anchor: frame.anchor.map(|a| match a {
            Anchor::Top => "t",
            Anchor::Middle => "ctr",
            Anchor::Bottom => "b",
        }),
        wrap: frame.wrap,
        autofit: frame.autofit.map(|a| match a {
            Autofit::None => AutofitMode::None,
            Autofit::Normal => AutofitMode::Normal,
            Autofit::Shape => AutofitMode::Shape,
        }),
        font_scale: None,
    }
}

/// `spec`'s runs, paragraphs and frame written on `place`, whose plain text is the spec's
/// already.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn write_spec(working: &mut Working, place: Place<'_>, spec: &Spec) -> Result<(), ToolError> {
    if spec.has_paragraphs() {
        let part = part_of(&place);
        // each run's link related in run order, as 0.1's runs link one by one
        let mut paragraphs = spec.paragraphs.clone();
        let mut added = Vec::new();
        for paragraph in &mut paragraphs {
            for (format, link) in paragraph.runs.iter_mut().zip(&paragraph.links) {
                if let Some(address) = link {
                    let (id, new) = related(working, part, address)?;
                    if new {
                        added.push(id.clone());
                    }
                    format.hyperlink = Some(Some(id));
                }
            }
        }
        change_bodies(working, place, false, |body, _| shaped(body, &paragraphs))?;
        for id in added {
            unused_dropped(working, part, &id)?;
        }
        for (index, _) in spec.paragraphs.iter().enumerate().filter(|(_, p)| p.char_bullet) {
            char_bullets(working, place, Scope::Paragraph(index))?;
        }
    }
    frame_pass(working, place, &spec.frame)
}

/// Each paragraph of `body` cut into its spec's runs, its runs and itself formatted.
fn shaped(body: &mut Owned, paragraphs: &[SpecParagraph]) {
    let places = paragraph_places(body);
    for (spec, at) in paragraphs.iter().zip(places) {
        let Some(paragraph) = body.at(at) else {
            continue;
        };
        if !spec.pieces.is_empty() {
            if let Some(cut) = resegment(&paragraph.clone().close(), &spec.pieces) {
                *paragraph = Owned::open(&cut);
            }
        }
        for (run, format) in run_places(paragraph).into_iter().zip(&spec.runs) {
            if let (Some(run), false) = (paragraph.at(run), format.is_empty()) {
                format_run(run, format);
            }
        }
        format_paragraph(paragraph, &spec.format);
    }
}

/// `shape` (a new one, with a text body) with one paragraph of `lines`, each a list of runs,
/// a line break between them.
pub(crate) fn with_lines(
    shape: &ooxml_xml::Element,
    lines: &[Vec<(String, RunFormat)>],
    format: &ParagraphFormat,
    frame: &FrameFormat,
) -> Option<ooxml_xml::Element> {
    let mut spec = SpecParagraph {
        pieces: Vec::new(),
        runs: Vec::new(),
        links: Vec::new(),
        format: format.clone(),
        char_bullet: false,
    };
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            spec.pieces.push(LINE_BREAK.to_string());
        }
        for (text, run) in line {
            spec.pieces.push(text.clone());
            spec.runs.push(run.clone());
        }
    }
    let mut owned = Owned::open(shape);
    let body = owned.child("txBody")?;
    *body = Owned::open(&replace_body_text(&body.clone().close(), &spec.pieces.concat()));
    shaped(body, &[spec]);
    // (a break as large as its line, which it would else make taller)
    let paragraph = body.places("p").first().and_then(|at| body.at(*at));
    if let Some(paragraph) = paragraph {
        for (at, line) in paragraph.places("br").into_iter().zip(lines) {
            if let (Some(end), Some((_, run))) = (paragraph.at(at), line.last()) {
                format_run(end, run);
            }
        }
    }
    format_frame(body, frame);
    Some(owned.close())
}
