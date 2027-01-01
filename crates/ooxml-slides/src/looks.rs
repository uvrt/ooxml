//! Owns: where a deck keeps its named looks for shapes ([`looks_in`], [`with_looks`]): an extension
//! of our own in the `a:extLst` of a theme (`a:theme`), each look its name and its words; one place,
//! the first master's theme ([`home`]), so that a deck made from the template has them. (A slide
//! pasted with its source's formatting brings its deck's theme, and the looks in it, as another
//! master's: not this deck's.) A deck without looks has no such extension.
//!
//! Also which look a shape has ([`Worn`]).
//!
//! PowerPoint keeps it when it saves (measured), but declares an empty default namespace on it: read
//! by namespace, never compared as text. What a later version says beyond this is passed over.
//!
//! Must not: read a look's words (the tools do), or give a shape a look.

use crate::copies::without_extensions;
use crate::ids::extensions;
use crate::new_parts::a;
use crate::{Deck, SlidesError};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use ooxml_xml::Element;

/// The extension's `uri`, and the namespace of what it holds.
pub const LOOKS_URI: &str = "urn:uvrt:pptx-agent:looks:v1";
/// The prefix it is written with.
const PREFIX: &str = "uvl";
/// What it holds, and each look in that.
const LOOKS: &str = "looks";
const LOOK: &str = "look";

/// A look as a deck keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptLook {
    /// Its name.
    pub name: String,
    /// What it is, in the tools' words.
    pub words: String,
}

fn ours(name: &str) -> Owned {
    Owned::named(Some(PREFIX), name, Some(LOOKS_URI))
}

/// What `extension` holds that is ours and named `name`.
fn held<'e>(extension: &'e Element, name: &str) -> Option<&'e Element> {
    let mut held = extension.child_elements().map(|e| &**e);
    held.find(|e| e.name().is(Some(LOOKS_URI), name))
}

/// The part that keeps `deck`'s looks: its first master's theme.
///
/// # Errors
/// A presentation or master that cannot be read.
pub fn home(deck: &Deck) -> Result<Option<String>, SlidesError> {
    let first = deck.masters()?.into_iter().next();
    Ok(first.and_then(|master| deck.theme_of(&master.part).map(str::to_owned)))
}

/// The looks `deck` keeps.
///
/// # Errors
/// As [`home`]; the theme's.
pub fn kept(deck: &Deck) -> Result<Vec<KeptLook>, SlidesError> {
    kept_in(deck, home(deck)?.as_deref())
}

/// The looks `deck` keeps, `first` its first master, which the caller has at hand.
///
/// # Errors
/// The theme's.
pub fn kept_under(deck: &Deck, first: Option<&str>) -> Result<Vec<KeptLook>, SlidesError> {
    kept_in(deck, first.and_then(|master| deck.theme_of(master)))
}

fn kept_in(deck: &Deck, theme: Option<&str>) -> Result<Vec<KeptLook>, SlidesError> {
    let Some(theme) = theme else {
        return Ok(Vec::new());
    };
    let tree = deck.package().tree(theme)?;
    Ok(tree.map(|tree| looks_in(tree.root())).unwrap_or_default())
}

/// The looks `theme` (an `a:theme`) keeps, in the order they were made; of two of one name the
/// first.
#[must_use]
pub fn looks_in(theme: &Element) -> Vec<KeptLook> {
    let mut found: Vec<KeptLook> = Vec::new();
    let lists = extensions(theme, LOOKS_URI).filter_map(|extension| held(extension, LOOKS));
    for look in lists.flat_map(|list| list.child_elements()) {
        if !look.name().is(Some(LOOKS_URI), LOOK) {
            continue;
        }
        let (Some(name), Some(words)) = (attr(look, "name"), attr(look, "is")) else {
            continue;
        };
        if !name.is_empty() && !found.iter().any(|kept| kept.name == name) {
            found.push(KeptLook {
                name: name.to_owned(),
                words: words.to_owned(),
            });
        }
    }
    found
}

/// `theme` (an `a:theme`) keeping `looks` and no other; none: without the extension.
#[must_use]
pub fn with_looks(theme: &Element, looks: &[KeptLook]) -> Element {
    let without = without_extensions(theme, &[LOOKS_URI]);
    if looks.is_empty() {
        return without;
    }
    let list = looks
        .iter()
        .fold(ours(LOOKS).declaring(PREFIX, LOOKS_URI), |list, look| {
            list.with(ours(LOOK).with_attr("name", &look.name).with_attr("is", &look.words))
        });
    let mut root = Owned::open(&without);
    // (`a:extLst` is the last a theme has)
    root.child_or_insert("extLst", None, || a("extLst"))
        .push(a("ext").with_attr("uri", LOOKS_URI).with(list));
    root.close()
}

mod worn;

pub use worn::{may_have_worn, with_worn, Worn};

#[cfg(test)]
mod tests;
