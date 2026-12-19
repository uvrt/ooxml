//! Owns: the one rule every Word reader reads markup compatibility by (ECMA-376 Part 3,
//! §10.2; phase 3 identity design §3): of an `mc:AlternateContent`, the first `mc:Choice`
//! the readers understand -- every namespace its `Requires` names is one they read
//! ([`UNDERSTOOD`]) -- else its `mc:Fallback` ([`chosen`]). The block index keys blocks
//! from the branch the layout draws and from no other ([`unchosen`]), so a text box's
//! paragraphs, which Word writes in the Choice and again in a VML Fallback (often with the
//! same paraIds), are keyed once. The rule reads any tree ([`Markup`]): the readers'
//! elements, and the editor's working tree (`ooxml-word-edit`'s sink), by one implementation
//! ([`chosen_in`], [`unchosen_in`]).
//!
//! Must not: read a branch's content, or decide what a reader draws of it.

use crate::xmlread::Ns;
use ooxml_xml::{Element, QName};
use std::sync::Arc;

/// Markup compatibility.
pub const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// The namespaces a `Requires` may name for the Word readers to read its Choice: those the
/// readers read (WordprocessingML, transitional and strict; Word 2010's and 2012's
/// additions; Word 2010's drawing ids, shapes and groups -- the text boxes and groups Word
/// writes in a Choice with their VML in the Fallback). A Choice needing another (a chartex
/// chart `cx`, ink `aink`, a 3D model `am3d`, a canvas `wpc`...) is one Word may draw and
/// these readers cannot: its Fallback is read (SUPPORTED.md, known limits). On the corpus
/// every Choice in a story part requires `wps` or `wpg` (2026-11-27: 152 and 82, in 1,415
/// documents).
pub const UNDERSTOOD: &[Ns] = &[
    Ns::W,
    Ns::W14,
    Ns::only(crate::parts::W15),
    Ns::only(crate::ids::WP14),
    Ns::WPS,
    Ns::WPG,
];

/// A tree the rule reads `mc:` markup in, one node at a time: the readers' elements
/// (`&Element`), or another tree (the editor's working tree, `ooxml-word-edit`'s `Work`).
/// Every reader of either reads a branch by [`chosen_in`].
pub trait Markup<'t>: Copy {
    /// The node's name; `None` for a node that is not an element.
    fn name(self) -> Option<&'t QName>;
    /// Its child nodes, in order.
    fn child_nodes(self) -> impl Iterator<Item = Self> + 't;
    /// Its attribute named `local` in no namespace.
    fn attribute(self, local: &str) -> Option<&'t str>;
    /// The namespace it declares for `prefix`.
    fn declared(self, prefix: &str) -> Option<&'t str>;
    /// Its attributes' names.
    fn attribute_names(self) -> impl Iterator<Item = &'t QName> + 't;
}

impl<'t> Markup<'t> for &'t Element {
    fn name(self) -> Option<&'t QName> {
        Some(Element::name(self))
    }

    fn child_nodes(self) -> impl Iterator<Item = Self> + 't {
        self.child_elements().map(|e| &**e)
    }

    fn attribute(self, local: &str) -> Option<&'t str> {
        Element::attribute(self, None, local)
    }

    fn declared(self, prefix: &str) -> Option<&'t str> {
        self.namespaces()
            .iter()
            .find(|d| d.prefix.as_deref() == Some(prefix))
            .map(|d| &*d.uri)
    }

    fn attribute_names(self) -> impl Iterator<Item = &'t QName> + 't {
        self.attributes().iter().map(|a| &*a.name)
    }
}

/// Whether `node` is the element `mc:{local}`.
fn is_mc<'t, N: Markup<'t>>(node: N, local: &str) -> bool {
    node.name().is_some_and(|n| n.is(Some(MC), local))
}

/// Whether `element` is an `mc:AlternateContent`.
#[must_use]
pub fn is_alternate(element: &Element) -> bool {
    is_mc(element, "AlternateContent")
}

/// The branch of the `mc:AlternateContent` `alternate` the Word readers read: its first
/// Choice they understand, else its Fallback; `None` where it has neither.
#[must_use]
pub fn chosen(alternate: &Element) -> Option<&Arc<Element>> {
    alternate.children().get(chosen_at(alternate)?)?.as_element()
}

/// The place of [`chosen`] among `alternate`'s child nodes (every node counted): the
/// branch is told by its place, as two equal branches may be one node of the parsed tree.
#[must_use]
pub fn chosen_at(alternate: &Element) -> Option<usize> {
    let nth = chosen_place_in(alternate)?;
    alternate
        .children()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_element().is_some())
        .nth(nth)
        .map(|(k, _)| k)
}

/// [`chosen`] in any tree: of the `mc:AlternateContent` `alternate`, its first Choice the
/// readers understand ([`UNDERSTOOD`]), else its first Fallback.
pub fn chosen_in<'t, N: Markup<'t>>(alternate: N) -> Option<N> {
    alternate.child_nodes().nth(chosen_place_in(alternate)?)
}

/// The place of [`chosen_in`] among `alternate`'s [`Markup::child_nodes`].
fn chosen_place_in<'t, N: Markup<'t>>(alternate: N) -> Option<usize> {
    let mut fallback = None;
    for (k, branch) in alternate.child_nodes().enumerate() {
        if is_mc(branch, "Choice") && understood_here(alternate, branch) {
            return Some(k);
        }
        if fallback.is_none() && is_mc(branch, "Fallback") {
            fallback = Some(k);
        }
    }
    fallback
}

/// The `Requires` of `alternate`'s first Choice where the readers read its Fallback (no
/// Choice they understand): what an edit inside that Fallback is refused naming, since Word
/// draws the Choice. `None` where they read a Choice, or there is none.
#[must_use]
pub fn not_understood(alternate: &Element) -> Option<&str> {
    chosen(alternate).filter(|b| b.name().local() == "Fallback")?;
    alternate
        .child_elements()
        .find(|b| b.name().is(Some(MC), "Choice"))
        .map(|choice| choice.attribute(None, "Requires").unwrap_or(""))
}

/// Whether `parent`'s child node `k` (every node counted) is a branch of an
/// `mc:AlternateContent` the Word readers do not read (what a walk over a story's elements
/// leaves out). By place: two equal branches may be one node of the parsed tree.
#[must_use]
pub fn unchosen(parent: &Element, k: usize) -> bool {
    is_mc(parent, "AlternateContent")
        && parent
            .children()
            .get(k)
            .and_then(ooxml_xml::Node::as_element)
            .is_some_and(|child| child.name().namespace() == Some(MC))
        && chosen_at(parent) != Some(k)
}

/// [`unchosen`] in any tree: of `parent`'s [`Markup::child_nodes`], the one at `k`.
pub fn unchosen_in<'t, N: Markup<'t>>(parent: N, k: usize) -> bool {
    is_mc(parent, "AlternateContent")
        && parent
            .child_nodes()
            .nth(k)
            .and_then(Markup::name)
            .is_some_and(|n| n.namespace() == Some(MC))
        && chosen_place_in(parent) != Some(k)
}

/// Whether a Choice whose `Requires` is `requires` is one the readers understand: it names
/// at least one prefix, and each names (through `namespace_of`, the namespace a prefix has
/// in the Choice) one of [`UNDERSTOOD`].
fn understood<'t>(requires: Option<&str>, namespace_of: impl Fn(&str) -> Option<&'t str>) -> bool {
    let Some(requires) = requires else {
        return false;
    };
    let mut prefixes = requires.split_whitespace().peekable();
    prefixes.peek().is_some()
        && prefixes
            .all(|prefix| namespace_of(prefix).is_some_and(|uri| UNDERSTOOD.iter().any(|ns| ns.holds(Some(uri)))))
}

/// Whether every namespace the Choice `choice` of `alternate` requires is one the readers
/// read ([`understood`]).
fn understood_here<'t, N: Markup<'t>>(alternate: N, choice: N) -> bool {
    understood(choice.attribute("Requires"), |prefix| {
        namespace_of(prefix, alternate, choice)
    })
}

/// The namespace `prefix` names in `choice`: as the Choice or its AlternateContent declares
/// it, else as the Choice's content uses it (Word declares every prefix once, on the part's
/// root, and a Choice uses the prefixes it requires). `None`: not found, so not understood.
fn namespace_of<'t, N: Markup<'t>>(prefix: &str, alternate: N, choice: N) -> Option<&'t str> {
    choice
        .declared(prefix)
        .or_else(|| alternate.declared(prefix))
        .or_else(|| used(prefix, choice))
}

/// The namespace an element or attribute below `node` names with `prefix`.
fn used<'t, N: Markup<'t>>(prefix: &str, node: N) -> Option<&'t str> {
    for child in node.child_nodes() {
        let Some(name) = child.name() else { continue };
        if name.prefix() == Some(prefix) {
            return name.namespace();
        }
        if let Some(found) = child
            .attribute_names()
            .find(|a| a.prefix() == Some(prefix))
            .and_then(QName::namespace)
        {
            return Some(found);
        }
        if let Some(found) = used(prefix, child) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{chosen, unchosen};
    use ooxml_xml::Limits;

    const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex""#;

    fn alternate(content: &str) -> ooxml_xml::Tree {
        let xml = format!(r#"<mc:AlternateContent {NS}>{content}</mc:AlternateContent>"#);
        ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap()
    }

    fn chosen_local(content: &str) -> Option<String> {
        let tree = alternate(content);
        chosen(tree.root()).map(|b| format!("{}:{}", b.name().local(), b.child_elements().count()))
    }

    #[test]
    fn an_understood_choice_is_read() {
        let got = chosen_local(
            r#"<mc:Choice Requires="wps"><w:drawing/></mc:Choice><mc:Fallback><w:pict/><w:pict/></mc:Fallback>"#,
        );
        assert_eq!(got.as_deref(), Some("Choice:1"));
    }

    #[test]
    fn a_choice_the_readers_do_not_read_falls_back() {
        let got = chosen_local(
            r#"<mc:Choice Requires="cx"><w:drawing/></mc:Choice><mc:Fallback><w:pict/><w:pict/></mc:Fallback>"#,
        );
        assert_eq!(got.as_deref(), Some("Fallback:2"));
        let unknown = chosen_local(r#"<mc:Choice Requires="zz"><w:drawing/></mc:Choice><mc:Fallback/>"#);
        assert_eq!(
            unknown.as_deref(),
            Some("Fallback:0"),
            "an undeclared prefix is not understood"
        );
        let none = chosen_local(r#"<mc:Choice><w:drawing/></mc:Choice><mc:Fallback/>"#);
        assert_eq!(
            none.as_deref(),
            Some("Fallback:0"),
            "a Choice requiring nothing named is not read"
        );
    }

    #[test]
    fn every_namespace_required_must_be_understood_and_the_first_such_choice_wins() {
        let got = chosen_local(
            r#"<mc:Choice Requires="wps cx"><w:drawing/></mc:Choice><mc:Choice Requires="w wps"><w:drawing/><w:drawing/></mc:Choice><mc:Fallback/>"#,
        );
        assert_eq!(got.as_deref(), Some("Choice:2"));
    }

    /// Two Choices of the same XML (one node under ooxml-xml's `share-all`): only the first
    /// is read, so a walk over the story finds its paragraph once.
    #[test]
    fn of_two_equal_choices_only_the_first_is_read() {
        let xml = format!(
            r#"<w:body {NS}><mc:AlternateContent xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><mc:Choice Requires="wps"><w:p/></mc:Choice><mc:Choice Requires="wps"><w:p/></mc:Choice><mc:Fallback/></mc:AlternateContent></w:body>"#
        );
        let tree = ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap();
        let alternate = tree.root().child_elements().next().unwrap();
        let branches: Vec<_> = alternate.child_elements().collect();
        assert!(std::sync::Arc::ptr_eq(branches[0], branches[1]), "one node (share-all)");
        let found = crate::docx::live_paths(tree.root(), &[], &|e| e.name().local() == "p");
        let paths: Vec<&[u32]> = found.iter().map(|f| &*f.path).collect();
        assert_eq!(paths, [&[0, 0, 0][..]]);
        assert_eq!(crate::parts::live_elements(tree.root(), crate::ids::W, "p").len(), 1);
    }

    #[test]
    fn a_prefix_is_found_where_the_content_uses_it() {
        let xml = r#"<w:r xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"/></w:drawing></mc:Choice><mc:Fallback/></mc:AlternateContent></w:r>"#;
        let tree = ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap();
        let alternate = tree.root().child_elements().next().unwrap();
        assert_eq!(chosen(alternate).map(|b| b.name().local()), Some("Choice"));
        assert!(!unchosen(alternate, 0));
        assert!(unchosen(alternate, 1));
    }
}
