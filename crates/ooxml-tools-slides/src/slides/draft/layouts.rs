//! Owns: the layout a drafted slide is put on, as pptx-agent 0.1.27's `outline/draft.py`
//! finds it ([`layout_for`]): a layout the outline names, else the deck's own layout for the
//! role the content rules choose -- by `type` (so a localised template works), then by
//! PowerPoint's English name, then by the placeholders it has, then a role's fallback.
//!
//! Must not: change a part.

use super::outline::{choose_role, split_two_lists, SlideDraft};
use ooxml_base::pystr::casefold;
use ooxml_slides::{Deck, SlidesError, Template};
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;

/// Layout types that stand in for a role a template does not have (0.1's `_SIMILAR`).
fn similar(role: &str) -> &'static [&'static str] {
    match role {
        "title" => &["title"],
        "secHead" => &["secHead"],
        "obj" => &["obj", "tx"],
        "twoObj" => &["twoObj", "twoColTx"],
        "titleOnly" => &["titleOnly"],
        _ => &["blank"],
    }
}

/// PowerPoint's English name of a role's layout (0.1's `ROLES`).
fn english(role: &str) -> &'static str {
    match role {
        "title" => "Title Slide",
        "secHead" => "Section Header",
        "obj" => "Title and Content",
        "twoObj" => "Two Content",
        "titleOnly" => "Title Only",
        _ => "Blank",
    }
}

/// Placeholder types the outline's text goes into (0.1's `_TEXT_TYPES`).
pub(crate) fn text_type(kind: Option<&str>) -> bool {
    matches!(kind, None | Some("obj" | "body" | "subTitle"))
}

/// A title placeholder's type (0.1's `TITLE_TYPES`).
pub(crate) fn title_type(kind: Option<&str>) -> bool {
    matches!(kind, Some("title" | "ctrTitle"))
}

/// The first `p:ph` inside `shape`, in document order (0.1's `.//p:ph`).
pub(crate) fn placeholder_of(shape: &Element) -> Option<&Element> {
    elements(shape).find_map(|e| if local(e) == "ph" { Some(e) } else { placeholder_of(e) })
}

/// The layouts in the order roles are looked up: the first master's, then the others'.
fn candidates(layouts: &[Template]) -> Vec<&Template> {
    let first = layouts.first().and_then(|l| l.master.clone());
    let (mut own, others): (Vec<&Template>, Vec<&Template>) = layouts.iter().partition(|l| l.master == first);
    own.extend(others);
    own
}

/// A layout's (has a title, how many text placeholders, has other placeholders), its date,
/// footer, number and header left out (0.1's `_shape_of`).
fn shape_of(deck: &Deck, layout: &Template) -> Result<(bool, usize, bool), SlidesError> {
    let Some(tree) = deck.package().tree(&layout.part)? else {
        return Ok((false, 0, false));
    };
    let kinds: Vec<Option<String>> = child(tree.root(), "cSld")
        .and_then(|c| child(c, "spTree"))
        .into_iter()
        .flat_map(elements)
        .filter_map(placeholder_of)
        .map(|ph| attr(ph, "type").map(str::to_owned))
        .filter(|kind| !matches!(kind.as_deref(), Some("dt" | "ftr" | "sldNum" | "hdr")))
        .collect();
    let title = kinds.iter().any(|k| title_type(k.as_deref()));
    let text = kinds.iter().filter(|k| text_type(k.as_deref())).count();
    let other = kinds
        .iter()
        .any(|k| !text_type(k.as_deref()) && !title_type(k.as_deref()));
    Ok((title, text, other))
}

/// The deck's layout for `role` (0.1's `find_layout`); `None` where it has none.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn find_layout(deck: &Deck, layouts: &[Template], role: &str) -> Result<Option<Template>, SlidesError> {
    let candidates = candidates(layouts);
    for kind in similar(role) {
        for layout in &candidates {
            let tree = deck.package().tree(&layout.part)?;
            if tree.as_ref().and_then(|t| attr(t.root(), "type")) == Some(*kind) {
                return Ok(Some((*layout).clone()));
            }
        }
    }
    let name = casefold(english(role));
    if let Some(found) = candidates.iter().find(|l| casefold(&l.name) == name) {
        return Ok(Some((*found).clone()));
    }
    let wanted = match role {
        "title" | "secHead" | "obj" => (true, 1),
        "twoObj" => (true, 2),
        "titleOnly" => (true, 0),
        _ => (false, 0),
    };
    for layout in &candidates {
        let (title, text, other) = shape_of(deck, layout)?;
        if (title, text) == wanted && !other {
            return Ok(Some((*layout).clone()));
        }
    }
    let fallback = match role {
        "title" => "secHead",
        "secHead" | "blank" => "titleOnly",
        "twoObj" | "titleOnly" => "obj",
        _ => return Ok(candidates.first().map(|l| (*l).clone())),
    };
    find_layout(deck, layouts, fallback)
}

/// A layout's name as an outline comment writes it (0.1's `comment_text`).
fn comment_text(name: &str) -> String {
    name.replace("--", "- -").replace('>', "&gt;")
}

/// The layout `slide` goes on, at `first` the deck's first slide (0.1's `_resolve_layout`,
/// with no layout map): the layout its outline names, else the content rules' (its two
/// lists made two columns first).
///
/// # Errors
/// As [`find_layout`].
pub(crate) fn layout_for(
    deck: &Deck,
    layouts: &[Template],
    slide: &mut SlideDraft,
    first: bool,
) -> Result<Option<Template>, SlidesError> {
    if let Some(name) = slide.layout.as_deref() {
        if let Some(found) = layouts.iter().find(|l| comment_text(&l.name) == name || l.name == name) {
            return Ok(Some(found.clone()));
        }
    }
    split_two_lists(slide);
    find_layout(deck, layouts, choose_role(slide, first))
}
