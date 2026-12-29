//! Owns: `ppt_set_text`'s text spec -- `paragraphs` (each its runs and its formatting) and
//! `frame` -- read from an item ([`Spec::of`]) and written ([`write_spec`]): the links its runs
//! state related, the text written with what they and its paragraphs state, and what their silence
//! means (`ooxml_drawingml::text_edit`), a new character bullet hung as PowerPoint hangs it, then the
//! frame; a text that is there as the spec states it is left as it is (`super::as_written`); a symbol
//! run's symbol face (its character made ready by `one_text`, `super::symbol`).
//! The names a call gives its formats are resolved before (`super::styles`).
//!
//! Must not: resolve a target, say what silence means, or write DrawingML itself (`text_format`
//! and `text_edit` do).

use super::as_written::is_there;
use super::format_text::{char_bullets, frame_pass};
use super::holder::{Place, Scope};
use super::links::{no_address, part_of, related, unused_dropped};
use super::rewrite;
use super::styles::{Paragraph, Run};
use crate::args::{Align, Anchor, Autofit, Bullet, TextFrame};
use crate::edit::Working;
use ooxml_colour::spec::{self, ColourSpec, SpecError, DECK_SCHEMES};
use ooxml_drawingml::text_edit::{rewrite_body, NewText, SpecParagraph, Told};
use ooxml_drawingml::text_format::{format_frame, AutofitMode, BulletFormat, FrameFormat, ParagraphFormat, RunFormat};
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::Tree;
use serde_json::Value;
use std::sync::Arc;

/// EMU per point.
const EMU_PER_POINT: f64 = 12_700.0;
/// A line break in a run's text.
const LINE_BREAK: char = '\u{b}';

/// A text spec as it is written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spec {
    paragraphs: Vec<SpecParagraph>,
    /// The hyperlink address each piece of each paragraph states, related when it is written.
    links: Vec<Vec<Option<String>>>,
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
        let given = paragraphs.unwrap_or_default();
        let read = given
            .iter()
            .flat_map(lines)
            .map(|p| paragraph(&p))
            .collect::<Result<Vec<_>, _>>()?;
        let (mut written, links): (Vec<_>, Vec<_>) = read.into_iter().unzip();
        if paragraphs.is_some() && written.is_empty() {
            written.push(SpecParagraph::default());
        }
        Ok(Spec {
            paragraphs: written,
            links,
            frame: frame.map(frame_format).unwrap_or_default(),
        })
    }

    /// The plain text its paragraphs write (`\n` between them).
    pub(crate) fn text(&self) -> String {
        self.paragraphs
            .iter()
            .map(|p| p.pieces.iter().map(|(text, _)| text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Whether it states paragraphs (not plain text alone).
    pub(crate) fn has_paragraphs(&self) -> bool {
        !self.paragraphs.is_empty()
    }

    /// Whether its paragraphs state what `other`'s do, however their runs are cut.
    pub(crate) fn states_the_same(&self, other: &Spec) -> bool {
        self.whole() == other.whole()
    }

    /// Its paragraphs, each a text in one format and with one link after another.
    fn whole(&self) -> Vec<(Stretches<'_>, &ParagraphFormat)> {
        let each = self.paragraphs.iter().zip(&self.links);
        each.map(|(paragraph, links)| {
            let mut out: Stretches<'_> = Vec::new();
            // (an empty text without a format says nothing)
            let pieces = paragraph
                .pieces
                .iter()
                .filter(|(text, f)| !text.is_empty() || !f.is_empty());
            for ((text, format), link) in pieces.zip(links.iter().chain(std::iter::repeat(&None))) {
                match out.last_mut().filter(|(_, f, l)| *f == format && *l == link) {
                    Some((whole, ..)) => whole.push_str(text),
                    None => out.push((text.clone(), format, link)),
                }
            }
            (out, &paragraph.format)
        })
        .collect()
    }
}

/// A paragraph's text, each part of one format and link.
type Stretches<'s> = Vec<(String, &'s RunFormat, &'s Option<String>)>;

/// The paragraphs `given` writes: a line feed in a run's text ends one, and what follows is in
/// another of the same formatting.
fn lines(given: &Paragraph) -> Vec<Paragraph> {
    let another = || Paragraph {
        runs: Vec::new(),
        ..given.clone()
    };
    let mut out = vec![another()];
    for run in &given.runs {
        for (n, text) in run.text.split('\n').enumerate() {
            if n > 0 {
                out.push(another());
            }
            if let Some(last) = out.last_mut() {
                last.runs.push(Run {
                    text: text.to_owned(),
                    ..run.clone()
                });
            }
        }
    }
    out
}

/// A paragraph argument as it is written, its runs cut at line breaks (0.1's `apply_spec`), and the
/// address each piece links to. A break is formatted as its run is; a paragraph without text as its
/// last run is.
fn paragraph(given: &Paragraph) -> Result<(SpecParagraph, Vec<Option<String>>), ToolError> {
    let mut pieces = Vec::new();
    let mut links = Vec::new();
    let mut empty = None;
    for run in &given.runs {
        let format = run_format(run).map_err(colour_refusal)?;
        let bare = RunFormat {
            symbol: None,
            ..format.clone()
        };
        for (position, part) in run.text.split(LINE_BREAK).enumerate() {
            if position > 0 {
                pieces.push((LINE_BREAK.to_string(), bare.clone()));
                links.push(None);
            }
            if !part.is_empty() {
                pieces.push((part.to_owned(), format.clone()));
                if run.hyperlink.as_deref() == Some("") {
                    return Err(no_address());
                }
                links.push(run.hyperlink.clone());
            }
        }
        empty = Some((String::new(), bare));
    }
    if pieces.is_empty() {
        pieces.extend(empty);
    }
    let format = ParagraphFormat {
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
        bullet: given.bullet.map(|b| match b {
            Bullet::None => BulletFormat::None,
            Bullet::Number => BulletFormat::Number,
            Bullet::Bullet => BulletFormat::Char { hanging: None },
        }),
    };
    Ok((SpecParagraph { pieces, format }, links))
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

/// What an item wrote.
pub(crate) struct Wrote {
    /// What is told of its text.
    pub told: Vec<Told>,
    /// Whether its text changed.
    pub text: bool,
    /// Whether its frame did, where it states one.
    pub frame: Option<bool>,
}

impl Wrote {
    /// `judged` told what changed of `target`; `more`: what goes with its text did. Whether anything.
    pub(crate) fn note(&self, judged: &mut Judged, target: &str, more: bool) -> bool {
        judged.note(target, "text", self.text || more);
        if let Some(frame) = self.frame {
            judged.note(target, "frame", frame);
        }
        self.text || more || self.frame == Some(true)
    }
}

/// `text`, or the paragraphs `spec` states, written on `place` where they are not there yet, then its
/// frame; what they changed.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn write_spec(working: &mut Working, place: Place<'_>, text: &str, spec: &Spec) -> Result<Wrote, ToolError> {
    let part = part_of(&place);
    // (a part nothing is written in keeps its tree)
    let first = working.tree(part)?;
    let told = if is_there(working, &place, text, spec)? {
        Vec::new()
    } else {
        write_words(working, place, text, spec)?
    };
    let then = working.tree(part)?;
    frame_pass(working, place, &spec.frame)?;
    let last = working.tree(part)?;
    let same = |a: &Tree, b: &Tree| Arc::ptr_eq(a.root(), b.root());
    Ok(Wrote {
        told,
        text: !same(&first, &then),
        frame: (!spec.frame.is_empty()).then(|| !same(&then, &last)),
    })
}

/// [`write_spec`]'s text; what is told of it.
fn write_words(working: &mut Working, place: Place<'_>, text: &str, spec: &Spec) -> Result<Vec<Told>, ToolError> {
    if !spec.has_paragraphs() {
        return Ok(rewrite(working, place, &NewText::Plain(text))?.told);
    }
    let part = part_of(&place);
    // each run's link related in run order, as 0.1's runs link one by one
    let mut paragraphs = spec.paragraphs.clone();
    let mut added = Vec::new();
    for (paragraph, links) in paragraphs.iter_mut().zip(&spec.links) {
        for ((_, format), link) in paragraph.pieces.iter_mut().zip(links) {
            if let Some(address) = link {
                let (id, new) = related(working, part, address)?;
                if new {
                    added.push(id.clone());
                }
                format.hyperlink = Some(Some(id));
            }
        }
    }
    let made = rewrite(working, place, &NewText::Spec(&paragraphs))?;
    for id in added {
        unused_dropped(working, part, &id)?;
    }
    for index in made.bullets {
        char_bullets(working, place, Scope::Paragraph(index))?;
    }
    Ok(made.told)
}

/// `shape` (a new one, with a text body) with one paragraph of `lines`, each a list of runs,
/// a line break between them.
pub(crate) fn with_lines(
    shape: &ooxml_xml::Element,
    lines: &[Vec<(String, RunFormat)>],
    format: &ParagraphFormat,
    frame: &FrameFormat,
) -> Option<ooxml_xml::Element> {
    let mut pieces: Vec<(String, RunFormat)> = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            // (a break as large as its line, which it would else make taller)
            let format = pieces.last().map(|(_, format)| format.clone());
            pieces.push((LINE_BREAK.to_string(), format.unwrap_or_default()));
        }
        pieces.extend(line.iter().cloned());
    }
    let format = format.clone();
    let spec = [SpecParagraph { pieces, format }];
    let mut owned = Owned::open(shape);
    let body = owned.child("txBody")?;
    *body = Owned::open(&rewrite_body(&body.clone().close(), &NewText::Spec(&spec)).body);
    format_frame(body, frame);
    Some(owned.close())
}
