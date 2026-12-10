//! Owns: a deck's document properties as pptx-agent 0.1 reads and writes them: the core
//! properties (`docProps/core.xml`, found from the package's relationship: [`core_text`],
//! [`with_core`], a new deck's [`new_core`]); a new deck's extended properties ([`new_app`],
//! 0.1's `app_xml`); the default text language (`p:defaultTextStyle` and every master's
//! `p:otherStyle`: [`with_language`], 0.1's `deck.set_language`); and a deck without the
//! properties that name its people or its origin ([`without_properties`], round 61).
//!
//! Must not: bring app.xml up to date with the slides (`app`), or decide what a tool sets.

use crate::new_parts::{a, p, REL};
use crate::SlidesError;
use ooxml_opc::name::rels_for;
use ooxml_opc::release::{release, removed_keeping_layout, Released};
use ooxml_opc::write::{unused_name, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Atom, Element, NamespaceDecl, Tree};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The core properties' namespaces, as 0.1 declares them on a new part.
const CORE_NS: [(&str, &str); 5] = [
    (
        "cp",
        "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
    ),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("dcmitype", "http://purl.org/dc/dcmitype/"),
    ("xsi", XSI),
];
/// XML Schema instances' namespace (`xsi:type`).
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// The package relationship to the core properties.
const REL_CORE: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
/// The core properties' content type.
const CT_CORE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
/// The extended properties' namespaces.
const APP_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
const VT_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";

/// The package relationship to the extended properties.
const REL_APP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";
/// The package relationship to the custom properties.
const REL_CUSTOM: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties";
/// The package relationship to the thumbnail.
const REL_THUMBNAIL: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
/// The presentation's custom XML data (a document library's columns, the document
/// information panel's).
const REL_CUSTOM_XML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
/// The presentation's revision information (PowerPoint's co-authoring clients).
const REL_REVISION: &str = "http://schemas.microsoft.com/office/2015/10/relationships/revisionInfo";
/// The extended properties that name the deck's people or origin, by element and by the name
/// a reply gives them.
const APP_CLEARED: [(&str, &str); 4] = [
    ("Company", "company"),
    ("Manager", "manager"),
    ("HyperlinkBase", "hyperlink_base"),
    ("Template", "template"),
];
/// The parts cleared by their relationship (from the package, or from the presentation), by
/// the name a reply gives them.
const PARTS_CLEARED: [(bool, &str, &str); 4] = [
    (false, REL_CUSTOM, "custom"),
    (false, REL_THUMBNAIL, "thumbnail"),
    (true, REL_CUSTOM_XML, "custom_xml"),
    (true, REL_REVISION, "revision_info"),
];

/// A core property's element, `cp:revision`, `dc:title`... (`prefix:local`, one of [`CORE_NS`]).
fn core_element(tag: &str) -> Owned {
    let (prefix, local) = tag.split_once(':').unwrap_or(("cp", tag));
    let namespace = CORE_NS.iter().find(|(p, _)| *p == prefix).map(|(_, n)| *n);
    Owned::named(Some(prefix), local, namespace)
}

/// Whether `element` is the core property `tag`.
fn is_tag(element: &Element, tag: &str) -> bool {
    let wanted = core_element(tag);
    element.name().local() == wanted.local() && element.name().namespace() == wanted.name().namespace()
}

/// The core properties' part, where the package relates one it has.
fn core_part(package: &Package) -> Result<Option<String>, SlidesError> {
    Ok(package
        .relationships("")?
        .iter()
        .filter(|r| r.rel_type == REL_CORE && !r.external)
        .filter_map(|r| r.target_part.clone())
        .find(|p| package.has_part(p)))
}

/// The core property `tag`'s text (empty where the element is empty), `None` where there is
/// none (0.1's `CoreProperties.get`).
///
/// # Errors
/// The package's, where a part is not XML.
pub fn core_text(package: &Package, tag: &str) -> Result<Option<String>, SlidesError> {
    let Some(part) = core_part(package)? else {
        return Ok(None);
    };
    let Some(tree) = package.tree(&part)? else {
        return Ok(None);
    };
    let found = tree
        .root()
        .child_elements()
        .find(|e| is_tag(e, tag))
        .map(|e| ooxml_xml::view::text(e));
    Ok(found)
}

/// `package` with each core property of `changes` set in turn: `None` takes it out, a value
/// replaces its text where it is there and adds it last otherwise (`dcterms:` ones dated
/// W3CDTF); a part made where the package has none (0.1's `CoreProperties.set`).
///
/// # Errors
/// The package's, where a part is not XML.
pub fn with_core(package: &Package, changes: &[(&str, Option<&str>)]) -> Result<Package, SlidesError> {
    let (mut package, part) = match core_part(package)? {
        Some(part) => (package.clone(), part),
        None => {
            let part = if package.has_part("docProps/core.xml") {
                unused_name(package, "docProps/core{n}.xml")
            } else {
                "docProps/core.xml".to_owned()
            };
            let root = CORE_NS
                .iter()
                .fold(core_element("cp:coreProperties"), |r, (p, n)| r.declaring(p, n));
            let made = package.with_new_tree(&part, Tree::from_root(Arc::new(root.close())));
            let made = with_override(&made, &part, CT_CORE)?;
            (with_relationship(&made, "", REL_CORE, &part)?.0, part)
        }
    };
    let tree = package
        .tree(&part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))?;
    let mut root = Owned::open(tree.root());
    for (tag, value) in changes {
        let found = root
            .elements()
            .into_iter()
            .find(|(place, _)| root.read(*place).is_some_and(|e| is_tag(&e, tag)))
            .map(|(place, _)| place);
        let Some(value) = value else {
            if let Some(place) = found {
                root.remove(place);
            }
            continue;
        };
        let mut node = match found {
            Some(place) => root.remove(place).map(|n| (place, n)),
            None => None,
        };
        let (place, element) = node.take().unwrap_or_else(|| (root.len(), core_element(tag)));
        let mut element = element.with_text(value);
        if tag.starts_with("dcterms:") {
            element.set_ns_attr(("xsi", XSI), "type", "dcterms:W3CDTF");
        }
        root.insert(place, element);
    }
    package = package.with_tree(&part, tree.with_root(Arc::new(root.close())))?;
    Ok(package)
}

/// A new deck's core properties: its title (empty where none), the author as creator and last
/// modifier, revision 1, made and modified `created` (0.1's `core_xml`).
#[must_use]
pub fn new_core(title: Option<&str>, author: Option<&str>, created: &str) -> Tree {
    let mut root = CORE_NS
        .iter()
        .fold(core_element("cp:coreProperties"), |r, (p, n)| r.declaring(p, n))
        .with(core_element("dc:title").with_text(title.unwrap_or_default()));
    if let Some(author) = author.filter(|a| !a.is_empty()) {
        root.push(core_element("dc:creator").with_text(author));
        root.push(core_element("cp:lastModifiedBy").with_text(author));
    }
    root.push(core_element("cp:revision").with_text("1"));
    for tag in ["dcterms:created", "dcterms:modified"] {
        root.push(
            core_element(tag)
                .with_ns_attr(("xsi", XSI), "type", "dcterms:W3CDTF")
                .with_text(created),
        );
    }
    Tree::from_root(Arc::new(root.close()))
}

/// A new deck's extended properties: no slides, the fonts and the theme given, PowerPoint's
/// `format` name for its size (0.1's `app_xml`, English group names).
#[must_use]
pub fn new_app(format: &str, fonts: &[&str], themes: &[&str]) -> Tree {
    let app = |local: &str| Owned::named(None, local, Some(APP_NS));
    let vt = |local: &str| Owned::named(Some("vt"), local, Some(VT_NS));
    let mut root = app("Properties");
    for (tag, value) in [
        ("TotalTime", "0"),
        ("Words", "0"),
        ("Application", "pptx-agent"),
        ("PresentationFormat", format),
    ]
    .into_iter()
    .chain([
        ("Paragraphs", "0"),
        ("Slides", "0"),
        ("Notes", "0"),
        ("HiddenSlides", "0"),
    ])
    .chain([("MMClips", "0"), ("ScaleCrop", "false")])
    {
        root.push(app(tag).with_text(value));
    }
    let groups: [(&str, &[&str]); 3] = [("Fonts Used", fonts), ("Theme", themes), ("Slide Titles", &[])];
    let mut pairs = vt("vector")
        .with_attr("size", &(2 * groups.len()).to_string())
        .with_attr("baseType", "variant");
    for (name, members) in groups {
        pairs.push(vt("variant").with(vt("lpstr").with_text(name)));
        pairs.push(vt("variant").with(vt("i4").with_text(&members.len().to_string())));
    }
    root.push(app("HeadingPairs").with(pairs));
    let entries: Vec<&str> = groups.iter().flat_map(|(_, m)| m.iter().copied()).collect();
    let mut titles = vt("vector")
        .with_attr("size", &entries.len().to_string())
        .with_attr("baseType", "lpstr");
    for entry in entries {
        titles.push(vt("lpstr").with_text(entry));
    }
    root.push(app("TitlesOfParts").with(titles));
    for (tag, value) in [
        ("Company", ""),
        ("LinksUpToDate", "false"),
        ("SharedDoc", "false"),
        ("HyperlinksChanged", "false"),
    ] {
        root.push(app(tag).with_text(value));
    }
    // the default namespace declared first, as lxml writes `nsmap={None: ..., "vt": ...}`
    let closed = root.close();
    let declared = vec![
        NamespaceDecl {
            prefix: None,
            uri: Atom::from(APP_NS),
        },
        NamespaceDecl {
            prefix: Some(Atom::from("vt")),
            uri: Atom::from(VT_NS),
        },
    ];
    let children = closed.children().iter().cloned().collect();
    Tree::from_root(Arc::new(Element::new(
        Arc::clone(closed.name()),
        declared,
        Vec::new(),
        children,
    )))
}

/// `package` with `language` as the deck's default text language: `p:defaultTextStyle`'s
/// `a:defPPr/a:defRPr@lang` (the style and its `a:defPPr` made where missing) and every
/// master's `p:otherStyle`'s, where it has one (0.1's `deck.set_language`).
///
/// # Errors
/// The package's, where a part is not XML.
pub fn with_language(package: &Package, presentation: &str, language: &str) -> Result<Package, SlidesError> {
    let mut package = package.clone();
    let masters: Vec<String> = package
        .relationships(presentation)?
        .iter()
        .filter(|r| r.rel_type == format!("{REL}slideMaster") && !r.external)
        .filter_map(|r| r.target_part.clone())
        .collect();
    let targets = std::iter::once((presentation.to_owned(), true)).chain(masters.into_iter().map(|m| (m, false)));
    for (part, main) in targets {
        let Some(tree) = package.tree(&part)? else {
            continue;
        };
        let mut root = Owned::open(tree.root());
        let holder = if main {
            Some(root.child_or_insert("defaultTextStyle", None, || p("defaultTextStyle")))
        } else {
            root.child("txStyles").and_then(|s| s.child("otherStyle"))
        };
        let Some(holder) = holder else {
            continue;
        };
        if holder.place("defPPr").is_none() {
            holder.insert(0, a("defPPr"));
        }
        let Some(properties) = holder.child("defPPr") else {
            continue;
        };
        let run = properties.child_or_insert("defRPr", None, || a("defRPr"));
        if run.attr("lang") == Some(language) {
            continue;
        }
        run.set_attr("lang", language);
        package = package.with_tree(&part, tree.with_root(Arc::new(root.close())))?;
    }
    Ok(package)
}

/// A deck without its properties ([`without_properties`]).
#[derive(Debug, Clone)]
pub struct Cleared {
    /// The package without them.
    pub package: Package,
    /// What was there and is gone, by name (`core`, `company`, `custom`, `thumbnail`...), in
    /// this order.
    pub cleared: Vec<&'static str>,
    /// The parts released, and what each release decided on.
    pub released: Vec<Released>,
    /// The parts read to tell what was there (the relationships, the core and extended
    /// properties).
    pub read: BTreeSet<String>,
}

/// `package` without what its properties say of its people and origin (round 61): every core
/// property (title, creator, last modifier, dates, revision... `cp:coreProperties` left
/// empty); the extended properties' company, manager, hyperlink base and template that say
/// something; the custom
/// properties, the thumbnail, the presentation's custom XML data (a document library's
/// columns) and its revision information, each released with its relationship and content
/// type. Custom XML the presentation itself refers to (`p:custData`) is kept. What the slides
/// say (and `app.xml`'s slide titles, brought up to date as the deck is saved) is the deck's.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn without_properties(package: &Package, presentation: &str) -> Result<Cleared, SlidesError> {
    let mut out = Cleared {
        package: package.clone(),
        cleared: Vec::new(),
        released: Vec::new(),
        read: BTreeSet::from([rels_for(""), rels_for(presentation)]),
    };
    if let Some(part) = core_part(package)? {
        out.read.insert(part.clone());
        if let Some(tree) = package.tree(&part)? {
            if tree.root().child_elements().next().is_some() {
                let root = removed_keeping_layout(tree.root(), |_| true);
                out.package = out.package.with_tree(&part, tree.with_root(Arc::new(root)))?;
                out.cleared.push("core");
            }
        }
    }
    let app = package
        .relationships("")?
        .iter()
        .filter(|r| r.rel_type == REL_APP && !r.external)
        .filter_map(|r| r.target_part.clone())
        .find(|p| package.has_part(p));
    if let Some(part) = app {
        out.read.insert(part.clone());
        if let Some(tree) = out.package.tree(&part)? {
            // (an empty one says nothing: a new deck's `Company` stays)
            let named = |e: &Element| {
                e.name().namespace() == Some(APP_NS)
                    && APP_CLEARED.iter().any(|(tag, _)| e.name().local() == *tag)
                    && !ooxml_xml::view::text(e).trim().is_empty()
            };
            let there: BTreeSet<&str> = tree
                .root()
                .child_elements()
                .filter(|e| named(e))
                .map(|e| e.name().local())
                .collect();
            if !there.is_empty() {
                out.cleared.extend(
                    APP_CLEARED
                        .iter()
                        .filter(|(tag, _)| there.contains(tag))
                        .map(|(_, name)| *name),
                );
                let root = removed_keeping_layout(tree.root(), named);
                out.package = out.package.with_tree(&part, tree.with_root(Arc::new(root)))?;
            }
        }
    }
    for (from_presentation, rel_type, name) in PARTS_CLEARED {
        let source = if from_presentation { presentation } else { "" };
        let ids: Vec<String> = out
            .package
            .relationships(source)?
            .iter()
            .filter(|r| r.rel_type == rel_type)
            .map(|r| r.id.clone())
            .collect();
        if ids.is_empty() {
            continue;
        }
        let released = release(&out.package, source, &ids)?;
        if released.package.changed_parts(&out.package).is_empty() {
            continue;
        }
        out.package = released.package.clone();
        out.cleared.push(name);
        out.released.push(released);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
