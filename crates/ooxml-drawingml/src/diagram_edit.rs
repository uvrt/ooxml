//! Owns: a SmartArt diagram's data model changed as an editor changes it (ooxml-edit 0.1's
//! `charts/diagram.py`: `Diagram.set_text`, `add_node` and `remove_node`), and what the change
//! does to the cached drawing (`dsp:drawing`) beside it:
//! - a node's text rewritten with its formatting kept ([`crate::text_edit`]), and a
//!   placeholder's flag cleared once it holds text;
//! - a node added under a parent (the top level by default), last among its siblings and made
//!   like the last of them, with its two transitions and its connection, under model ids made
//!   from the edit ([`new_model_id`]: the same edits give the same bytes);
//! - a node removed with everything under it, their transitions, connections and presentation
//!   points, its later siblings moved up;
//! - the cached drawing patched where a text edit can be shown exactly -- the drawing shape
//!   that presents the node (its `presOf` connection) holds, verifiably, the texts of the
//!   nodes it presents in their `destOrd` order -- and otherwise dropped: the data model's
//!   `dataModelExt` taken out, and the relationship said ([`Drawing::Dropped`]) for the
//!   holder to release. An added or removed node moves the layout, so it always drops it.
//!   PowerPoint lays every diagram out again from its data model when it opens a deck
//!   (measured by 0.1), so a dropped drawing comes back.
//!
//! The edits return the parts' new roots and what became of the drawing; they never touch
//! a package.
//!
//! Must not: lay a diagram out, find its parts in a package, or word a refusal for a tool.

use crate::diagram::{diagram_nodes, DiagramNode, MAX_DEPTH};
use crate::read::text::paragraph_text;
use crate::text_edit::{replace_body_text, rewrite_body, NewText, A};
use ooxml_base::pystr::py_int;
use ooxml_base::uuid::{braced_upper, uuid5};
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::{Element, Node};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The namespace of the model ids an edit makes (0.1's `_MODEL_IDS`, a `uuid5` namespace):
/// `2f0c6a8e-5b1d-4e57-9a3c-7d41b8e2c905`.
const MODEL_IDS: [u8; 16] = [
    0x2f, 0x0c, 0x6a, 0x8e, 0x5b, 0x1d, 0x4e, 0x57, 0x9a, 0x3c, 0x7d, 0x41, 0xb8, 0xe2, 0xc9, 0x05,
];
/// The cached drawing's namespace (`dsp:`), which `dsp:dataModelExt` is in too.
const DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";

/// A diagram as an edit is handed it.
#[derive(Debug, Clone, Copy)]
pub struct Diagram<'a> {
    /// The data model part's root (`dgm:dataModel`).
    pub model: &'a Element,
    /// The cached drawing's root (`dsp:drawing`), where the data model names one
    /// ([`drawing_relationship`]) and the holder has it.
    pub drawing: Option<&'a Element>,
    /// The language new empty text is marked with (`a:endParaRPr@lang`).
    pub language: &'a str,
}

/// What an edit did to the cached drawing.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawing {
    /// Left as it was: there is none, or the edit did not change what it shows.
    Kept,
    /// Rewritten to show the edit exactly: its new root.
    Patched(Element),
    /// Dropped: the data model no longer names it, and the holder's relationship with this
    /// id is to be released (with the part, where nothing else uses it).
    Dropped(String),
}

/// A diagram after an edit.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramEdit {
    /// The data model's new root.
    pub model: Element,
    /// What became of the cached drawing.
    pub drawing: Drawing,
}

/// Why an edit cannot be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiagramError {
    /// The data model has no document point to put a top-level node under.
    #[error("the data model has no document point")]
    NoDocument,
    /// The node is not in the data model.
    #[error("no node {0:?}")]
    NoNode(Option<String>),
    /// Removing the node would leave no node.
    #[error("a diagram keeps at least one node")]
    LastNode,
    /// The nodes nest deeper than [`MAX_DEPTH`].
    #[error("the diagram's nodes nest too deep")]
    TooDeep,
}

/// The relationship id (of the part holding the diagram) under which the data model names
/// its cached drawing: its `dgm:extLst`'s `dsp:dataModelExt@relId`.
#[must_use]
pub fn drawing_relationship(model: &Element) -> Option<&str> {
    child(model, "extLst")?
        .child_elements()
        .filter(|e| local(e) == "ext")
        .find_map(|ext| {
            child(ext, "dataModelExt")
                .and_then(|d| attr(d, "relId"))
                .filter(|id| !id.is_empty())
        })
}

/// A braced GUID for a new point or connection: from `seed` (`uuid5` in [`MODEL_IDS`]), the
/// first not in `taken` (0.1's `new_model_id` with a seed).
#[must_use]
pub fn new_model_id(seed: &str, taken: &HashSet<String>) -> String {
    (0usize..)
        .map(|counter| braced_upper(&uuid5(&MODEL_IDS, &format!("{seed}:{counter}"))))
        .find(|id| !taken.contains(id))
        .unwrap_or_default()
}

/// A point that carries text: one of type `node` or `asst` (no type, or an empty one, is a
/// node).
fn is_text_point(point: &Element) -> bool {
    matches!(
        attr(point, "type").filter(|t| !t.is_empty()).unwrap_or("node"),
        "node" | "asst"
    )
}

/// A connection from a parent to a child: of type `parOf`, or of none.
fn is_parent_of(cxn: &Element) -> bool {
    matches!(attr(cxn, "type"), None | Some("parOf"))
}

/// A connection's order `name` (`srcOrd`, `destOrd`): 0 where it is missing or not a number.
fn order(cxn: &Element, name: &str) -> i64 {
    attr(cxn, name).map_or(Some(0), py_int).unwrap_or(0)
}

/// A point's text: its `dgm:t`'s paragraphs, one per line.
fn point_text(point: &Element) -> String {
    child(point, "t").map_or_else(String::new, |t| {
        children(t, "p").map(paragraph_text).collect::<Vec<_>>().join("\n")
    })
}

/// The places of `parent`'s element children named `name` (local), with the children.
fn placed<'e>(parent: &'e Element, name: &'e str) -> impl Iterator<Item = (usize, &'e Element)> + 'e {
    parent
        .children()
        .iter()
        .enumerate()
        .filter_map(move |(at, n)| n.as_element().filter(|e| local(e) == name).map(|e| (at, &**e)))
}

/// The data model, indexed as 0.1's `DiagramModel` indexes it.
struct Model<'m> {
    root: &'m Element,
    /// `dgm:ptLst`'s place in the root, and its points with their places in it.
    points_list: Option<(usize, &'m Element)>,
    points: Vec<(usize, &'m Element)>,
    /// Each model id, in the order first met, and the last point holding it (a dictionary).
    ids: Vec<Option<&'m str>>,
    by_id: HashMap<Option<&'m str>, usize>,
    /// `dgm:cxnLst`'s place in the root, and its connections with their places in it.
    cxn_list: Option<(usize, &'m Element)>,
    cxns: Vec<(usize, &'m Element)>,
}

impl<'m> Model<'m> {
    fn of(root: &'m Element) -> Model<'m> {
        let points_list = placed(root, "ptLst").next();
        let points: Vec<(usize, &Element)> = points_list.map(|(_, l)| placed(l, "pt").collect()).unwrap_or_default();
        let mut ids = Vec::new();
        let mut by_id = HashMap::new();
        for (k, (_, point)) in points.iter().enumerate() {
            let id = attr(point, "modelId");
            if by_id.insert(id, k).is_none() {
                ids.push(id);
            }
        }
        let cxn_list = placed(root, "cxnLst").next();
        let cxns = cxn_list.map(|(_, l)| placed(l, "cxn").collect()).unwrap_or_default();
        Model {
            root,
            points_list,
            points,
            ids,
            by_id,
            cxn_list,
            cxns,
        }
    }

    /// The point holding `id` (the last, as a dictionary keeps it), with its place.
    fn point(&self, id: Option<&str>) -> Option<(usize, &'m Element)> {
        self.by_id.get(&id).and_then(|&k| self.points.get(k)).copied()
    }

    /// The document point: the first of the dictionary's points of type `doc`.
    fn document(&self) -> Option<&'m Element> {
        self.ids
            .iter()
            .filter_map(|id| self.point(*id))
            .map(|(_, p)| p)
            .find(|p| attr(p, "type") == Some("doc"))
    }

    /// `(connection's index in cxns, child point)` under `id`, in `srcOrd` order.
    fn children(&self, id: Option<&str>) -> Vec<(usize, &'m Element)> {
        let mut found: Vec<(usize, &Element)> = self
            .cxns
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| is_parent_of(c) && attr(c, "srcId") == id)
            .filter_map(|(k, (_, c))| {
                let (_, point) = self.point(attr(c, "destId"))?;
                is_text_point(point).then_some((k, point))
            })
            .collect();
        found.sort_by_key(|(k, _)| self.cxns.get(*k).map_or(0, |(_, c)| order(c, "srcOrd")));
        found
    }

    /// The first parent connection to `id`.
    fn connection_to(&self, id: Option<&str>) -> Option<&'m Element> {
        self.cxns
            .iter()
            .map(|(_, c)| *c)
            .find(|c| is_parent_of(c) && attr(c, "destId") == id)
    }

    /// How many nodes are under `id`, each counted as often as it is reached (0.1's
    /// `descendants`).
    fn descendants(&self, id: Option<&str>, depth: usize) -> Result<usize, DiagramError> {
        if depth >= MAX_DEPTH {
            return Err(DiagramError::TooDeep);
        }
        let mut count = 0;
        for (_, point) in self.children(id) {
            count += 1 + self.descendants(attr(point, "modelId"), depth + 1)?;
        }
        Ok(count)
    }

    /// Every model id in the part (0.1's `taken`: the `modelId` of every element).
    fn taken(&self) -> HashSet<String> {
        fn walk(element: &Element, out: &mut HashSet<String>) {
            if let Some(id) = attr(element, "modelId") {
                out.insert(id.to_owned());
            }
            for child in element.child_elements() {
                walk(child, out);
            }
        }
        let mut out = HashSet::new();
        walk(self.root, &mut out);
        out
    }

    /// Each model id's text (0.1's `old`: the dictionary's points).
    fn texts(&self) -> HashMap<Option<&'m str>, String> {
        self.ids
            .iter()
            .filter_map(|id| self.point(*id).map(|(_, p)| (*id, point_text(p))))
            .collect()
    }
}

/// How a new element of DrawingML's main namespace is named in `root`: with the prefix the
/// part declares for it (`a`, as every part Office writes does).
fn a_named(root: &Element, name: &str) -> Owned {
    let prefix = root
        .namespaces()
        .iter()
        .find(|d| &*d.uri == A)
        .and_then(|d| d.prefix.as_deref().map(str::to_owned))
        .unwrap_or_else(|| "a".to_owned());
    Owned::named(Some(&prefix), name, Some(A))
}

/// `_empty_text`: a `dgm:t` holding one empty paragraph marked with `language`.
fn empty_text(root: &Element, dgm: &ooxml_xml::Name, language: &str) -> Owned {
    let paragraph = a_named(root, "p").with(a_named(root, "endParaRPr").with_attr("lang", language));
    Owned::like(dgm, "t")
        .with(a_named(root, "bodyPr"))
        .with(a_named(root, "lstStyle"))
        .with(paragraph)
}

impl Diagram<'_> {
    /// A node's text (`\n` between paragraphs), its formatting kept; `None` where it already
    /// has that text (0.1's `set_text`).
    ///
    /// # Errors
    /// [`DiagramError::NoNode`] where the node is not in the data model.
    pub fn set_text(&self, node: &DiagramNode, text: &str) -> Result<Option<DiagramEdit>, DiagramError> {
        self.rewrite(node, &NewText::Plain(text))
    }

    /// [`Self::set_text`] with what `new`, no text spec, makes of the node's text.
    ///
    /// # Errors
    /// As [`Self::set_text`].
    pub fn rewrite(&self, node: &DiagramNode, new: &NewText<'_>) -> Result<Option<DiagramEdit>, DiagramError> {
        let (NewText::Plain(text) | NewText::Replaced(text, _)) = *new else {
            return Ok(None);
        };
        let model = Model::of(self.model);
        let id = node.id.as_deref();
        let (Some((list_at, _)), Some((point_at, point))) = (model.points_list, model.point(id)) else {
            return Err(DiagramError::NoNode(node.id.clone()));
        };
        if point_text(point) == text {
            return Ok(None);
        }
        let old = model.texts();
        let mut root = Owned::open(self.model);
        if let Some(list) = root.at(list_at) {
            let dgm = std::sync::Arc::clone(list.name());
            if let Some(point) = list.at(point_at) {
                let body = match point.place("t") {
                    Some(at) => {
                        let body = point.read(at).map(|b| rewrite_body(&b, new).body);
                        if let Some(body) = body {
                            point.remove(at);
                            point.insert(at, Owned::open(&body));
                        }
                        None
                    }
                    None => Some(replace_body_text(
                        &empty_text(self.model, &dgm, self.language).close(),
                        text,
                    )),
                };
                if let Some(body) = body {
                    point.insert_ordered(Some(schema::DIAGRAM_POINT), Owned::open(&body));
                }
                if !text.is_empty() && point.read_child("prSet").is_some_and(|p| attr(&p, "phldr").is_some()) {
                    if let Some(properties) = point.child("prSet") {
                        properties.remove_attr("phldr");
                    }
                }
            }
        }
        let drawing = match (drawing_relationship(self.model), self.drawing) {
            (None, _) => Drawing::Kept,
            (Some(relationship), drawing) => match drawing.and_then(|d| patched(d, &model, id, &old, new)) {
                Some(patched) => Drawing::Patched(patched),
                None => dropped(&mut root, relationship),
            },
        };
        Ok(Some(DiagramEdit {
            model: root.close(),
            drawing,
        }))
    }

    /// A new node with `text` under `parent` (the top level where it is `None`), last among
    /// its siblings and formatted like the last of them (0.1's `add_node`). The layout
    /// moves, so the cached drawing is dropped.
    ///
    /// # Errors
    /// [`DiagramError::NoDocument`] for a top-level node in a data model without a document
    /// point; [`DiagramError::NoNode`] for a parent not in it.
    pub fn add_node(&self, parent: Option<&DiagramNode>, text: &str) -> Result<DiagramEdit, DiagramError> {
        let model = Model::of(self.model);
        let document = model.document().ok_or(DiagramError::NoDocument)?;
        let parent_id = match parent {
            None => attr(document, "modelId").ok_or(DiagramError::NoDocument)?,
            Some(node) => {
                let id = node.id.as_deref();
                model
                    .point(id)
                    .and(id)
                    .ok_or_else(|| DiagramError::NoNode(node.id.clone()))?
            }
        };
        let (list_at, list) = model.points_list.ok_or(DiagramError::NoDocument)?;
        let siblings = model.children(Some(parent_id));
        let position = siblings.len();
        let template = siblings.last().map(|(_, p)| *p);
        let mut taken = model.taken();
        let seed = format!("{parent_id}:{position}:{}:{text}", taken.len());
        let mut ids = Vec::new();
        for role in ["node", "par", "sib", "cxn"] {
            let id = new_model_id(&format!("{seed}:{role}"), &taken);
            taken.insert(id.clone());
            ids.push(id);
        }
        let [node_id, par_id, sib_id, cxn_id] = <[String; 4]>::try_from(ids).map_err(|_| DiagramError::NoDocument)?;
        let dgm = Arc::clone(list.name());
        let made = [
            self.node_point(&dgm, &node_id, template, text),
            self.transition(&dgm, &par_id, "parTrans", &cxn_id),
            self.transition(&dgm, &sib_id, "sibTrans", &cxn_id),
        ];
        let mut root = Owned::open(self.model);
        // the new points before the first presentation point, else last
        let anchor = model
            .points
            .iter()
            .find(|(_, p)| attr(p, "type") == Some("pres"))
            .map(|(at, _)| *at);
        if let Some(points) = root.at(list_at) {
            for (k, point) in made.into_iter().enumerate() {
                match anchor {
                    Some(at) => points.insert(at + k, point),
                    None => points.push(point),
                }
            }
        }
        let connection = Owned::like(&dgm, "cxn")
            .with_attr("modelId", &cxn_id)
            .with_attr("srcId", parent_id)
            .with_attr("destId", &node_id)
            .with_attr("srcOrd", &position.to_string())
            .with_attr("destOrd", "0")
            .with_attr("parTransId", &par_id)
            .with_attr("sibTransId", &sib_id);
        connected(&mut root, &model, &siblings, position, connection);
        let drawing = match drawing_relationship(self.model) {
            Some(relationship) => dropped(&mut root, relationship),
            None => Drawing::Kept,
        };
        Ok(DiagramEdit {
            model: root.close(),
            drawing,
        })
    }

    /// The node removed with everything under it: their transitions, connections and
    /// presentation points, its later siblings moved up (0.1's `remove_node`). The layout
    /// moves, so the cached drawing is dropped.
    ///
    /// # Errors
    /// [`DiagramError::LastNode`] where no node would be left; [`DiagramError::TooDeep`].
    pub fn remove_node(&self, node: &DiagramNode) -> Result<DiagramEdit, DiagramError> {
        let model = Model::of(self.model);
        let id = node.id.as_deref();
        let nodes = diagram_nodes(self.model).map_err(|_| DiagramError::TooDeep)?.len();
        if nodes <= 1 + model.descendants(id, 0)? {
            return Err(DiagramError::LastNode);
        }
        let mut doomed: HashSet<Option<&str>> = HashSet::new();
        let mut pending = vec![id];
        while let Some(current) = pending.pop() {
            if !doomed.insert(current) {
                continue;
            }
            if let Some(connection) = model.connection_to(current) {
                for transition in ["parTransId", "sibTransId"] {
                    if let Some(t) = attr(connection, transition).filter(|t| !t.is_empty()) {
                        doomed.insert(Some(t));
                    }
                }
            }
            pending.extend(model.children(current).iter().map(|(_, p)| attr(p, "modelId")));
        }
        // the presentation points of anything going
        for point in model.ids.iter().filter_map(|i| model.point(*i)).map(|(_, p)| p) {
            let associated = child(point, "prSet").map(|p| attr(p, "presAssocID"));
            if attr(point, "type") == Some("pres") && associated.is_some_and(|a| doomed.contains(&a)) {
                doomed.insert(attr(point, "modelId"));
            }
        }
        let own = model.connection_to(id);
        let (parent, gone) = own.map_or((None, -1), |c| (attr(c, "srcId"), order(c, "srcOrd")));
        let mut root = Owned::open(self.model);
        if let Some((cxns_at, _)) = model.cxn_list {
            if let Some(cxns) = root.at(cxns_at) {
                let mut removed = Vec::new();
                for &(at, cxn) in &model.cxns {
                    if doomed.contains(&attr(cxn, "srcId")) || doomed.contains(&attr(cxn, "destId")) {
                        removed.push(at);
                    } else if parent.is_some()
                        && is_parent_of(cxn)
                        && attr(cxn, "srcId") == parent
                        && order(cxn, "srcOrd") > gone
                    {
                        let was = order(cxn, "srcOrd");
                        if let Some(cxn) = cxns.at(at) {
                            cxn.set_attr("srcOrd", &(was - 1).to_string());
                        }
                    }
                }
                for at in removed.into_iter().rev() {
                    cxns.remove(at);
                }
            }
        }
        if let Some((list_at, _)) = model.points_list {
            if let Some(points) = root.at(list_at) {
                let mut removed: Vec<usize> = doomed
                    .iter()
                    .filter_map(|i| model.point(*i))
                    .map(|(at, _)| at)
                    .collect();
                removed.sort_unstable();
                removed.dedup();
                for at in removed.into_iter().rev() {
                    points.remove(at);
                }
            }
        }
        let drawing = match drawing_relationship(self.model) {
            Some(relationship) => dropped(&mut root, relationship),
            None => Drawing::Kept,
        };
        Ok(DiagramEdit {
            model: root.close(),
            drawing,
        })
    }

    /// `_node_point`: a new node, typed like an assistant `template`, its text body that of
    /// `template` (its first paragraph) or an empty one, given `text`.
    fn node_point(&self, dgm: &ooxml_xml::Name, id: &str, template: Option<&Element>, text: &str) -> Owned {
        let mut point = Owned::like(dgm, "pt").with_attr("modelId", id);
        if template.is_some_and(|t| attr(t, "type") == Some("asst")) {
            point.set_attr("type", "asst");
        }
        let body = match template.and_then(|t| child(t, "t")) {
            Some(body) => {
                let mut body = Owned::open(body);
                for at in body.places("p").into_iter().skip(1).rev() {
                    body.remove(at);
                }
                body
            }
            None => empty_text(self.model, dgm, self.language),
        };
        let body = replace_body_text(&body.close(), text);
        point
            .with(Owned::like(dgm, "prSet"))
            .with(Owned::like(dgm, "spPr"))
            .with(Owned::open(&body))
    }

    /// `_transition`: a new transition point of `kind` for the connection `cxn`.
    fn transition(&self, dgm: &ooxml_xml::Name, id: &str, kind: &str, cxn: &str) -> Owned {
        Owned::like(dgm, "pt")
            .with_attr("modelId", id)
            .with_attr("type", kind)
            .with_attr("cxnId", cxn)
            .with(Owned::like(dgm, "prSet"))
            .with(Owned::like(dgm, "spPr"))
            .with(empty_text(self.model, dgm, self.language))
    }
}

/// The new parent connection `connection` put among the connections, before the first one that
/// is not a parent's (a `dgm:cxnLst` made where there is none), its later siblings' `srcOrd`
/// moved down one from `position`.
fn connected(root: &mut Owned, model: &Model<'_>, siblings: &[(usize, &Element)], position: usize, connection: Owned) {
    let position = i64::try_from(position).unwrap_or(i64::MAX);
    match model.cxn_list {
        Some((cxns_at, _)) => {
            if let Some(cxns) = root.at(cxns_at) {
                for (k, _) in siblings {
                    let Some(&(at, cxn)) = model.cxns.get(*k) else { continue };
                    let was = order(cxn, "srcOrd");
                    if was >= position {
                        if let Some(cxn) = cxns.at(at) {
                            cxn.set_attr("srcOrd", &(was + 1).to_string());
                        }
                    }
                }
                let first_presentation = model.cxns.iter().find(|(_, c)| !is_parent_of(c)).map(|(at, _)| *at);
                match first_presentation {
                    Some(at) => cxns.insert(at, connection),
                    None => cxns.push(connection),
                }
            }
        }
        None => {
            let list = Owned::like(connection.name(), "cxnLst");
            root.insert_ordered(Some(schema::DATA_MODEL), list.with(connection));
        }
    }
}

/// `forget_drawing`: the data model no longer names its drawing -- each `a:ext` holding a
/// `dsp:dataModelExt` taken out, and the `dgm:extLst` too where nothing is left in it.
fn dropped(root: &mut Owned, relationship: &str) -> Drawing {
    if let Some(at) = root.place("extLst") {
        if let Some(extensions) = root.at(at) {
            let going: Vec<usize> = extensions
                .elements()
                .into_iter()
                .filter(|(place, name)| {
                    name == "ext"
                        && extensions
                            .read(*place)
                            .is_some_and(|e| child(&e, "dataModelExt").is_some())
                })
                .map(|(place, _)| place)
                .collect();
            for place in going.into_iter().rev() {
                extensions.remove(place);
            }
            if extensions.elements().is_empty() {
                root.remove(at);
            }
        }
    }
    Drawing::Dropped(relationship.to_owned())
}

/// One drawing shape's paragraphs to rewrite: the path to the shape from the drawing's root,
/// its text body's place in it, and the places of the paragraphs that show the node.
struct Rewrite {
    path: Vec<usize>,
    body: usize,
    paragraphs: Vec<usize>,
}

/// `_update_drawing`: the drawing with the node `id`'s paragraphs given their `new` text in each shape
/// that presents it, or `None` where that cannot be done exactly -- no shape presents it,
/// one has no text body, or a body's paragraphs are not the texts (`old`) of the nodes it
/// presents in their `destOrd` order.
fn patched(
    drawing: &Element,
    model: &Model<'_>,
    id: Option<&str>,
    old: &HashMap<Option<&str>, String>,
    new: &NewText<'_>,
) -> Option<Element> {
    // each drawing shape by its model id (the last of an id), as a path from the root
    fn shapes<'d>(element: &'d Element, path: &mut Vec<usize>, out: &mut HashMap<Option<&'d str>, Vec<usize>>) {
        for (at, node) in element.children().iter().enumerate() {
            if let Some(e) = node.as_element() {
                path.push(at);
                if local(e) == "sp" && e.name().namespace() == Some(DSP) {
                    out.insert(attr(e, "modelId"), path.clone());
                }
                shapes(e, path, out);
                path.pop();
            }
        }
    }
    let mut by_id = HashMap::new();
    shapes(drawing, &mut Vec::new(), &mut by_id);
    let presents = |cxn: &Element| attr(cxn, "type") == Some("presOf");
    let targets: Vec<&Element> = model
        .cxns
        .iter()
        .map(|(_, c)| *c)
        .filter(|c| presents(c) && attr(c, "srcId") == id)
        .collect();
    if targets.is_empty() {
        return None;
    }
    let mut rewrites: Vec<Rewrite> = Vec::new();
    let mut seen = HashSet::new();
    for target in targets {
        let shown_in = attr(target, "destId");
        let path = by_id.get(&shown_in)?;
        let shape = path.iter().try_fold(drawing, |e, at| {
            e.children().get(*at).and_then(Node::as_element).map(|e| &**e)
        })?;
        let (body_at, body) = placed(shape, "txBody").find(|(_, b)| b.name().namespace() == Some(DSP))?;
        let mut presented: Vec<&Element> = model
            .cxns
            .iter()
            .map(|(_, c)| *c)
            .filter(|c| presents(c) && attr(c, "destId") == shown_in)
            .collect();
        presented.sort_by_key(|c| order(c, "destOrd"));
        let paragraphs: Vec<(usize, &Element)> = placed(body, "p")
            .filter(|(_, p)| p.name().namespace() == Some(A))
            .collect();
        let mut expected: Vec<String> = Vec::new();
        let mut span = None;
        for cxn in presented {
            let source = attr(cxn, "srcId");
            let lines: Vec<String> = old
                .get(&source)
                .map_or("", String::as_str)
                .split('\n')
                .map(str::to_owned)
                .collect();
            if source == id {
                span = Some((expected.len(), lines.len()));
            }
            expected.extend(lines);
        }
        let (start, count) = span?;
        let texts: Vec<String> = paragraphs.iter().map(|(_, p)| paragraph_text(p)).collect();
        if texts != expected {
            return None;
        }
        // a shape presenting the node twice is rewritten once
        if seen.insert(path.clone()) {
            rewrites.push(Rewrite {
                path: path.clone(),
                body: body_at,
                paragraphs: paragraphs
                    .get(start..start + count)?
                    .iter()
                    .map(|(at, _)| *at)
                    .collect(),
            });
        }
    }
    applied(drawing, &rewrites, new)
}

/// The drawing with each rewrite made.
fn applied(drawing: &Element, rewrites: &[Rewrite], new: &NewText<'_>) -> Option<Element> {
    let mut root = Owned::open(drawing);
    for rewrite in rewrites {
        let mut shape = Some(&mut root);
        for at in &rewrite.path {
            shape = shape.and_then(|s| s.at(*at));
        }
        rewritten(shape.and_then(|s| s.at(rewrite.body))?, &rewrite.paragraphs, new);
    }
    Some(root.close())
}

/// The paragraphs at `places` of `body` given their `new` text with their formatting kept, the new
/// ones where the first stood, each followed by the text that followed it.
fn rewritten(body: &mut Owned, places: &[usize], new: &NewText<'_>) {
    let Some(&anchor) = places.first() else { return };
    let tail = body.tail(anchor);
    let old: Vec<Node> = places
        .iter()
        .filter_map(|at| body.read(*at))
        .map(Node::Element)
        .collect();
    let holder = Element::new(Arc::clone(body.name()), Vec::new(), Vec::new(), old);
    let made = rewrite_body(&holder, new).body;
    for at in places.iter().rev() {
        body.remove(*at);
    }
    let mut at = anchor;
    for paragraph in made.child_elements().filter(|p| local(p) == "p") {
        body.insert(at, Owned::open(paragraph));
        at += 1;
        if !tail.is_empty() {
            body.insert_text(at, &tail);
            at += 1;
        }
    }
}

#[cfg(test)]
mod tests;
