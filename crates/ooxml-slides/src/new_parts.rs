//! Owns: the parts a deck edit adds to a deck, written as pptx-agent 0.1 writes them -- the
//! one home for new deck parts: a slide's notes page and the notes master it needs
//! ([`notes`]); the pieces they share (the prefixes a new part's root declares, an empty
//! shape tree, the language new text takes: [`default_language`]); each new part declared
//! and related through `ooxml_opc::write`.
//!
//! Must not: decide that a deck needs a part (the tool does), or stamp, measure or commit.

pub mod layout;
pub mod notes;
pub mod slide;

use crate::SlidesError;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child};

/// DrawingML's namespace.
pub(crate) const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// The relationships namespace of attributes (`r:id`).
pub(crate) const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// PresentationML's namespace.
pub(crate) const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// The language new text takes where neither the deck nor the session states one (0.1's
/// `FALLBACK_LANGUAGE`).
pub const FALLBACK_LANGUAGE: &str = "en-US";
/// The start of every Office content type.
pub(crate) const CT: &str = "application/vnd.openxmlformats-officedocument.";
/// The start of every relationship type.
pub(crate) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

/// The deck's default text language (`p:defaultTextStyle`'s `a:defPPr`, else its first
/// level), else `fallback` (the session's locale), else [`FALLBACK_LANGUAGE`] (0.1's
/// `default_language`).
#[must_use]
pub fn default_language(package: &Package, presentation: &str, fallback: Option<&str>) -> String {
    let fallback = fallback.filter(|f| !f.is_empty()).unwrap_or(FALLBACK_LANGUAGE);
    let Ok(Some(tree)) = package.tree(presentation) else {
        return fallback.to_owned();
    };
    let Some(style) = child(tree.root(), "defaultTextStyle") else {
        return fallback.to_owned();
    };
    ["defPPr", "lvl1pPr"]
        .iter()
        .filter_map(|level| child(style, level))
        .filter_map(|level| child(level, "defRPr"))
        .find_map(|run| attr(run, "lang").filter(|l| !l.is_empty()))
        .unwrap_or(fallback)
        .to_owned()
}

/// `p:<local>` declaring the `a`, `r` and `p` prefixes, in that order (0.1's `blank._root`).
pub(crate) fn root(local: &str) -> Owned {
    Owned::named(Some("p"), local, Some(P))
        .declaring("a", A)
        .declaring("r", R)
        .declaring("p", P)
}

/// `p:<local>`.
#[must_use]
pub fn p(local: &str) -> Owned {
    Owned::named(Some("p"), local, Some(P))
}

/// `a:<local>`.
#[must_use]
pub fn a(local: &str) -> Owned {
    Owned::named(Some("a"), local, Some(A))
}

/// An empty shape tree (0.1's `blank._shape_tree`).
pub(crate) fn shape_tree() -> Owned {
    let xfrm = a("xfrm")
        .with(a("off").with_attr("x", "0").with_attr("y", "0"))
        .with(a("ext").with_attr("cx", "0").with_attr("cy", "0"))
        .with(a("chOff").with_attr("x", "0").with_attr("y", "0"))
        .with(a("chExt").with_attr("cx", "0").with_attr("cy", "0"));
    p("spTree")
        .with(
            p("nvGrpSpPr")
                .with(p("cNvPr").with_attr("id", "1").with_attr("name", ""))
                .with(p("cNvGrpSpPr"))
                .with(p("nvPr")),
        )
        .with(p("grpSpPr").with(xfrm))
}

/// The error of a part a deck edit cannot write.
pub(crate) fn unwritable(message: impl Into<String>) -> SlidesError {
    SlidesError::Unwritable(message.into())
}
