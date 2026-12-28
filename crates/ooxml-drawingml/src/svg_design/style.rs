//! Owns: an SVG's elements in a flat list, each with what is said of it: its attributes, over
//! them the rules of the `style` elements that match it (`simplecss`: their order, how
//! specific they are), over those its own `style`; custom properties written in, wherever
//! they are set taken as set for the whole SVG.
//!
//! Must not: know what a property means, or fetch anything (`@import` and `@font-face` are not
//! read).

use super::super::svg_picture::{SvgError, SVG_NS};
use ooxml_xml::Element;
use simplecss::{AttributeOperator, DeclarationTokenizer, PseudoClass, StyleSheet};
use std::cell::Cell;
use std::collections::HashMap;
use svgtypes::FontShorthand;

/// The most text all `style` elements and custom properties may come to, in bytes.
const STYLE_LIMIT: usize = 64 * 1024;
/// The longest value of one property, in bytes; a longer one is not read (path data, points
/// and styles have limits of their own).
const VALUE_LIMIT: usize = 4_000;
/// The most rules.
const RULES_LIMIT: usize = 500;
/// The most elements looked at while rules are matched: what ordinary styles take is far below.
const MATCH_LIMIT: u32 = 5_000_000;

/// An element, with where it is.
pub(super) struct Node<'a> {
    pub element: &'a Element,
    pub children: Vec<usize>,
    pub parent: Option<usize>,
    previous: Option<usize>,
    said: HashMap<String, String>,
}

impl Node<'_> {
    /// Its name, `""` for an element that is not SVG's.
    pub(super) fn tag(&self) -> &str {
        if self.element.name().namespace() == Some(SVG_NS) {
            self.element.name().local()
        } else {
            ""
        }
    }

    /// What is said of `property`, by an attribute or a style.
    pub(super) fn get(&self, property: &str) -> Option<&str> {
        self.said.get(property).map(|v| v.trim()).filter(|v| !v.is_empty())
    }

    /// The names of all that is said of it.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.said.keys().map(String::as_str)
    }

    /// The id its `href` names, in this SVG.
    pub(super) fn href(&self) -> Option<&str> {
        self.get("href")?.strip_prefix('#')
    }
}

/// An SVG's elements, the root first, each after the one that holds it.
pub(super) struct Document<'a> {
    nodes: Vec<Node<'a>>,
    ids: HashMap<&'a str, usize>,
    /// What of the `style` elements matches nothing here, in words.
    pub unmatched: Vec<&'static str>,
}

impl<'a> Document<'a> {
    /// The elements under `root`, styled.
    ///
    /// # Errors
    /// More than `most` elements, or styles past the limits.
    pub(super) fn read(root: &'a Element, most: usize) -> Result<Document<'a>, SvgError> {
        let mut document = Document {
            nodes: Vec::new(),
            ids: HashMap::new(),
            unmatched: Vec::new(),
        };
        document.add(root, None, None, most)?;
        document.style()?;
        Ok(document)
    }

    fn add(
        &mut self,
        element: &'a Element,
        parent: Option<usize>,
        previous: Option<usize>,
        most: usize,
    ) -> Result<usize, SvgError> {
        let at = self.nodes.len();
        if at >= most {
            return Err(SvgError(format!("the SVG has more than {most} elements")));
        }
        if let Some(id) = element.attribute(None, "id") {
            self.ids.entry(id).or_insert(at);
        }
        // (xlink:href as href, which says the same; its own wins; an editor's own are not SVG's)
        let mut said: HashMap<String, String> = HashMap::new();
        for attribute in element.attributes() {
            let name = attribute.name.local();
            if attribute.name.namespace().is_some() && !matches!(name, "href" | "space") {
                continue;
            }
            let limited = !matches!(name, "d" | "points" | "style");
            if limited && attribute.value.len() > VALUE_LIMIT {
                continue;
            }
            if attribute.name.namespace().is_none() || !said.contains_key(name) {
                said.insert(name.to_owned(), attribute.value.to_string());
            }
        }
        self.nodes.push(Node {
            element,
            children: Vec::new(),
            parent,
            previous,
            said,
        });
        let mut before = None;
        for child in element.child_elements() {
            let place = self.add(child, Some(at), before, most)?;
            before = Some(place);
            if let Some(node) = self.nodes.get_mut(at) {
                node.children.push(place);
            }
        }
        Ok(at)
    }

    /// How many elements it has.
    pub(super) fn len(&self) -> usize {
        self.nodes.len()
    }

    pub(super) fn node(&self, at: usize) -> Option<&Node<'a>> {
        self.nodes.get(at)
    }

    /// The element with the id `id`, the first of them.
    pub(super) fn named(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    fn style(&mut self) -> Result<(), SvgError> {
        let mut sheet = String::new();
        for node in self.nodes.iter().filter(|n| n.tag() == "style") {
            sheet.push_str(&node.element.text_content());
            sheet.push('\n');
        }
        let mut custom = Custom {
            values: HashMap::new(),
            left: Cell::new(20_000),
            depth: Cell::new(0),
        };
        // (`:root` is the svg element here; simplecss knows no such class)
        let own = self.nodes.iter().filter_map(|n| n.said.get("style")).map(String::len);
        if sheet.len() + own.sum::<usize>() > STYLE_LIMIT {
            return Err(SvgError(format!(
                "the SVG's styles are longer than {STYLE_LIMIT} bytes"
            )));
        }
        let sheet = taken_out(&sheet.replace(":root", "svg"), &mut custom);
        for node in &mut self.nodes {
            if let Some(style) = node.said.get_mut("style").filter(|s| s.contains("--")) {
                *style = taken_out(style, &mut custom);
            }
        }
        let sheet = written_in(&sheet, &custom);
        if sheet.len() > STYLE_LIMIT {
            return Err(SvgError(format!(
                "the SVG's styles are longer than {STYLE_LIMIT} bytes"
            )));
        }
        self.unmatched = unmatched(&sheet);
        let rules = StyleSheet::parse(&sheet).rules;
        if rules.len() > RULES_LIMIT {
            return Err(SvgError(format!("the SVG has more than {RULES_LIMIT} style rules")));
        }
        let looked = Cell::new(0);
        for at in 0..self.nodes.len() {
            let mut stated: Vec<(bool, String, String)> = Vec::new();
            let seen = Seen {
                document: self,
                at,
                looked: &looked,
            };
            for rule in rules.iter().filter(|r| r.selector.matches(&seen)) {
                stated.extend(
                    rule.declarations
                        .iter()
                        .map(|d| (d.important, d.name.to_owned(), d.value.to_owned())),
                );
            }
            if looked.get() > MATCH_LIMIT {
                return Err(SvgError(
                    "the SVG's style rules take too long to match: use simple selectors".to_owned(),
                ));
            }
            let Some(node) = self.nodes.get_mut(at) else { continue };
            let own = written_in(node.said.get("style").map_or("", String::as_str), &custom);
            stated.extend(
                DeclarationTokenizer::from(own.as_str()).map(|d| (d.important, d.name.to_owned(), d.value.to_owned())),
            );
            // (a stable sort: among equals the later wins)
            stated.sort_by_key(|(important, ..)| *important);
            for value in node.said.values_mut().filter(|v| v.contains("var(")) {
                *value = written_in(value, &custom);
            }
            for (_, name, value) in stated.into_iter().filter(|(.., v)| v.len() <= VALUE_LIMIT) {
                let name = name.to_ascii_lowercase();
                if let (true, Ok(font)) = (name == "font", FontShorthand::from_str(&value)) {
                    let parts = [
                        ("font-style", font.font_style),
                        ("font-weight", font.font_weight),
                        ("font-size", Some(font.font_size)),
                        ("font-family", Some(font.font_family)),
                    ];
                    let parts = parts.map(|(part, v)| (part.to_owned(), v.unwrap_or("normal").to_owned()));
                    node.said.extend(parts);
                    continue;
                }
                node.said.insert(name, value);
            }
        }
        Ok(())
    }
}

/// What of `sheet` matches nothing here, in words.
fn unmatched(sheet: &str) -> Vec<&'static str> {
    let unlike = [":not(", ":is(", ":where(", ":nth-", ":last-", ":only-", "::"];
    let rules = sheet
        .contains('@')
        .then_some("@media, @font-face and other @ rules are not read");
    let selectors = unlike
        .iter()
        .any(|s| sheet.contains(s))
        .then_some("a selector with :nth-child(), :not() or the like matches nothing: use a class");
    rules.into_iter().chain(selectors).collect()
}

/// The custom properties an SVG sets, and how many more `var()` are written in, how deep.
struct Custom {
    values: HashMap<String, String>,
    left: Cell<u32>,
    depth: Cell<u32>,
}

/// `css` without its comments and custom properties, which go into `custom` (the last set wins).
fn taken_out(css: &str, custom: &mut Custom) -> String {
    let mut plain = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, comment)) = rest.split_once("/*") {
        plain.push_str(before);
        rest = comment.split_once("*/").map_or("", |(_, after)| after);
    }
    plain.push_str(rest);
    let mut out = String::with_capacity(plain.len());
    let mut rest = plain.as_str();
    // what is before the place looked at, white space aside
    let mut last = None;
    while let Some(at) = rest.find("--") {
        let (before, name) = rest.split_at(at);
        out.push_str(before);
        last = before.trim_end().chars().next_back().or(last);
        let declaration = matches!(last, None | Some('{' | ';')).then_some(name);
        let end = declaration.map(|name| name.find([';', '}']).unwrap_or(name.len()));
        let (declaration, after) = name.split_at(end.unwrap_or(0));
        if let Some((name, value)) = declaration.split_once(':') {
            let value = value.trim();
            if value.len() <= VALUE_LIMIT / 4 {
                custom.values.insert(name.trim().to_owned(), value.to_owned());
            }
            rest = after.strip_prefix(';').unwrap_or(after);
        } else {
            out.push_str("--");
            last = Some('-');
            rest = name.get(2..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

/// `text` with each `var(--name, fallback)` as what it stands for: what the SVG sets, else the
/// fallback, else the name itself (a theme colour's: `var(--accent1)`).
fn written_in(text: &str, custom: &Custom) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, call)) = rest.split_once("var(") {
        out.push_str(before);
        let mut open = 1;
        let end = call
            .char_indices()
            .find(|(_, c)| {
                match c {
                    '(' => open += 1,
                    ')' => open -= 1,
                    _ => {}
                }
                open == 0
            })
            .map_or(call.len(), |(at, _)| at);
        let (inner, after) = call.split_at(end);
        rest = after.strip_prefix(')').unwrap_or(after);
        let (name, fallback) = inner
            .split_once(',')
            .map_or((inner.trim(), None), |(n, f)| (n.trim(), Some(f.trim())));
        let bare = name.trim_start_matches('-');
        let value = if super::theme_name(bare).is_some() {
            bare
        } else {
            custom.values.get(name).map(String::as_str).or(fallback).unwrap_or(bare)
        };
        // (one that names itself, or grows without end, is cut there)
        let left = custom.left.get();
        if left > 0 && custom.depth.get() < 8 && out.len() <= STYLE_LIMIT {
            custom.left.set(left - 1);
            custom.depth.set(custom.depth.get() + 1);
            out.push_str(&written_in(value, custom));
            custom.depth.set(custom.depth.get() - 1);
        }
    }
    out.push_str(rest);
    out
}

/// An element as simplecss looks at it.
struct Seen<'d, 'a> {
    document: &'d Document<'a>,
    at: usize,
    looked: &'d Cell<u32>,
}

impl Seen<'_, '_> {
    fn to(&self, at: Option<usize>) -> Option<Self> {
        self.looked.set(self.looked.get().saturating_add(1));
        // (past the limit nothing matches further, and the SVG is refused)
        let at = at.filter(|_| self.looked.get() <= MATCH_LIMIT)?;
        Some(Seen { at, ..*self })
    }

    fn node(&self) -> Option<&Node<'_>> {
        self.document.node(self.at)
    }
}

impl simplecss::Element for Seen<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.to(self.node()?.parent)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.to(self.node()?.previous)
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.node().is_some_and(|n| n.tag() == name)
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator<'_>) -> bool {
        self.looked.set(self.looked.get().saturating_add(1));
        self.node()
            .and_then(|n| n.element.attribute(None, name))
            .is_some_and(|value| operator.matches(value))
    }

    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        class == PseudoClass::FirstChild && self.node().is_some_and(|n| n.previous.is_none())
    }
}
