//! Owns: a look as a theme's default for new shapes: what it comes to in an `a:spDef` over the
//! template's ([`definition`]), and which look a new shape gets that is given none ([`by_default`]).
//!
//! What PowerPoint gives a shape from a definition is measured (`ooxml_slides::new_look`): its fill,
//! line, shadow and its text's format; a corner it has no place for.
//!
//! Must not: keep a default (`ooxml_slides::default_shape`), or choose where one is written.

use super::wear::{fill, outline, run_says, shadow, DeckLook};
use super::words::LookWords;
use crate::edit::Working;
use crate::shapes::look::{effects_of, written as looked, Look, Style};
use crate::shapes::outlined;
use ooxml_schema::orders::local::PARAGRAPH_PROPERTIES;
use ooxml_slides::default_shape::{definition as defined, in_force, with_default, without_default, written};
use ooxml_slides::default_text::Made;
use ooxml_slides::looks::{default_look, home, KeptLook};
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;

const WHERE: &str = "tools-slides:defined";

/// The look that new shapes drawn with `theme` (its part) get where they are given none; `None` where
/// the deck has no such default, or the theme another: it came with a slide, or a person set one since.
///
/// # Errors
/// A theme that cannot be read.
pub(crate) fn by_default(working: &mut Working, theme: Option<&str>) -> Result<Option<KeptLook>, ToolError> {
    let Some(theme) = theme else { return Ok(None) };
    let tree = working.tree(theme)?;
    if written(tree.root()).is_none() {
        return Ok(None);
    }
    let home = home(working.deck()).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let Some(home) = home else { return Ok(None) };
    let look = default_look(working.tree(&home)?.root());
    Ok(look.filter(|look| in_force(tree.root(), look).is_some()))
}

/// [`by_default`] as a look to give, for a shape of the kind `made`: a text box and a line have
/// defaults of their own, and none of ours.
///
/// # Errors
/// As [`by_default`].
pub(crate) fn default_for(
    working: &mut Working,
    theme: Option<&str>,
    made: Made,
) -> Result<Option<DeckLook>, ToolError> {
    if made != Made::Shape {
        return Ok(None);
    }
    // (one a later version wrote is not read here: the theme's definition does what it can)
    Ok(by_default(working, theme)?.and_then(|look| DeckLook::by_default(&look)))
}

/// `theme` (an `a:theme`) with the look `words`, kept as `said`, written over the template's default for new shapes, kept
/// beside it; over what a person set since, where that is another.
///
/// # Errors
/// As [`definition`].
pub(crate) fn defining(theme: &Element, words: &LookWords, said: &str) -> Result<Element, ToolError> {
    let theme = without_default(theme);
    let before = defined(&theme);
    let new = definition(&theme, words, before)?;
    Ok(with_default(&theme, &new, said, before))
}

/// `theme` with `change` made in the template's default, under ours where one is written.
///
/// # Errors
/// As [`definition`].
pub(crate) fn beneath(theme: &Element, change: impl FnOnce(&Element) -> Element) -> Result<Element, ToolError> {
    let words = written(theme).filter(|written| written.stands);
    match words.and_then(|written| Some((LookWords::kept(&written.words)?, written.words))) {
        Some((words, said)) => defining(&change(&without_default(theme)), &words, &said),
        None => Ok(change(theme)),
    }
}

/// The definition of a new shape in the look `words`, in `theme`, over the one `before` (none:
/// PowerPoint's own).
///
/// # Errors
/// A shadow over effects that are an `a:effectDag`.
fn definition(theme: &Element, words: &LookWords, before: Option<&Element>) -> Result<Element, ToolError> {
    let under = before.cloned().unwrap_or_else(|| Made::Shape.plain());
    let a = under.name().clone();
    let mut new = Owned::open(&under);
    let style = Style::stated_by(&under, theme);
    let look = Look {
        fill: words.fill.as_ref().map(fill),
        effects: effects_of(words.shadow.as_ref().map(shadow).as_ref(), None)?,
    };
    let properties = new.child_or_put("spPr", || Owned::like(&a, "spPr"), |_| 0);
    looked(properties, &a, &look, style.as_ref())?;
    if let Some(line) = &words.line {
        outlined(properties, &a, &outline(line));
    }
    if let Some(text) = &words.text {
        let after = |new: &Owned| new.place("bodyPr").map_or(1, |at| at + 1);
        let styles = new.child_or_put("lstStyle", || Owned::like(&a, "lstStyle"), after);
        let paragraph = styles.child_or_put("defPPr", || Owned::like(&a, "defPPr"), |_| 0);
        run_says(paragraph.sub(&a, "defRPr", Some(PARAGRAPH_PROPERTIES)), &a, text);
    }
    Ok(new.close())
}
