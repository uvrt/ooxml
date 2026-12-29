//! Owns: a text spec's `paragraphs` as they are given, read into the plain form that is
//! written ([`resolved`]; decision named-formats-2026-12-29): the formats a call names once
//! (`styles`) put where a run or a paragraph names one, a paragraph's `text` as its one run, a
//! symbol as its character, `repeat` as that many. What comes out states every format where it
//! holds, so nothing after it knows of styles.
//!
//! A format comes from the first that says it: the run, the run's style, the paragraph (a run's
//! format given there is its runs'), the paragraph's style. A paragraph's own (its spacing, its
//! bullet) from the paragraph, its style, then the styles its runs name, the first that says it.
//!
//! Must not: write anything, or keep a style after the call (another agent, or a call beside
//! this one, could give the name another meaning).

use super::spec::{colour_refusal, deck_colour};
use super::symbol::symbol_run;
use crate::args::{Align, Bullet, Format, Paragraph as GivenParagraph, Run as GivenRun};
use ooxml_base::pyfmt::repr_str;
use ooxml_fonts::OfficeTables;
use ooxml_tools::{NameOr, Named, Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

/// A run as it is written: its text and every format it has.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Run {
    pub text: String,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub size: Option<f64>,
    pub font: Option<String>,
    pub color: Option<String>,
    pub hyperlink: Option<String>,
    pub symbol: Option<String>,
}

/// A paragraph as it is written.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Paragraph {
    pub runs: Vec<Run>,
    pub align: Option<Align>,
    pub bullet: Option<Bullet>,
    pub level: Option<i64>,
    pub space_before: Option<f64>,
    pub space_after: Option<f64>,
    pub line_spacing: Option<f64>,
}

/// The longest text `repeat` repeats, in characters: it is for a symbol or a few characters, and a
/// long text a few hundred times would be millions in one run.
const REPEATED: usize = 20;

/// The formats a call names.
pub(crate) type Styles = Named<Format>;

/// `first`'s fields, and `then`'s where it says nothing.
pub(crate) fn over(first: &Format, then: &Format) -> Format {
    let text = |a: &Option<String>, b: &Option<String>| a.as_ref().or(b.as_ref()).cloned();
    Format {
        bold: first.bold.or(then.bold),
        italic: first.italic.or(then.italic),
        underline: first.underline.or(then.underline),
        size: first.size.or(then.size),
        font: text(&first.font, &then.font),
        color: text(&first.color, &then.color),
        hyperlink: text(&first.hyperlink, &then.hyperlink),
        symbol: text(&first.symbol, &then.symbol),
        align: first.align.or(then.align),
        bullet: first.bullet.or(then.bullet),
        level: first.level.or(then.level),
        space_before: first.space_before.or(then.space_before),
        space_after: first.space_after.or(then.space_after),
        line_spacing: first.line_spacing.or(then.line_spacing),
    }
}

/// What a paragraph says itself.
fn own(p: &GivenParagraph) -> Format {
    Format {
        bold: p.bold,
        italic: p.italic,
        underline: p.underline,
        size: p.size,
        font: p.font.clone(),
        color: p.color.clone(),
        hyperlink: p.hyperlink.clone(),
        symbol: None,
        align: p.align,
        bullet: p.bullet,
        level: p.level,
        space_before: p.space_before,
        space_after: p.space_after,
        line_spacing: p.line_spacing,
    }
}

/// What a run says itself.
fn own_run(r: &GivenRun) -> Format {
    Format {
        bold: r.bold,
        italic: r.italic,
        underline: r.underline,
        size: r.size,
        font: r.font.clone(),
        color: r.color.clone(),
        hyperlink: r.hyperlink.clone(),
        symbol: r.symbol.clone(),
        ..Format::default()
    }
}

/// A name without what a model writes in different ways: capitals, `-`, `_`, spaces, the `$`
/// of a ref.
fn folded(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '-' | '_' | '$') && !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The format of `styles` that `name` names: as it is written, else the one alike but for what
/// [`folded`] leaves out.
fn known<'s>(styles: Option<&'s Styles>, name: &str) -> Option<&'s (String, Format)> {
    let given = styles.map(|s| s.0.as_slice()).unwrap_or_default();
    let mut alike = given.iter().filter(|(n, _)| folded(n) == folded(name));
    let one = alike.next().filter(|_| alike.next().is_none());
    given.iter().find(|(n, _)| n == name).or(one)
}

/// What a reply says of the formats of `styles` that none of `paragraphs` (a call's, all items')
/// names: a slip in a name, or one left over.
pub(crate) fn unused<'p>(
    styles: Option<&Styles>,
    paragraphs: impl Iterator<Item = &'p GivenParagraph>,
) -> Option<String> {
    let mut left: Vec<&String> = styles?.0.iter().map(|(name, _)| name).collect();
    for paragraph in paragraphs {
        let runs = paragraph.runs.iter().flatten().map(|run| &run.style);
        for style in runs.chain([&paragraph.style]).flatten() {
            if let NameOr::Name(name) = style {
                left.retain(|n| known(styles, name).is_none_or(|(used, _)| used != *n));
            }
        }
    }
    let names: Vec<&str> = left.into_iter().map(String::as_str).collect();
    (!names.is_empty()).then(|| format!("styles not used: {}", names.join(", ")))
}

/// The format `style` (at `at`) names or is; none for no style.
///
/// # Errors
/// `invalid_arguments` for a name the call does not give, with the names it does; for a colour
/// of the style that is none, at the style.
fn format_of(
    style: Option<&NameOr<Format>>,
    styles: Option<&Styles>,
    at: &str,
    warnings: &mut Vec<String>,
) -> Result<Format, ToolError> {
    let name = match style {
        None => return Ok(Format::default()),
        Some(NameOr::Given(format)) => return Ok((**format).clone()),
        Some(NameOr::Name(name)) if name.trim().is_empty() => return Ok(Format::default()),
        Some(NameOr::Name(name)) => name,
    };
    let Some((known, format)) = known(styles, name) else {
        let given = styles.map(|s| s.0.as_slice()).unwrap_or_default();
        let (message, way_out) = match WayOut::names(given.iter().map(|(n, _)| n.clone())) {
            Some(names) => (format!("no style {} in this call's styles", repr_str(name)), names),
            None => (
                format!(
                    "{} is no style of this call: it gives none, and they last for one call",
                    repr_str(name)
                ),
                WayOut::one(json!({"styles": {(name.as_str()): {"bold": true, "size": 13}}})),
            ),
        };
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at.to_owned()));
    };
    if known != name {
        let note = format!("style {} read as {}", repr_str(name), repr_str(known));
        if !warnings.contains(&note) {
            warnings.push(note);
        }
    }
    if let Some(Err(error)) = format.color.as_deref().map(deck_colour) {
        return Err(colour_refusal(error).at(format!("styles.{known}.color")));
    }
    Ok(format.clone())
}

/// `paragraphs` (an item's, at `field`) as they are written.
///
/// # Errors
/// [`format_of`]'s; a symbol's ([`symbol_run`]); a long text repeated; a paragraph whose `text` and `runs` say
/// different things.
pub(crate) fn resolved(
    paragraphs: &[GivenParagraph],
    styles: Option<&Styles>,
    office: &Arc<OfficeTables>,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<Vec<Paragraph>, ToolError> {
    let each = paragraphs.iter().enumerate();
    each.map(|(j, given)| {
        let at = format!("{field}.paragraphs[{j}]");
        let style = format_of(given.style.as_ref(), styles, &format!("{at}.style"), warnings)?;
        let base = over(&own(given), &style);
        let mut whole = base.clone();
        let mut runs = Vec::new();
        for (k, run) in given.runs.iter().flatten().enumerate() {
            let at = format!("{at}.runs[{k}]");
            let style = format_of(run.style.as_ref(), styles, &format!("{at}.style"), warnings)?;
            runs.push(written(run, &over(&style, &base), office, &at, warnings)?);
            whole = over(&whole, &style);
        }
        // (a line left blank has its format all the same)
        let text = given.text.as_deref().unwrap_or_default();
        if !text.is_empty() || runs.is_empty() {
            let one = GivenRun {
                text: Some(text.to_owned()),
                ..GivenRun::default()
            };
            text_beside_runs(text, &runs, &at, warnings)?;
            if runs.is_empty() {
                let one = written(&one, &base, office, &at, warnings)?;
                runs.extend(Some(one).filter(|run| *run != Run::default()));
            }
        }
        Ok(Paragraph {
            runs,
            align: whole.align,
            bullet: whole.bullet,
            level: whole.level,
            space_before: whole.space_before,
            space_after: whole.space_after,
            line_spacing: whole.line_spacing,
        })
    })
    .collect()
}

/// A paragraph's `text` beside its `runs`: the same words are said once, by the runs, whose
/// formats they have; other words are refused, since one of them would be lost.
fn text_beside_runs(text: &str, runs: &[Run], at: &str, warnings: &mut Vec<String>) -> Result<(), ToolError> {
    if runs.is_empty() {
        return Ok(());
    }
    let said: String = runs.iter().map(|r| r.text.as_str()).collect();
    if said == text {
        warnings.push(format!(
            "{at}: text and runs say the same; runs used -- give one of them"
        ));
        return Ok(());
    }
    Err(ToolError::refusal(
        Refusal::InvalidArguments,
        "a paragraph's text and runs say different things: give runs alone to format parts of it, or text alone",
        WayOut::names(["text", "runs"]).unwrap_or_else(|| WayOut::one(Value::from("text"))),
    )
    .at(format!("{at}.text")))
}

/// `run` (at `at`) as it is written, `under` what it does not say itself.
fn written(
    run: &GivenRun,
    under: &Format,
    office: &Arc<OfficeTables>,
    at: &str,
    warnings: &mut Vec<String>,
) -> Result<Run, ToolError> {
    let format = over(&own_run(run), under);
    let text = run.text.clone().unwrap_or_default();
    let mut out = Run {
        // (a style's symbol is for a run without words of its own)
        symbol: format.symbol.filter(|_| run.symbol.is_some() || text.is_empty()),
        text,
        bold: format.bold,
        italic: format.italic,
        underline: format.underline,
        size: format.size,
        font: format.font,
        color: format.color,
        hyperlink: format.hyperlink,
    };
    symbol_run(&mut out, office, at, warnings)?;
    if run.text.is_none() && out.text.is_empty() {
        warnings.push(format!("{at} has no text and no symbol: nothing written for it"));
    }
    if let Some(times) = run.repeat.and_then(|n| usize::try_from(n).ok()) {
        // (a symbol's characters counted out beside `repeat` are one symbol)
        let one = match out.symbol {
            Some(_) => out.text.chars().take(1).collect(),
            None => out.text,
        };
        let length = one.chars().count();
        if times > 1 && length > REPEATED {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("repeat is for a symbol or a text of at most {REPEATED} characters; this one has {length}"),
                WayOut::one(Value::from(1)),
            )
            .at(format!("{at}.repeat")));
        }
        out.text = one.repeat(times);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
