//! Owns: a drawing's `<text>` elements as its SVG writes them -- where each stands in the
//! text (to be replaced there, the rest copied as it is), its own attributes, what is above
//! it (a definition, a hidden ancestor), its family and first characters for a note -- and
//! the copy usvg lays out, every text named by an id it can be found by in usvg's tree.
//!
//! Must not: lay out or draw a text, or change the SVG handed out.

use std::collections::HashMap;
use std::ops::Range;
use usvg::roxmltree;

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
/// Elements whose content is drawn only where something refers to it.
const DEFINITIONS: [&str; 6] = ["defs", "clipPath", "mask", "pattern", "marker", "symbol"];

/// How a text is found in usvg's tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lookup {
    /// By its own id, unique in the document.
    Own(String),
    /// By the id the laid-out copy gives it.
    Given(String),
    /// Its id is another element's too: not found for certain.
    Shared,
}

/// A `<text>` element as the SVG writes it.
#[derive(Debug, Clone)]
pub(crate) struct SourceText {
    /// Where the element stands in the SVG, its end tag included.
    pub range: Range<usize>,
    /// Its attributes as written (qualified names, values unescaped), in order.
    pub attributes: Vec<(String, String)>,
    pub lookup: Lookup,
    /// Inside a definition (`defs`, `clipPath`, ...): drawn only where referred to.
    pub in_definition: bool,
    /// It or an element above it is `display: none`.
    pub hidden: bool,
    /// It holds a link (`<a>`).
    pub has_link: bool,
    /// The first family its `font-family` names (its own or inherited).
    pub family: String,
    /// Its first eight characters, trimmed.
    pub sample: String,
    /// Where an id attribute goes in the copy laid out (after the element's name).
    insert_at: usize,
}

/// The SVG's texts, and the copy usvg lays out.
#[derive(Debug)]
pub(crate) struct Texts {
    pub texts: Vec<SourceText>,
    /// Where the root's start tag starts.
    root_start: usize,
    /// After the root's start tag.
    pub root_end: usize,
}

/// The parsing options resvg reads a drawing with.
fn options<'input>() -> roxmltree::ParsingOptions<'input> {
    roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    }
}

/// Where the root element's start tag ends in `svg`.
pub(crate) fn root_start_end(svg: &str) -> Option<usize> {
    let document = roxmltree::Document::parse_with_options(svg, options()).ok()?;
    tag_end(svg, document.root_element().range().start)
}

/// The byte after the `>` that ends the tag starting at `start` (quotes followed).
fn tag_end(svg: &str, start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (k, &byte) in svg.as_bytes().get(start..)?.iter().enumerate() {
        match (quote, byte) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'>') => return Some(start + k + 1),
            (None, _) => {}
        }
    }
    None
}

/// An attribute's qualified name.
fn qualified(node: roxmltree::Node<'_, '_>, attribute: &roxmltree::Attribute<'_, '_>) -> String {
    let prefix = match attribute.namespace() {
        None => None,
        Some(XML_NS) => Some("xml".to_owned()),
        Some(XLINK_NS) => Some("xlink".to_owned()),
        Some(other) => node.lookup_prefix(other).map(str::to_owned),
    };
    match prefix {
        Some(p) if !p.is_empty() => format!("{p}:{}", attribute.name()),
        _ => attribute.name().to_owned(),
    }
}

/// A presentation property of `node` (its `style` over its attribute).
fn property<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<String> {
    if let Some(style) = node.attribute("style") {
        for declaration in style.split(';') {
            let (key, value) = declaration.split_once(':').unwrap_or((declaration, ""));
            if key.trim() == name && !value.trim().is_empty() {
                return Some(value.trim().to_owned());
            }
        }
    }
    node.attribute(name).map(str::to_owned)
}

impl Texts {
    /// The texts of `svg`, `None` where it is not XML.
    pub(crate) fn read(svg: &str) -> Option<Texts> {
        let document = roxmltree::Document::parse_with_options(svg, options()).ok()?;
        let root_start = document.root_element().range().start;
        let root_end = tag_end(svg, root_start)?;
        let mut ids: HashMap<&str, usize> = HashMap::new();
        for node in document.descendants().filter(roxmltree::Node::is_element) {
            if let Some(id) = node.attribute("id") {
                *ids.entry(id).or_default() += 1;
            }
        }
        let mut prefix = "ooxml-outline-".to_owned();
        while svg.contains(&prefix) {
            prefix.push('x');
        }
        let mut texts = Vec::new();
        let elements = document
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "text" && n.tag_name().namespace() == Some(SVG_NS));
        for (number, node) in elements.enumerate() {
            let range = node.range();
            let name = svg.get(range.start + 1..).map_or(0, |s| {
                s.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(0)
            });
            let lookup = match node.attribute("id") {
                Some(id) if ids.get(id) == Some(&1) => Lookup::Own(id.to_owned()),
                Some(_) => Lookup::Shared,
                None => Lookup::Given(format!("{prefix}{number}")),
            };
            let above = || node.ancestors().skip(1).filter(roxmltree::Node::is_element);
            let in_definition = above().any(|n| DEFINITIONS.contains(&n.tag_name().name()));
            let hidden = node
                .ancestors()
                .filter(roxmltree::Node::is_element)
                .any(|n| property(n, "display").as_deref() == Some("none"));
            let has_link = node.descendants().any(|n| n.is_element() && n.tag_name().name() == "a");
            let family = node
                .ancestors()
                .filter(roxmltree::Node::is_element)
                .find_map(|n| property(n, "font-family"))
                .map(|f| {
                    f.split(',')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .trim_matches(|c| c == '\'' || c == '"')
                        .to_owned()
                })
                .unwrap_or_default();
            let content: String = node.descendants().filter_map(|n| n.text()).collect();
            let sample: String = content.trim().chars().take(8).collect();
            let attributes = node
                .attributes()
                .map(|a| (qualified(node, &a), a.value().to_owned()))
                .collect();
            texts.push(SourceText {
                range: range.clone(),
                attributes,
                lookup,
                in_definition,
                hidden,
                has_link,
                family,
                sample,
                insert_at: range.start + 1 + name,
            });
        }
        Some(Texts {
            texts,
            root_start,
            root_end,
        })
    }

    /// `svg` with an id on every text that has none, for usvg's tree to name it by, and its
    /// root without its `width` and `height`: the texts are laid out in user units, and a
    /// size in physical units (docx2svg's `pt`) is no size at the rasteriser's 0 dpi.
    pub(crate) fn tagged(&self, svg: &str) -> String {
        let mut out = String::with_capacity(svg.len() + 32 * self.texts.len());
        out.push_str(&svg[..self.root_start]);
        let root = &svg[self.root_start..self.root_end];
        out.push_str(&without(&without(root, "width"), "height"));
        let mut done = self.root_end;
        for text in &self.texts {
            if let Lookup::Given(id) = &text.lookup {
                out.push_str(&svg[done..text.insert_at]);
                out.push_str(&format!(" id=\"{id}\""));
                done = text.insert_at;
            }
        }
        out.push_str(&svg[done..]);
        out
    }
}

/// `source` with every `name="..."` attribute in it removed.
pub(crate) fn without(source: &str, name: &str) -> String {
    let needle = format!("{name}=\"");
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find(&needle) {
        let before = &rest[..at];
        let after = &rest[at + needle.len()..];
        if !before.ends_with(char::is_whitespace) {
            out.push_str(&rest[..at + needle.len()]);
            rest = after;
            continue;
        }
        out.push_str(before.trim_end());
        rest = after.find('"').map_or("", |end| &after[end + 1..]);
    }
    out.push_str(rest);
    out
}

/// `value` escaped for a double-quoted attribute.
pub(crate) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_found_and_named_once() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><text id="t">A</text></defs><g style="display:none"><text font-family="'Lato', serif">Hidden words here</text></g><text id="d">x</text><rect id="d"/><text x="1"><a href="u">l</a></text></svg>"#;
        let texts = Texts::read(svg).expect("xml");
        assert_eq!(texts.texts.len(), 4);
        assert_eq!(texts.texts[0].lookup, Lookup::Own("t".into()));
        assert!(texts.texts[0].in_definition);
        assert!(texts.texts[1].hidden && texts.texts[1].family == "Lato" && texts.texts[1].sample == "Hidden w");
        assert_eq!(texts.texts[2].lookup, Lookup::Shared);
        assert!(texts.texts[3].has_link);
        let tagged = texts.tagged(svg);
        assert!(tagged.contains(r#"<text id="ooxml-outline-1" font-family"#));
        assert!(tagged.contains(r#"<text id="ooxml-outline-3" x="1">"#));
        assert_eq!(&svg[texts.texts[2].range.clone()], r#"<text id="d">x</text>"#);
    }
}
