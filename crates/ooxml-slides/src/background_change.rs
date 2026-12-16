//! Owns: a slide's, layout's or master's background (`p:cSld/p:bg`) set as PowerPoint's
//! Format Background sets it (measured, observation slide-background-powerpoint-2026-12-15,
//! `crates/ooxml-oracle/powerpoint/observations/slide-background-powerpoint.json`):
//!
//! - a fill is written as `p:bg/p:bgPr` holding the fill and an empty `a:effectLst`, the whole
//!   `p:bg` replaced (a `p:bgRef`, a gradient or a picture that was there goes);
//! - "follow" (Reset Background, follow master) takes a slide's or layout's `p:bg` away;
//! - a master always has a background: "no fill" on a master is written as a solid `bg1`
//!   (PowerPoint does not write `a:noFill` there), and "follow" as the theme's first
//!   background fill in `bg1` (`p:bgRef idx="1001"`), what a new deck's master has;
//! - Apply to All's "no fill" is the one `a:noFill` a master takes: it is written on every master
//!   as stated ([`NewBackground::NoFillAsStated`]; observation
//!   slide-background-apply-all-powerpoint-2026-12-15).
//!
//! Must not: parse a colour (the tool does) or release the relationships a picture fill that
//! went referred to (the edit settles them).

use crate::new_parts::{a, p};
use ooxml_colour::spec::{parse, DECK_SCHEMES};
use ooxml_drawingml::shape_props::{set_fill_in, Fill};
use ooxml_schema::orders::local::SHAPE_PROPERTIES;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;

/// What a background is set to.
#[derive(Debug, Clone, PartialEq)]
pub enum NewBackground {
    /// A fill of its own: `none` ([`Fill::None`]), a colour or a gradient.
    Fill(Fill),
    /// None of its own: the slide follows its layout, the layout its master (a master: its
    /// theme's first background fill).
    Follow,
    /// `a:noFill` as stated, a master's too: what Format Background's Apply to All writes on
    /// every master from a slide with no fill.
    NoFillAsStated,
}

/// What [`with_background`] wrote, where it differs from what was asked (a master's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// As asked.
    AsAsked,
    /// A master's "no fill", written as a solid `bg1`.
    MasterNoneAsBg1,
    /// A master's "follow", written as the theme's background fill in `bg1`.
    MasterFollowAsTheme,
}

/// `root` (a slide's `p:sld`, a layout's `p:sldLayout` or a master's `p:sldMaster`) with its
/// background set to `new` (a master's where `master`), and what was written; `None` where
/// that is what it has already, or it has no `p:cSld`.
#[must_use]
pub fn with_background(root: &Element, new: &NewBackground, master: bool) -> Option<(Element, Written)> {
    let (background, written) = match (new, master) {
        (NewBackground::Fill(Fill::None), true) => (
            Some(stated(&Fill::Solid(parse("bg1", DECK_SCHEMES).ok()?))),
            Written::MasterNoneAsBg1,
        ),
        (NewBackground::Fill(Fill::Inherit) | NewBackground::Follow, true) => {
            (Some(theme_default()), Written::MasterFollowAsTheme)
        }
        (NewBackground::Fill(Fill::Inherit) | NewBackground::Follow, false) => (None, Written::AsAsked),
        (NewBackground::Fill(fill), _) => (Some(stated(fill)), Written::AsAsked),
        (NewBackground::NoFillAsStated, _) => (Some(stated(&Fill::None)), Written::AsAsked),
    };
    let mut owned = Owned::open(root);
    let common = owned.child("cSld")?;
    let at = common.place("bg");
    match (at, background) {
        (None, None) => return None,
        (Some(at), None) => {
            common.remove_with_space(at);
        }
        (Some(at), Some(new)) => {
            if common.read(at).is_some_and(|old| *old == new.clone().close()) {
                return None;
            }
            common.remove(at);
            common.insert(at, new);
        }
        (None, Some(new)) => {
            let at = common.first_after_text();
            common.insert(at, new);
        }
    }
    Some((owned.close(), written))
}

/// The background `root` states (its `p:cSld/p:bg`), where it states one.
#[must_use]
pub fn background_of(root: &Element) -> Option<&Element> {
    child(root, "cSld")
        .and_then(|c| child(c, "bg"))
        .filter(|bg| local(bg) == "bg")
}

/// `p:bg` with `p:bgPr` holding `fill` and an empty `a:effectLst`, as PowerPoint writes it.
fn stated(fill: &Fill) -> Owned {
    let mut properties = p("bgPr").with(a("effectLst"));
    let like = a("x").name().clone();
    set_fill_in(&mut properties, &like, fill, SHAPE_PROPERTIES);
    p("bg").with(properties)
}

/// A new deck's master background: the theme's first background fill in `bg1`.
fn theme_default() -> Owned {
    p("bg").with(
        p("bgRef")
            .with_attr("idx", "1001")
            .with(a("schemeClr").with_attr("val", "bg1")),
    )
}

#[cfg(test)]
mod tests;
