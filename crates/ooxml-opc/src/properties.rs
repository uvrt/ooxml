//! Owns: a package's document properties as every format reads and writes them (round 61:
//! one home for decks and workbooks; ooxml-edit 0.96's Python properties):
//!
//! * **Core properties** (ECMA-376 Part 2, §11: `docProps/core.xml`, related from the
//!   package): read by name ([`core_properties`], [`core_text`]) and set in turn
//!   ([`with_core`]: a value replaces an element's text or adds it last, `None` takes it out,
//!   a `dcterms:` one dated W3CDTF; the part made where the package has none).
//! * **Custom properties** (ECMA-376 Part 1, §22.3: `docProps/custom.xml`): name and typed
//!   value pairs ([`custom_properties`], [`with_custom`]), each a `property` with the format id
//!   Office writes ([`CUSTOM_FMTID`]), a `pid` from 2 up, and one value of the document
//!   property types (§22.4). Written: text `vt:lpwstr`, a whole number within 32 bits `vt:i4`
//!   (a larger one `vt:r8`), a number `vt:r8`, a bool `vt:bool`, a date `vt:filetime`
//!   (UTC, whole seconds, `2026-11-09T08:30:00Z`) -- as Excel for Mac 16.106 wrote and kept
//!   them (`excel/observations/properties-excel.json`). A property keeps its place and `pid`;
//!   names compare case aside, as Office compares them; the part goes with its last property.
//!
//! Nothing here sets the modified date on its own: a save writes the part as it is.
//!
//! Must not: decide which properties a tool sets, or touch any part but the property parts,
//! the package's relationships and the content types.

use crate::release::release;
use crate::write::{unused_name, with_override, with_relationship};
use crate::{OpcError, Package};
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// The core properties' namespaces, as a new part declares them.
pub const CORE_NS: [(&str, &str); 5] = [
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
pub const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// The package relationship to the core properties.
pub const REL_CORE: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
/// The core properties' content type.
pub const CT_CORE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
/// The package relationship to the custom properties.
pub const REL_CUSTOM: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties";
/// The custom properties' content type.
pub const CT_CUSTOM: &str = "application/vnd.openxmlformats-officedocument.custom-properties+xml";
/// The custom properties' namespace.
pub const CUSTOM_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
/// The document property types' namespace.
pub const VT_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";
/// The format id of every custom property (ECMA-376 Part 1, §22.3.2.2,
/// FMTID_UserDefinedProperties), the one Office writes.
pub const CUSTOM_FMTID: &str = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}";
/// The longest custom property name Office takes.
pub const MAX_CUSTOM_NAME: usize = 255;
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";

/// The core properties read, by the name a reply gives them, and their elements, in the
/// order Office writes them.
pub const CORE_PROPERTIES: [(&str, &str); 15] = [
    ("title", "dc:title"),
    ("subject", "dc:subject"),
    ("creator", "dc:creator"),
    ("keywords", "cp:keywords"),
    ("description", "dc:description"),
    ("last_modified_by", "cp:lastModifiedBy"),
    ("revision", "cp:revision"),
    ("created", "dcterms:created"),
    ("modified", "dcterms:modified"),
    ("category", "cp:category"),
    ("content_status", "cp:contentStatus"),
    ("language", "dc:language"),
    ("identifier", "dc:identifier"),
    ("version", "cp:version"),
    ("last_printed", "cp:lastPrinted"),
];

/// A core property's element, `cp:revision`, `dc:title`... (`prefix:local`, one of [`CORE_NS`]).
#[must_use]
pub fn core_element(tag: &str) -> Owned {
    let (prefix, local) = tag.split_once(':').unwrap_or(("cp", tag));
    let namespace = CORE_NS.iter().find(|(p, _)| *p == prefix).map(|(_, n)| *n);
    Owned::named(Some(prefix), local, namespace)
}

/// Whether `element` is the core property `tag`.
fn is_tag(element: &Element, tag: &str) -> bool {
    let wanted = core_element(tag);
    element.name().local() == wanted.local() && element.name().namespace() == wanted.name().namespace()
}

/// The part the package relates by `rel_type`, where it has it.
fn package_part(package: &Package, rel_type: &str) -> Result<Option<String>, OpcError> {
    Ok(package
        .relationships("")?
        .iter()
        .filter(|r| r.rel_type == rel_type && !r.external)
        .filter_map(|r| r.target_part.clone())
        .find(|p| package.has_part(p)))
}

/// The core properties' part, where the package relates one it has.
///
/// # Errors
/// When the package's relationships are not XML.
pub fn core_part(package: &Package) -> Result<Option<String>, OpcError> {
    package_part(package, REL_CORE)
}

/// The core property `tag`'s text (empty where the element is empty), `None` where there is
/// none.
///
/// # Errors
/// When a part is not XML.
pub fn core_text(package: &Package, tag: &str) -> Result<Option<String>, OpcError> {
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

/// Every core property of [`CORE_PROPERTIES`] the package sets, by name, as its text.
///
/// # Errors
/// When a part is not XML.
pub fn core_properties(package: &Package) -> Result<Vec<(&'static str, String)>, OpcError> {
    let Some(part) = core_part(package)? else {
        return Ok(Vec::new());
    };
    let Some(tree) = package.tree(&part)? else {
        return Ok(Vec::new());
    };
    let root = tree.root();
    let found = CORE_PROPERTIES
        .iter()
        .filter_map(|(name, tag)| {
            root.child_elements()
                .find(|e| is_tag(e, tag))
                .map(|e| (*name, ooxml_xml::view::text(e)))
        })
        .collect();
    Ok(found)
}

/// `package` with each core property of `changes` set in turn: `None` takes it out, a value
/// replaces its text where it is there and adds it last otherwise (`dcterms:` ones dated
/// W3CDTF); a part made where the package has none.
///
/// # Errors
/// When a part is not XML.
pub fn with_core(package: &Package, changes: &[(&str, Option<&str>)]) -> Result<Package, OpcError> {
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
    let tree = package.tree(&part)?.ok_or_else(|| OpcError::NoPart(part.clone()))?;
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

/// A custom property's value.
#[derive(Debug, Clone, PartialEq)]
pub enum CustomValue {
    /// Text (`vt:lpwstr`; `lpstr`, `bstr` read).
    Text(String),
    /// A whole number (`vt:i4`; the other integer types read).
    Integer(i64),
    /// A number (`vt:r8`; `r4`, `decimal` read).
    Number(f64),
    /// `vt:bool`.
    Bool(bool),
    /// A date and time as W3CDTF text (`vt:filetime`; `date` read).
    Date(String),
    /// Another type, by its element's name, with its text; or a value that does not read as
    /// its type.
    Other {
        /// The element's local name.
        kind: String,
        /// Its text.
        text: String,
    },
}

impl CustomValue {
    /// The type a reply names: `text`, `integer`, `number`, `bool`, `date`, or the element's.
    #[must_use]
    pub fn kind(&self) -> &str {
        match self {
            CustomValue::Text(_) => "text",
            CustomValue::Integer(_) => "integer",
            CustomValue::Number(_) => "number",
            CustomValue::Bool(_) => "bool",
            CustomValue::Date(_) => "date",
            CustomValue::Other { kind, .. } => kind,
        }
    }

    /// The element it is written as, and its text.
    fn written(&self) -> (&str, String) {
        match self {
            CustomValue::Text(text) => ("lpwstr", text.clone()),
            CustomValue::Integer(n) if i32::try_from(*n).is_ok() => ("i4", n.to_string()),
            #[allow(clippy::cast_precision_loss)]
            CustomValue::Integer(n) => ("r8", number_text(*n as f64)),
            CustomValue::Number(n) => ("r8", number_text(*n)),
            CustomValue::Bool(b) => ("bool", if *b { "true" } else { "false" }.to_owned()),
            CustomValue::Date(text) => ("filetime", text.clone()),
            CustomValue::Other { kind, text } => (kind, text.clone()),
        }
    }
}

/// A number as Office writes an `r8`: a whole one without a fraction, others shortest
/// round-trip.
fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        format!("{number:?}")
    }
}

/// One custom property as read.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomProperty {
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: CustomValue,
    /// What a linked property's value comes from (`linkTarget`), which its application
    /// refreshes.
    pub linked: Option<String>,
}

/// The value an element of the document property types holds.
fn value_of(node: &Element) -> CustomValue {
    let text = ooxml_xml::view::text(node);
    let local = node.name().local();
    let trimmed = text.trim();
    let other = || CustomValue::Other {
        kind: local.to_owned(),
        text: text.clone(),
    };
    match local {
        "lpwstr" | "lpstr" | "bstr" => CustomValue::Text(text.clone()),
        "i1" | "i2" | "i4" | "i8" | "int" | "ui1" | "ui2" | "ui4" | "ui8" | "uint" => {
            trimmed.parse().map_or_else(|_| other(), CustomValue::Integer)
        }
        "r4" | "r8" | "decimal" => trimmed.parse().map_or_else(|_| other(), CustomValue::Number),
        "bool" => match trimmed.to_lowercase().as_str() {
            "true" | "1" => CustomValue::Bool(true),
            "false" | "0" => CustomValue::Bool(false),
            _ => other(),
        },
        "filetime" | "date" => CustomValue::Date(trimmed.to_owned()),
        _ => other(),
    }
}

/// The custom properties' part, where the package relates one it has.
///
/// # Errors
/// When the package's relationships are not XML.
pub fn custom_part(package: &Package) -> Result<Option<String>, OpcError> {
    package_part(package, REL_CUSTOM)
}

fn is_property(element: &Element) -> bool {
    element.name().is(Some(CUSTOM_NS), "property")
}

/// Every custom property, in the file's order (one without a name left out).
///
/// # Errors
/// When a part is not XML.
pub fn custom_properties(package: &Package) -> Result<Vec<CustomProperty>, OpcError> {
    let Some(part) = custom_part(package)? else {
        return Ok(Vec::new());
    };
    let Some(tree) = package.tree(&part)? else {
        return Ok(Vec::new());
    };
    let found: Vec<CustomProperty> = tree
        .root()
        .child_elements()
        .filter(|e| is_property(e))
        .filter_map(|node| {
            let name = node.attribute(None, "name").filter(|n| !n.is_empty())?;
            let value = node.child_elements().next().map_or_else(
                || CustomValue::Other {
                    kind: "empty".to_owned(),
                    text: String::new(),
                },
                |v| value_of(v),
            );
            Some(CustomProperty {
                name: name.to_owned(),
                value,
                linked: node.attribute(None, "linkTarget").map(str::to_owned),
            })
        })
        .collect();
    Ok(found)
}

/// `package` with an empty custom properties part, related from the package, and its name.
fn new_custom_part(package: &Package) -> Result<(Package, String), OpcError> {
    let part = if package.has_part("docProps/custom.xml") {
        unused_name(package, "docProps/custom{n}.xml")
    } else {
        "docProps/custom.xml".to_owned()
    };
    let xml = format!(r#"{DECLARATION}<Properties xmlns="{CUSTOM_NS}" xmlns:vt="{VT_NS}"/>"#);
    let made = package.with_bytes(&part, Arc::from(xml.into_bytes()));
    let made = with_override(&made, &part, CT_CUSTOM)?;
    Ok((with_relationship(&made, "", REL_CUSTOM, &part)?.0, part))
}

/// `package` with each custom property of `changes` set (a value) or removed (`None`), by
/// name as Office compares names (case aside): one there keeps its place and `pid`, a new
/// one goes last with the next `pid`; the part made (related from the package) where there
/// is none, and taken away with its last property. The caller checks names and values first.
///
/// # Errors
/// When a part is not XML.
pub fn with_custom(package: &Package, changes: &[(String, Option<CustomValue>)]) -> Result<Package, OpcError> {
    let (mut out, part) = match custom_part(package)? {
        Some(part) => (package.clone(), part),
        None if changes.iter().all(|(_, v)| v.is_none()) => return Ok(package.clone()),
        None => new_custom_part(package)?,
    };
    let tree = out.tree(&part)?.ok_or_else(|| OpcError::NoPart(part.clone()))?;
    let vt_prefix = tree
        .root()
        .namespaces()
        .iter()
        .find(|d| &*d.uri == VT_NS)
        .and_then(|d| d.prefix.as_deref().map(str::to_owned));
    let mut root = Owned::open(tree.root());
    let mut declared = vt_prefix.is_some();
    let vt_prefix = vt_prefix.unwrap_or_else(|| "vt".to_owned());
    for (name, value) in changes {
        let folded = name.to_lowercase();
        let found = (0..root.len()).find(|at| {
            root.read(*at).is_some_and(|e| {
                is_property(&e) && e.attribute(None, "name").is_some_and(|n| n.to_lowercase() == folded)
            })
        });
        let Some(value) = value else {
            if let Some(at) = found {
                root.remove_with_tail(at);
            }
            continue;
        };
        let (local, text) = value.written();
        let mut held = Owned::named(Some(&vt_prefix), local, Some(VT_NS));
        held.set_text(&text);
        match found.and_then(|at| root.at(at)) {
            Some(node) => {
                while !node.is_empty() {
                    node.remove(0);
                }
                node.push(held);
            }
            None => {
                let pid = (0..root.len())
                    .filter_map(|at| root.read(at))
                    .filter(|e| is_property(e))
                    .filter_map(|e| e.attribute(None, "pid").and_then(|p| p.parse::<u64>().ok()))
                    .max()
                    .unwrap_or(1)
                    + 1;
                let node = Owned::like(root.name(), "property")
                    .with_attr("fmtid", CUSTOM_FMTID)
                    .with_attr("pid", &pid.to_string())
                    .with_attr("name", name)
                    .with(held);
                root.push(node);
            }
        }
        if !declared {
            root.declare(&vt_prefix, VT_NS);
            declared = true;
        }
    }
    let empty = !(0..root.len()).filter_map(|at| root.read(at)).any(|e| is_property(&e));
    out = out.with_tree(&part, tree.with_root(Arc::new(root.close())))?;
    if empty {
        let ids: Vec<String> = out
            .relationships("")?
            .iter()
            .filter(|r| r.rel_type == REL_CUSTOM && r.target_part.as_deref() == Some(part.as_str()))
            .map(|r| r.id.clone())
            .collect();
        out = release(&out, "", &ids)?.package;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;
    use ooxml_zip::{Method, NewEntry, Writer};

    fn package() -> Package {
        let parts = [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#,
            ),
            (
                "docProps/core.xml",
                r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Stock</dc:title><dc:creator>Ann</dc:creator><cp:lastModifiedBy>Bo</cp:lastModifiedBy><dcterms:created xsi:type="dcterms:W3CDTF">2026-01-05T08:00:00Z</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">2026-02-01T09:30:00Z</dcterms:modified></cp:coreProperties>"#,
            ),
        ];
        let mut writer = Writer::new();
        for (name, data) in parts {
            let entry = NewEntry {
                name: name.to_owned(),
                method: Method::Deflated,
                dos_time: 0,
                dos_date: 0x21,
                external_attr: 0,
                create_system: 0,
            };
            writer.add(&entry, data.as_bytes()).unwrap();
        }
        Package::open(Arc::from(writer.finish(b"").unwrap()), &Limits::default()).unwrap()
    }

    fn text(package: &Package, part: &str) -> String {
        String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
    }

    #[test]
    fn core_properties_read_by_name_in_office_order() {
        let read = core_properties(&package()).unwrap();
        let names: Vec<&str> = read.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["title", "creator", "last_modified_by", "created", "modified"]);
        assert_eq!(read[3].1, "2026-01-05T08:00:00Z");
    }

    #[test]
    fn custom_properties_written_typed_kept_in_place_and_removed() {
        let given = vec![
            ("Run".to_owned(), Some(CustomValue::Integer(42))),
            ("Client".to_owned(), Some(CustomValue::Text("Acme".into()))),
            ("Ratio".to_owned(), Some(CustomValue::Number(0.5))),
            ("Final".to_owned(), Some(CustomValue::Bool(true))),
            (
                "Returned".to_owned(),
                Some(CustomValue::Date("2026-11-09T00:00:00Z".into())),
            ),
            ("Big".to_owned(), Some(CustomValue::Integer(1 << 40))),
        ];
        let out = with_custom(&package(), &given).unwrap();
        let xml = text(&out, "docProps/custom.xml");
        assert!(xml.contains(r#"<property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Run"><vt:i4>42</vt:i4></property>"#), "{xml}");
        assert!(
            xml.contains(r#"pid="7" name="Big"><vt:r8>1099511627776</vt:r8>"#),
            "{xml}"
        );
        assert!(
            xml.contains("<vt:bool>true</vt:bool>") && xml.contains("<vt:filetime>2026-11-09T00:00:00Z</vt:filetime>"),
            "{xml}"
        );
        assert!(text(&out, "[Content_Types].xml").contains(CT_CUSTOM));
        let read = custom_properties(&out).unwrap();
        assert_eq!(read[0].value, CustomValue::Integer(42));
        assert_eq!(read[2].value.kind(), "number");
        let changed = with_custom(&out, &[("run".to_owned(), Some(CustomValue::Text("x".into())))]).unwrap();
        assert!(text(&changed, "docProps/custom.xml").contains(r#"pid="2" name="Run"><vt:lpwstr>x</vt:lpwstr>"#));
        let names: Vec<(String, Option<CustomValue>)> = read.iter().map(|p| (p.name.clone(), None)).collect();
        let gone = with_custom(&out, &names).unwrap();
        assert!(!gone.has_part("docProps/custom.xml"));
        assert!(!text(&gone, "_rels/.rels").contains("custom-properties"));
    }
}
