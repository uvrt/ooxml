//! Owns: finding again the element a layout path names (docx2svg's `paths.resolve_path`):
//! the paths `crate::projection::reader::Steps` and the run, drawing and text-box readers write for what the
//! layout draws -- a paragraph's `w:body/w:tbl[1]/w:tr[2]/w:tc[1]/w:p[1]`, a text box's
//! `.../w:r[1]/wp:inline[1]/wps:txbx/w:txbxContent/w:p[1]`, a note's
//! `w:footnote[@w:id=2]/w:p[1]` -- with the element's place (child indexes from the root,
//! every node counted), which a part's ids are looked up by.
//!
//! The rules are docx2svg's: `name[k]` is the k-th child with that local name, whatever its
//! namespace, and a step's prefix is not its namespace (a public output format: the readers'
//! `Steps` count so and write `w:` for any element they count, `mc:AlternateContent`
//! included); `w:tr[k]`/`w:tc[k]` count through row- and cell-level containers (`w:sdt`'s
//! `w:sdtContent`, `w:customXml`); `wp:anchor[k]`/`wp:inline[k]` after a run are its k-th
//! floating and inline DrawingML object; a group's members count among the group's own
//! children; a step without an index is the first element of that name below (the root
//! itself as the first step); `label` (a list label) is its paragraph; `w:sectPr[k]` as
//! the first step of a main part the k-th section's.
//!
//! A part's ids ([`PartIds`]) find an indexed step among its block container's children
//! in O(log n) ([`resolve_in`]): a body's paragraphs are read one path after another, and
//! counting each one's siblings again would make reading every paragraph of a long body
//! quadratic.
//!
//! Names other than a step's own are matched in exactly their namespaces: the containers a
//! row or cell counts through, a section's `w:sectPr`, a note's `w:id`, a run's objects, a
//! drawing's frame and group.
//!
//! Must not: change the tree, or name what a path is drawn for (the part's ids do).

use crate::ids::PartIds;
use crate::projection::reader::drawing::{drawing_element, is_text_box_content, object_mark};
use crate::projection::reader::name_of;
use crate::projection::reader::runs::RUN_OBJECTS;
use crate::xmlread::{attr_in, local, Ns};
use ooxml_xml::{Element, Node};
use std::sync::Arc;

/// The child indexes of `parent`'s children named `name` (by local name), in order.
fn named<'a>(parent: &'a Element, name: &'a str) -> impl Iterator<Item = u32> + 'a {
    indexed(parent).filter(move |(_, c)| local(c) == name).map(|(j, _)| j)
}

/// One step of a path: its name (local), its 1-based index, a note's id; `prefixed` false
/// for a pseudo-step (`label`).
struct Step<'a> {
    prefixed: bool,
    name: &'a str,
    index: Option<usize>,
    note: Option<&'a str>,
}

fn step(text: &str) -> Option<Step<'_>> {
    let (prefixed, rest) = match text.split_once(':') {
        Some((prefix, rest)) if word(prefix) => (true, rest),
        Some(_) => return None,
        None => (false, text),
    };
    let (name, tail) = rest.split_once('[').map_or((rest, None), |(n, t)| (n, Some(t)));
    if !word(name) {
        return None;
    }
    let (mut index, mut note) = (None, None);
    if let Some(tail) = tail {
        let inner = tail.strip_suffix(']')?;
        if let Some(id) = inner.strip_prefix("@w:id=") {
            let digits = id.strip_prefix('-').unwrap_or(id);
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(())?;
            note = Some(id);
        } else {
            (!inner.is_empty() && inner.bytes().all(|b| b.is_ascii_digit())).then_some(())?;
            index = Some(inner.parse().ok()?);
        }
    }
    Some(Step {
        prefixed,
        name,
        index,
        note,
    })
}

fn word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// An element's child elements with their node indexes.
fn indexed(element: &Element) -> impl Iterator<Item = (u32, &Arc<Element>)> + '_ {
    element
        .children()
        .iter()
        .enumerate()
        .filter_map(|(k, node)| match node {
            Node::Element(e) => Some((u32::try_from(k).ok()?, e)),
            _ => None,
        })
}

/// The first descendant of `node` (not itself) named `name`, in document order, with its
/// child indexes below `node`.
fn first_below<'a>(node: &'a Element, name: &str) -> Option<(&'a Arc<Element>, Vec<u32>)> {
    for (k, child) in indexed(node) {
        if local(child) == name {
            return Some((child, vec![k]));
        }
        if let Some((found, mut below)) = first_below(child, name) {
            below.insert(0, k);
            return Some((found, below));
        }
    }
    None
}

/// `parent`'s `w:tr` or `w:tc` children, those inside a `w:sdt`'s `w:sdtContent` or a
/// `w:customXml` too, each with its child indexes below `parent` (`row_level`).
fn row_level<'a>(parent: &'a Element, name: &str, at: &[u32], out: &mut Vec<(&'a Arc<Element>, Vec<u32>)>) {
    for (k, node) in indexed(parent) {
        let mut here = at.to_vec();
        here.push(k);
        if !Ns::W.holds(node.name().namespace()) {
            continue;
        }
        match local(node) {
            n if n == name => out.push((node, here)),
            "sdt" => {
                if let Some((j, content)) = indexed(node).find(|(_, c)| Ns::W.named(c, "sdtContent")) {
                    here.push(j);
                    row_level(content, name, &here, out);
                }
            }
            "customXml" => row_level(node, name, &here, out),
            _ => {}
        }
    }
}

/// A run's floating (`anchor`) or inline (`inline`) DrawingML objects, in order, each the
/// `wp:anchor` or `wp:inline` element with its place (child indexes below the run)
/// (`_anchors`, `_inlines`). By place: two equal objects may be one node of the parsed tree.
fn run_drawings<'a>(run: &'a Element, name: &str) -> Vec<(Vec<u32>, &'a Element)> {
    indexed(run)
        .filter(|(_, node)| RUN_OBJECTS.contains(&name_of(node)))
        .filter_map(|(k, node)| {
            let (mut place, drawing) = drawing_place(node)?;
            let wanted = match name {
                "anchor" => "anchor",
                _ if object_mark(node).starts_with("drawing:") => "inline",
                _ => return None,
            };
            let (j, frame) = indexed(drawing).find(|(_, c)| Ns::WP.named(c, wanted))?;
            place.insert(0, k);
            place.push(j);
            Some((place, &**frame))
        })
        .collect()
}

/// The `w:drawing` a run's object is ([`drawing_element`]), with its place below the object.
fn drawing_place(node: &Element) -> Option<(Vec<u32>, &Element)> {
    if Ns::W.named(node, "drawing") {
        return Some((Vec::new(), node));
    }
    if crate::mc::is_alternate(node) {
        let b = crate::mc::chosen_at(node)?;
        let branch = node.children().get(b)?.as_element()?;
        let (d, drawing) = indexed(branch).find(|(_, c)| Ns::W.named(c, "drawing"))?;
        return Some((vec![u32::try_from(b).ok()?, d], &**drawing));
    }
    None
}

/// Where a drawing's group members are counted: the group an anchor or inline drawing
/// shows, else the node itself (`_members`).
fn members(node: &Element) -> Option<(&Arc<Element>, Vec<u32>)> {
    if !(Ns::WP.named(node, "anchor") || Ns::WP.named(node, "inline")) {
        return None;
    }
    let (g, graphic) = indexed(node).find(|(_, c)| Ns::A.named(c, "graphic"))?;
    let (d, data) = indexed(graphic).find(|(_, c)| Ns::A.named(c, "graphicData"))?;
    let (c, content) = indexed(data).next()?;
    (Ns::WPG.named(content, "wgp") || Ns::WPG.named(content, "grpSp")).then(|| (content, vec![g, d, c]))
}

/// Every section's `w:sectPr` of a main part's `root`, in document order: each
/// paragraph's (`w:pPr/w:sectPr`), then the body's own (`_sections`).
fn sections(root: &Element) -> Vec<(&Arc<Element>, Vec<u32>)> {
    fn walk<'a>(node: &'a Element, at: &mut Vec<u32>, out: &mut Vec<(&'a Arc<Element>, Vec<u32>)>) {
        for (k, child) in indexed(node) {
            at.push(k);
            if Ns::W.named(node, "pPr") && Ns::W.named(child, "sectPr") {
                out.push((child, at.clone()));
            }
            walk(child, at, out);
            at.pop();
        }
    }
    let mut out = Vec::new();
    walk(root, &mut Vec::new(), &mut out);
    if let Some((b, body)) = indexed(root).find(|(_, c)| Ns::W.named(c, "body")) {
        if let Some((s, last)) = indexed(body).find(|(_, c)| Ns::W.named(c, "sectPr")) {
            out.push((last, vec![b, s]));
        }
    }
    out
}

/// The element `path` names in the part whose root element is `root`, with its place
/// (child indexes from `root`, every node counted); `None` for a path the part does not
/// hold (an edited tree, a synthetic step such as Word's own footnote separator).
#[must_use]
pub fn resolve_path<'a>(root: &'a Arc<Element>, path: &str) -> Option<(&'a Arc<Element>, Vec<u32>)> {
    let place = resolve_within(root, path, None)?;
    Some((descend(root, &place)?, place))
}

/// The place (child indexes from `root`) of the element `path` names below `root`: a path
/// a reader wrote relative to an element (a text box's blocks', below their paragraph).
#[must_use]
pub fn place_below_path(root: &Element, path: &str) -> Option<Vec<u32>> {
    resolve_within(root, path, None)
}

/// [`resolve_path`] in the story part whose root is `root` and whose ids are `ids`: an
/// indexed step among the part's block container's children found from the ids' counts.
#[must_use]
pub fn resolve_in<'a>(root: &'a Arc<Element>, path: &str, ids: &PartIds) -> Option<(&'a Arc<Element>, Vec<u32>)> {
    let place = resolve_within(root, path, Some(ids))?;
    Some((descend(root, &place)?, place))
}

fn resolve_within(root: &Element, path: &str, ids: Option<&PartIds>) -> Option<Vec<u32>> {
    if path.is_empty() {
        return None;
    }
    let steps: Vec<Step<'_>> = path.split('/').map(step).collect::<Option<_>>()?;
    let mut node = root;
    let mut place: Vec<u32> = Vec::new();
    for (number, step) in steps.iter().enumerate() {
        if !step.prefixed {
            if step.name == "label" && Ns::W.named(node, "p") {
                continue;
            }
            return None;
        }
        let (next, below): (&Element, Vec<u32>) =
            if number == 0 && step.name == "sectPr" && Ns::W.named(root, "document") {
                let k = step.index?;
                let (found, at) = sections(root).into_iter().nth(k.checked_sub(1)?)?;
                (found, at)
            } else if let Some(id) = step.note {
                indexed(node)
                    .find(|(_, c)| local(c) == step.name && attr_in(c, Some(Ns::W), "id") == Some(id))
                    .map(|(k, c)| (&**c, vec![k]))?
            } else if let Some(k) = step.index {
                let k = k.checked_sub(1)?;
                match step.name {
                    "tr" | "tc" => {
                        let mut found = Vec::new();
                        row_level(node, step.name, &[], &mut found);
                        let (found, at) = found.into_iter().nth(k)?;
                        (found, at)
                    }
                    "anchor" | "inline" if Ns::W.named(node, "r") => {
                        let (at, wanted) = run_drawings(node, step.name).into_iter().nth(k)?;
                        (wanted, at)
                    }
                    _ => {
                        let (base, mut at): (&Element, Vec<u32>) =
                            members(node).map_or((node, Vec::new()), |(g, at)| (&**g, at));
                        let container = ids.filter(|ids| at.is_empty() && place == ids.container());
                        // By local name, whatever the namespace, and not by the step's prefix: the
                        // readers' `Steps` write `w:` for every element they count,
                        // `mc:AlternateContent` included, and the path format is public (main's
                        // ruling, PJ3: no format change).
                        let j = match container {
                            Some(ids) => u32::try_from(ids.container_child(step.name, k + 1)?).ok()?,
                            None => named(base, step.name).nth(k)?,
                        };
                        let found = base.children().get(j as usize)?.as_element()?;
                        at.push(j);
                        (found, at)
                    }
                }
            } else {
                if number == 0 && local(node) == step.name {
                    continue;
                }
                let (found, at) = first_below(node, step.name)?;
                (found, at)
            };
        node = next;
        place.extend(below);
    }
    Some(place)
}

/// The path a text box's content (`w:txbxContent`) at `below` (child indexes) under the
/// paragraph `paragraph` is read at, relative to the paragraph, as the run and drawing
/// readers write it and [`resolve_path`] finds it again: the paragraph-level containers'
/// steps down to the run, the run's object (`wp:anchor[k]`/`wp:inline[k]` among the run's
/// DrawingML objects, or a VML object's own steps), a group's members, and the content
/// (`wps:txbx/w:txbxContent`, `v:textbox/w:txbxContent`). `None` where `below` is not such a
/// content.
#[must_use]
pub fn text_box_path(paragraph: &Element, below: &[u32]) -> Option<String> {
    let mut steps: Vec<String> = Vec::new();
    let (mut node, mut at) = (paragraph, below);
    // the paragraph-level containers, down to the run
    let run = loop {
        let (child, k, rest) = next(node, at)?;
        let name = local(child);
        steps.push(format!("w:{name}[{}]", same_before(node, k, name)));
        (node, at) = (child, rest);
        if name == "r" {
            break child;
        }
        if name == "sdt" {
            let (content, _, rest) = next(node, at).filter(|(c, ..)| Ns::W.named(c, "sdtContent"))?;
            steps.push("w:sdtContent[1]".to_owned());
            (node, at) = (content, rest);
        }
    };
    let in_run = at;
    let (object, k, mut at) = next(run, at)?;
    if !RUN_OBJECTS.contains(&name_of(object)) {
        return None;
    }
    if drawing_element(object).is_some() {
        // down to the drawing's wp:anchor or wp:inline
        let mut frame = object;
        while !(Ns::WP.named(frame, "anchor") || Ns::WP.named(frame, "inline")) {
            (frame, _, at) = next(frame, at)?;
        }
        let kind = local(frame);
        let frame_place = in_run.get(..in_run.len() - at.len())?;
        let n = run_drawings(run, kind).iter().position(|(p, _)| p == frame_place)? + 1;
        steps.push(format!("wp:{kind}[{n}]"));
        let (graphic, _, rest) = next(frame, at).filter(|(c, ..)| Ns::A.named(c, "graphic"))?;
        let (data, _, rest) = next(graphic, rest).filter(|(c, ..)| Ns::A.named(c, "graphicData"))?;
        let (mut content, _, mut rest) = next(data, rest)?;
        loop {
            let ns = content.name().namespace();
            match local(content) {
                "wsp" if Ns::WPS.holds(ns) => {
                    let (txbx, _, rest) = next(content, rest).filter(|(c, ..)| Ns::WPS.named(c, "txbx"))?;
                    next(txbx, rest).filter(|(c, _, rest)| is_text_box_content(c) && rest.is_empty())?;
                    steps.push("wps:txbx/w:txbxContent".to_owned());
                    return Some(steps.join("/"));
                }
                "graphicFrame" if Ns::WPG.holds(ns) => {
                    let (graphic, _, inner) = next(content, rest).filter(|(c, ..)| Ns::A.named(c, "graphic"))?;
                    let (data, _, inner) = next(graphic, inner).filter(|(c, ..)| Ns::A.named(c, "graphicData"))?;
                    (content, _, rest) = next(data, inner)?;
                }
                "wgp" | "grpSp" if Ns::WPG.holds(ns) => {
                    let (member, j, inner) = next(content, rest)?;
                    let name = local(member);
                    let member_ns = member.name().namespace();
                    let prefix = match name {
                        "wsp" if Ns::WPS.holds(member_ns) => "wps",
                        "pic" if Ns::PIC.holds(member_ns) => "pic",
                        "grpSp" | "graphicFrame" if Ns::WPG.holds(member_ns) => "wpg",
                        _ => return None,
                    };
                    steps.push(format!("{prefix}:{name}[{}]", same_before(content, j, name)));
                    (content, rest) = (member, inner);
                }
                _ => return None,
            }
        }
    }
    // a VML object: its own steps, its shape's, then the text box's
    let name = name_of(object);
    let prefix = if name == "AlternateContent" { "mc" } else { "w" };
    let (place, shape, inner) = crate::projection::reader::vml::vml_shape_at(object)?;
    let below_shape = at.strip_prefix(place.as_slice())?;
    let (textbox, _, rest) = next(shape, below_shape).filter(|(c, ..)| Ns::VML.named(c, "textbox"))?;
    next(textbox, rest).filter(|(c, _, rest)| is_text_box_content(c) && rest.is_empty())?;
    steps.push(format!(
        "{prefix}:{name}[{}]/{inner}/v:textbox/w:txbxContent",
        same_before(run, k, name)
    ));
    Some(steps.join("/"))
}

/// `node`'s child element at the first index of `at`, that index, and the rest of `at`.
fn next<'a, 'p>(node: &'a Element, at: &'p [u32]) -> Option<(&'a Element, u32, &'p [u32])> {
    let (&k, rest) = at.split_first()?;
    Some((node.children().get(k as usize)?.as_element()?, k, rest))
}

/// The 1-based count, among `parent`'s child elements up to the one at index `k`, of those
/// named `name` (by local name): a reader's step index.
fn same_before(parent: &Element, k: u32, name: &str) -> usize {
    indexed(parent)
        .take_while(|(j, _)| *j <= k)
        .filter(|(_, c)| local(c) == name)
        .count()
}

/// The element at child indexes `at` below `node`.
fn descend<'a>(mut node: &'a Arc<Element>, at: &[u32]) -> Option<&'a Arc<Element>> {
    for k in at {
        node = match node.children().get(*k as usize)? {
            Node::Element(e) => e,
            _ => return None,
        };
    }
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::resolve_path;
    use ooxml_base::XmlLimits;
    use ooxml_xml::Element;
    use std::sync::Arc;

    const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;

    fn parse(xml: &str) -> Arc<Element> {
        let tree = ooxml_xml::parse(xml.as_bytes(), &XmlLimits::default()).unwrap_or_else(|e| panic!("{e}"));
        Arc::clone(tree.root())
    }

    fn root(body: &str) -> Arc<Element> {
        let xml = format!("<w:document {NS}><w:body>{body}</w:body></w:document>");
        parse(&xml)
    }

    /// Every text node below `found`, in order.
    fn text_of(found: &Element) -> String {
        found
            .children()
            .iter()
            .map(|node| match node {
                ooxml_xml::Node::Text(t) => t.to_string(),
                ooxml_xml::Node::Element(e) => text_of(e),
                _ => String::new(),
            })
            .collect()
    }

    const BOX: &str =
        "<a:graphic><a:graphicData><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>one</w:t></w:r></w:p>\
        <w:p><w:r><w:t>two</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic>";

    #[test]
    fn a_text_box_paragraph_in_a_cell() {
        let doc = root(&format!(
            "<w:p/><w:tbl><w:sdt><w:sdtContent><w:tr><w:tc><w:p><w:r><w:drawing><wp:anchor>{BOX}</wp:anchor></w:drawing>\
             <mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing><wp:inline><wp:extent cx=\"1\" cy=\"1\"/>{BOX}</wp:inline>\
             </w:drawing></mc:Choice></mc:AlternateContent></w:r></w:p></w:tc></w:tr></w:sdtContent></w:sdt></w:tbl>"
        ));
        let cell = "w:body/w:tbl[1]/w:tr[1]/w:tc[1]/w:p[1]/w:r[1]";
        let (found, place) =
            resolve_path(&doc, &format!("{cell}/wp:anchor[1]/wps:txbx/w:txbxContent/w:p[2]")).expect("found");
        assert_eq!(text_of(found), "two");
        assert_eq!(place.len(), 16, "{place:?}");
        let (found, _) =
            resolve_path(&doc, &format!("{cell}/wp:inline[1]/wps:txbx/w:txbxContent/w:p[1]")).expect("found");
        assert_eq!(text_of(found), "one");
        assert!(resolve_path(&doc, &format!("{cell}/wp:inline[2]/wps:txbx/w:txbxContent/w:p[1]")).is_none());
        let (found, place) = resolve_path(&doc, "w:body/w:p[1]/label").expect("found");
        assert_eq!((found.name().local(), place), ("p", vec![0, 0]));
    }

    /// Two drawings of the same XML in one run (one node under ooxml-xml's `share-all`):
    /// the second's text box is found, and named, as the second.
    #[test]
    fn of_two_equal_drawings_in_a_run_the_second_is_the_second() {
        let drawing = format!("<w:drawing><wp:anchor>{BOX}</wp:anchor></w:drawing>");
        let doc = root(&format!("<w:p><w:r>{drawing}{drawing}</w:r></w:p>"));
        let paragraph = doc.child_elements().next().unwrap().child_elements().next().unwrap();
        let run = paragraph.child_elements().next().unwrap();
        let drawings: Vec<_> = run.child_elements().collect();
        assert!(Arc::ptr_eq(drawings[0], drawings[1]), "one node (share-all)");
        let path = "w:body/w:p[1]/w:r[1]/wp:anchor[2]/wps:txbx/w:txbxContent/w:p[2]";
        let (found, place) = resolve_path(&doc, path).expect("found");
        assert_eq!(text_of(found), "two");
        assert_eq!(place[..4], [0, 0, 0, 1], "below the second drawing: {place:?}");
        // the second's content, below the paragraph: run, drawing, anchor, graphic, data,
        // shape, text box, content
        let below = [0, 1, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            super::text_box_path(paragraph, &below).as_deref(),
            Some("w:r[1]/wp:anchor[2]/wps:txbx/w:txbxContent")
        );
    }

    /// Two VML shapes of the same XML in one `w:pict` (one node under `share-all`): the
    /// readers read the first, so only its text box has a path.
    #[test]
    fn of_two_equal_vml_shapes_only_the_first_s_text_box_is_named() {
        let shape = r#"<v:shape style="width:10pt;height:10pt"><v:textbox><w:txbxContent><w:p/></w:txbxContent></v:textbox></v:shape>"#;
        let xml = format!(
            r#"<w:document {NS} xmlns:v="urn:schemas-microsoft-com:vml"><w:body><w:p><w:r><w:pict>{shape}{shape}</w:pict></w:r></w:p></w:body></w:document>"#
        );
        let doc = parse(&xml);
        let paragraph = doc.child_elements().next().unwrap().child_elements().next().unwrap();
        let pict = paragraph
            .child_elements()
            .next()
            .unwrap()
            .child_elements()
            .next()
            .unwrap();
        let shapes: Vec<_> = pict.child_elements().collect();
        assert!(Arc::ptr_eq(shapes[0], shapes[1]), "one node (share-all)");
        assert_eq!(
            super::text_box_path(paragraph, &[0, 0, 0, 0, 0]).as_deref(),
            Some("w:r[1]/w:pict[1]/v:shape[1]/v:textbox/w:txbxContent")
        );
        assert_eq!(super::text_box_path(paragraph, &[0, 0, 1, 0, 0]), None);
    }

    #[test]
    fn a_step_counts_by_local_name_whatever_its_namespace() {
        // the readers' Steps count so, and write `w:` for any element they count
        let doc = root(r#"<x:p xmlns:x="urn:other"/><w:p><w:r><w:t>two</w:t></w:r></w:p>"#);
        assert_eq!(resolve_path(&doc, "w:body/w:p[1]").map(|(_, at)| at), Some(vec![0, 0]));
        let (found, place) = resolve_path(&doc, "w:body/w:p[2]").expect("found");
        assert_eq!((text_of(found).as_str(), place), ("two", vec![0, 1]));
    }

    #[test]
    fn a_strict_text_box_as_word_writes_it() {
        // Word's strict: the shape in strict's `wp:`, its content `wne:txbxContent`
        // (strict-drawings-word.json)
        let xml = r#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main" xmlns:wp="http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing" xmlns:a="http://purl.oclc.org/ooxml/drawingml/main" xmlns:wne="http://schemas.microsoft.com/office/word/2006/wordml"><w:body><w:p><w:r><w:drawing><wp:anchor><a:graphic><a:graphicData><wp:wsp><wp:txbx><wne:txbxContent><w:p><w:r><w:t>boxed</w:t></w:r></w:p></wne:txbxContent></wp:txbx></wp:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p></w:body></w:document>"#;
        let doc = parse(xml);
        let path = "w:body/w:p[1]/w:r[1]/wp:anchor[1]/wps:txbx/w:txbxContent/w:p[1]";
        let (found, place) = resolve_path(&doc, path).expect("found");
        assert_eq!(text_of(found), "boxed");
        let paragraph = doc.child_elements().next().unwrap().child_elements().next().unwrap();
        let content = &place[2..place.len() - 1];
        assert_eq!(
            super::text_box_path(paragraph, content).as_deref(),
            Some("w:r[1]/wp:anchor[1]/wps:txbx/w:txbxContent")
        );
    }

    #[test]
    fn a_note_by_its_id() {
        let xml = format!(
            "<w:footnotes {NS}><w:footnote w:id=\"-1\"/><w:footnote w:id=\"2\"><w:p><w:r><w:t>n</w:t></w:r></w:p>\
             </w:footnote></w:footnotes>"
        );
        let notes = parse(&xml);
        let (found, place) = resolve_path(&notes, "w:footnote[@w:id=2]/w:p[1]").expect("found");
        assert_eq!((text_of(found).as_str(), place), ("n", vec![1, 0]));
        assert!(resolve_path(&notes, "w:footnotes/separator").is_none());
    }

    #[test]
    fn a_long_body_s_paths_are_found_by_its_ids_as_by_counting() {
        let paragraphs: String = (0..150)
            .map(|k| {
                if k % 7 == 0 {
                    "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>".to_owned()
                } else {
                    format!("<w:p><w:r><w:t>{k}</w:t></w:r></w:p>")
                }
            })
            .collect();
        let doc = parse(&format!(
            "<w:document {NS}><w:body>{paragraphs}<w:sectPr/></w:body></w:document>"
        ));
        let ids = crate::ids::PartIds::new("body", &doc);
        for k in 1..=140 {
            for path in [
                format!("w:body/w:p[{k}]"),
                format!("w:body/w:p[{k}]/w:r[1]"),
                format!("w:body/w:tbl[{}]/w:tr[1]/w:tc[1]/w:p[1]", 1 + k % 22),
            ] {
                let indexed = super::resolve_in(&doc, &path, &ids).map(|(e, at)| (Arc::as_ptr(e), at));
                let counted = resolve_path(&doc, &path).map(|(e, at)| (Arc::as_ptr(e), at));
                assert_eq!(indexed, counted, "{path}");
            }
        }
        assert!(super::resolve_in(&doc, "w:body/w:p[200]", &ids).is_none());
    }
}
