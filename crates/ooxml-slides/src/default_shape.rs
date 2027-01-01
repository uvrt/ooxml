//! Owns: a theme's default for new shapes (`a:objectDefaults`' `a:spDef`) written for a named look
//! that is the deck's default ([`with_default`]): beside it, in an extension of our own in the
//! theme's `a:extLst`, the one that was there before, what we wrote, and the look's words then. So a
//! look changed is written over the earlier one again, and taken away leaves that
//! ([`without_default`]), and a default a person set since ("Set as Default Shape" in PowerPoint) is
//! told from ours by what it says ([`Written::stands`]) and stays.
//!
//! The name of the look is kept with the looks ([`crate::looks`]), for the whole deck; this is one
//! theme's. PowerPoint for Windows keeps both as they are when it saves, a picture that only the
//! definition before ours fills a shape with too (`ooxml-oracle/powerpoint/observations/windows/default-shape.json`).
//!
//! Must not: say what a look comes to in a definition (the tools do), or give it to a shape
//! ([`crate::new_look`]).

use crate::copies::without_extensions;
use crate::default_text::{Made, DEFAULTS, THEME};
use crate::ids::extensions;
use crate::looks::{ours, KeptLook, LOOKS_URI, PREFIX};
use crate::new_look::copied;
use crate::new_parts::a;
use crate::touched::canonical;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;

/// The extension's `uri`.
pub const DEFAULT_SHAPE_URI: &str = "urn:uvrt:pptx-agent:default-shape:v1";
/// What it holds, and in that the definition we wrote and the one before.
const DEFAULT: &str = "default";
const WROTE: &str = "wrote";
const BEFORE: &str = "before";

/// What a theme keeps of the default we wrote in it.
#[derive(Debug, Clone)]
pub struct Written {
    /// The look's words then.
    pub words: String,
    /// The definition (`a:spDef`) before ours; `None` where there was none.
    pub before: Option<Element>,
    /// Whether the theme's definition is still ours.
    pub stands: bool,
}

/// What `theme` (an `a:theme`) keeps of a default written here; `None` where none was.
#[must_use]
pub fn written(theme: &Element) -> Option<Written> {
    let kept = extensions(theme, DEFAULT_SHAPE_URI)
        .flat_map(Element::child_elements)
        .find(|held| held.name().is(Some(LOOKS_URI), DEFAULT))?;
    let held = |name: &str| child(child(kept, name)?, Made::Shape.tag());
    let says = |definition: Option<&Element>| definition.map(said);
    Some(Written {
        words: attr(kept, "is").unwrap_or_default().to_owned(),
        before: held(BEFORE).cloned(),
        stands: says(held(WROTE)) == says(definition(theme)),
    })
}

/// The definition `theme` has for new shapes.
#[must_use]
pub fn definition(theme: &Element) -> Option<&Element> {
    child(child(theme, "objectDefaults")?, Made::Shape.tag())
}

/// Whether new shapes in `theme` have `default`, the look that is the deck's default: it is written
/// there, as the look is now, and nobody set another since.
#[must_use]
pub fn in_force(theme: &Element, default: &KeptLook) -> Option<Written> {
    written(theme).filter(|written| written.stands && written.words == default.words)
}

/// `theme` with the definition `new` of a look that says `words`; `before` the one kept for
/// [`without_default`].
#[must_use]
pub fn with_default(theme: &Element, new: &Element, words: &str, before: Option<&Element>) -> Element {
    let mut root = Owned::open(&with_definition(theme, Some(new)));
    let held = |name: &str, definition: &Element| ours(name).with(Owned::open(definition));
    let mut kept = ours(DEFAULT)
        .declaring(PREFIX, LOOKS_URI)
        .with_attr("is", words)
        .with(held(WROTE, new));
    if let Some(before) = before {
        kept.push(held(BEFORE, before));
    }
    root.child_or_insert("extLst", None, || a("extLst"))
        .push(a("ext").with_attr("uri", DEFAULT_SHAPE_URI).with(kept));
    root.close()
}

/// `theme` without what [`with_default`] wrote: the definition before it again, unless another was
/// set since, which stays.
#[must_use]
pub fn without_default(theme: &Element) -> Element {
    match written(theme) {
        Some(written) if written.stands => with_definition(theme, written.before.as_ref()),
        _ => as_its_own(theme),
    }
}

/// `theme` with its definition as it stands, and nothing of ours beside it: that of another deck's
/// look, which came with its theme, is this theme's own here.
#[must_use]
pub fn as_its_own(theme: &Element) -> Element {
    without_extensions(theme, &[DEFAULT_SHAPE_URI])
}

/// `theme` with `definition` for new shapes, or none, and nothing of ours beside it.
fn with_definition(theme: &Element, definition: Option<&Element>) -> Element {
    let mut root = Owned::open(&as_its_own(theme));
    let like = root.name().clone();
    if definition.is_none() && root.place("objectDefaults").is_none() {
        return root.close();
    }
    let defaults = root.sub(&like, "objectDefaults", Some(THEME));
    if let Some(at) = defaults.place(Made::Shape.tag()) {
        defaults.remove(at);
    }
    if let Some(definition) = definition {
        defaults.insert_ordered(Some(DEFAULTS), Owned::open(definition));
    }
    root.close()
}

/// What `definition` says, to compare: whatever its prefixes and the order of its attributes, and
/// without what PowerPoint notes of the text when it saves.
fn said(definition: &Element) -> String {
    let mut definition = copied(definition);
    let run = definition
        .child("lstStyle")
        .and_then(|styles| styles.child("defPPr"))
        .and_then(|paragraph| paragraph.child("defRPr"));
    if let Some(run) = run {
        ["smtClean", "dirty"].iter().for_each(|name| run.remove_attr(name));
    }
    canonical(&definition.close())
}

#[cfg(test)]
mod tests;
