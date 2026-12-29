//! Owns: a deck's shape addresses as pptx-agent 0.1 gives them (main's ruling 2026-12-02,
//! "deck identity"): the sheet half ([`Sheet`]: a slide's `sldId`, a layout's `L<n>`, a
//! master's `M<n>`), the local half of each shape in a part ([`ShapeIndex`]: the `pa:id`
//! stamp, else `a16:creationId` as `c{GUID}`, else `cNvPr@id`, with `#<index path>` where a
//! part repeats a `cNvPr@id`, has none, or a stamp collides), and the two read as one
//! ([`ShapeId`]).
//!
//! Must not: stamp, draw a new id (the seen-id ledger's, [`crate::SeenIds`]) or change a
//! part. Reading a deck leaves it byte for byte as it was.

use ooxml_drawingml::read::tree::{drawn_member, Compatibility};
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

/// What a layout's and a master's key is counted from: `L<n>` is the layout whose
/// `sldLayoutId` is this plus `n`, `M<n>` the master whose `sldMasterId` is.
pub const TEMPLATE_ID_BASE: u64 = 2_147_483_648;

/// The `a:ext` URI of pptx-agent's stamp (`p:cNvPr/a:extLst/a:ext/pa:id/@val`).
pub const STAMP_URI: &str = "{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}";

/// The `a:ext` URI PowerPoint writes `a16:creationId` under.
pub const CREATION_ID_URI: &str = "{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}";

/// The members of a shape tree that are shapes (`p:sp`, `p:pic`, `p:cxnSp`, `p:grpSp`,
/// `p:graphicFrame`), with the element holding each one's `p:cNvPr`.
const SHAPES: [(&str, &str); 5] = [
    ("sp", "nvSpPr"),
    ("pic", "nvPicPr"),
    ("cxnSp", "nvCxnSpPr"),
    ("grpSp", "nvGrpSpPr"),
    ("graphicFrame", "nvGraphicFramePr"),
];

/// The sheet a shape is on: the first half of its address.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sheet {
    /// A slide, by its `sldId`.
    Slide(u32),
    /// A layout, `L<n>`.
    Layout(u64),
    /// A master, `M<n>`.
    Master(u64),
}

impl Sheet {
    /// A sheet as an address names it: a whole number (a `sldId`), `L<n>` or `M<n>`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Sheet> {
        if let Some(n) = text.strip_prefix('L').and_then(whole) {
            return Some(Sheet::Layout(n));
        }
        if let Some(n) = text.strip_prefix('M').and_then(whole) {
            return Some(Sheet::Master(n));
        }
        whole(text).and_then(|n| u32::try_from(n).ok()).map(Sheet::Slide)
    }

    /// Whether this is a layout or a master.
    #[must_use]
    pub fn is_template(&self) -> bool {
        !matches!(self, Sheet::Slide(_))
    }
}

impl fmt::Display for Sheet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Sheet::Slide(id) => write!(f, "{id}"),
            Sheet::Layout(n) => write!(f, "L{n}"),
            Sheet::Master(n) => write!(f, "M{n}"),
        }
    }
}

/// A layout's or master's key number from its `sldLayoutId`/`sldMasterId` text (0.1's
/// `template_key`): the id less [`TEMPLATE_ID_BASE`]; an id missing, not a whole number or
/// below the schema's minimum gets `fallback` added to it (0 where not a number).
#[must_use]
pub fn template_number(id: Option<&str>, fallback: u64) -> u64 {
    let value = id.and_then(whole).unwrap_or(0);
    if value >= TEMPLATE_ID_BASE {
        value - TEMPLATE_ID_BASE
    } else {
        value.saturating_add(fallback)
    }
}

/// A shape's address, `<sheet>.<local>` (`256.3`, `256.3#0-2`, `L2.5`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeId {
    /// The sheet.
    pub sheet: Sheet,
    /// The shape's local id in the sheet's part.
    pub local: String,
}

impl ShapeId {
    /// An address from its text.
    ///
    /// # Errors
    /// 0.1's words for a text that is not one: no `.` or nothing after it, or a sheet half
    /// that is neither a whole number nor `L<n>`/`M<n>`.
    pub fn parse(text: &str) -> Result<ShapeId, String> {
        let (sheet, local) = text.split_once('.').unwrap_or((text, ""));
        if local.is_empty() {
            return Err(format!("malformed shape id '{text}'; expected '<sldId>.<shape>'"));
        }
        let sheet =
            Sheet::parse(sheet).ok_or_else(|| format!("malformed shape id '{text}'; slide part must be an integer"))?;
        Ok(ShapeId {
            sheet,
            local: local.to_owned(),
        })
    }
}

impl fmt::Display for ShapeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.sheet, self.local)
    }
}

/// One shape of a part's tree, as the index holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indexed {
    /// Its index path among the shapes of the tree (groups descended into).
    pub path: Vec<usize>,
    /// Its local id.
    pub local: String,
    /// Its `cNvPr@id`, as written.
    pub cnv_id: Option<String>,
}

/// Every shape of one part's shape tree with its local id, in document order (a group
/// before its members): 0.1's `SlideShapeIndex`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShapeIndex {
    shapes: Vec<Indexed>,
    by_local: HashMap<String, usize>,
    by_path: HashMap<Vec<usize>, usize>,
}

impl ShapeIndex {
    /// The index of a slide's, layout's or master's part (its `p:cSld/p:spTree`).
    #[must_use]
    pub fn of_part(root: &Element) -> ShapeIndex {
        let common = child(root, "cSld");
        let reading = Compatibility::powerpoint().along([Some(root), common].into_iter().flatten());
        ShapeIndex::of_tree(common.and_then(|c| child(c, "spTree")), &reading)
    }

    /// The index of a shape tree (`None`: no shapes), read with `reading` (the compatibility
    /// in scope above it).
    #[must_use]
    pub fn of_tree(tree: Option<&Element>, reading: &Compatibility) -> ShapeIndex {
        let mut found = Vec::new();
        if let Some(tree) = tree {
            walk(tree, reading, &mut Vec::new(), false, &mut found);
        }
        // A drawn member of an `mc:AlternateContent` is read after the others, so no other
        // shape's id depends on it: its `cNvPr@id` does not make another's repeated, and a
        // local id it would share takes its path.
        let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
        for (_, properties, alternate) in &found {
            if let Some(id) = properties.and_then(|p| attr(p, "id")) {
                let count = counts.entry(id).or_default();
                count.0 += usize::from(!alternate);
                count.1 += 1;
            }
        }
        let mut locals: Vec<Option<String>> = vec![None; found.len()];
        let mut taken: HashSet<String> = HashSet::new();
        for pass in [false, true] {
            for ((path, properties, alternate), local) in found.iter().zip(locals.iter_mut()) {
                let Some(properties) = properties.filter(|_| *alternate == pass) else {
                    continue;
                };
                let repeated = attr(properties, "id")
                    .and_then(|id| counts.get(id))
                    .is_some_and(|(regular, all)| if pass { *all > 1 } else { *regular > 1 });
                let mut id = local_id(properties, path, repeated);
                if taken.contains(&id) {
                    id = format!("{id}#{}", dashed(path));
                }
                taken.insert(id.clone());
                *local = Some(id);
            }
        }
        let mut index = ShapeIndex::default();
        for ((path, properties, _), local) in found.iter().zip(locals) {
            let (Some(properties), Some(local)) = (properties, local) else {
                continue;
            };
            let at = index.shapes.len();
            index.by_local.insert(local.clone(), at);
            index.by_path.insert(path.clone(), at);
            index.shapes.push(Indexed {
                path: path.clone(),
                local,
                cnv_id: attr(properties, "id").map(str::to_owned),
            });
        }
        index
    }

    /// The shapes, in document order.
    #[must_use]
    pub fn shapes(&self) -> &[Indexed] {
        &self.shapes
    }

    /// The local id of the shape at `path`.
    #[must_use]
    pub fn local_at(&self, path: &[usize]) -> Option<&str> {
        self.by_path
            .get(path)
            .and_then(|at| self.shapes.get(*at))
            .map(|s| s.local.as_str())
    }

    /// The shape whose local id is `local`.
    #[must_use]
    pub fn find(&self, local: &str) -> Option<&Indexed> {
        self.by_local.get(local).and_then(|at| self.shapes.get(*at))
    }

    /// The ids a new shape's `cNvPr@id` must avoid in this part: every `cNvPr@id` and every
    /// local id that is a whole number (0.1's `_numeric_ids`).
    #[must_use]
    pub fn numeric_ids(&self) -> BTreeSet<u64> {
        self.shapes
            .iter()
            .flat_map(|s| [s.cnv_id.as_deref().and_then(whole), whole(&s.local)])
            .flatten()
            .collect()
    }

    /// An estimate of what the index holds, in bytes (the memo's weight).
    #[must_use]
    pub fn weight(&self) -> usize {
        self.shapes
            .iter()
            .map(|s| 64 + s.local.len() * 2 + s.path.len() * 16)
            .sum()
    }
}

/// The shapes under `container` with their paths, `p:cNvPr`, and whether they are (or are
/// in) the drawn member of an `mc:AlternateContent` (0.1's `walk_shape_tree`, which read
/// none of those).
fn walk<'a>(
    container: &'a Element,
    reading: &Compatibility,
    prefix: &mut Vec<usize>,
    alternate: bool,
    out: &mut Vec<(Vec<usize>, Option<&'a Element>, bool)>,
) {
    for member in tree_members(container, reading) {
        prefix.push(member.index);
        let holder = SHAPES
            .iter()
            .find(|(tag, _)| *tag == local(member.element))
            .map(|(_, h)| *h);
        let properties = holder
            .and_then(|h| child(member.element, h))
            .and_then(|h| child(h, "cNvPr"));
        let inside = alternate || member.alternate;
        out.push((prefix.clone(), properties, inside));
        if local(member.element) == "grpSp" {
            walk(member.element, &member.reading, prefix, inside, out);
        }
        prefix.pop();
    }
}

/// One shape of a shape tree's container (`p:spTree`, a group), as the addresses count it.
#[derive(Debug, Clone)]
pub struct TreeMember<'a> {
    /// The shape's element: the member itself, or the member of an `mc:AlternateContent`
    /// that is drawn (`ooxml_drawingml::read::tree::drawn_member`).
    pub element: &'a Element,
    /// Its place among the container's shapes in an index path (0.1's): the shapes in
    /// order, then each drawn member of an `mc:AlternateContent` in order, so that no other
    /// shape's place depends on one.
    pub index: usize,
    /// Its place among the container's members as the shape tree reads them, in z-order
    /// (an `mc:AlternateContent` that draws a member is one).
    pub tree_index: usize,
    /// Whether it is the drawn member of an `mc:AlternateContent`.
    pub alternate: bool,
    /// The compatibility in scope above it (to read a group's members with).
    pub reading: Compatibility,
    /// The place among the container's child nodes of the member or of the
    /// `mc:AlternateContent` drawing it (as a node path counts them).
    pub place: usize,
    /// For a drawn member, its place inside the `mc:AlternateContent`
    /// (`ooxml_drawingml::read::tree::Drawn::at`).
    pub within: Option<(usize, usize)>,
}

impl TreeMember<'_> {
    /// The child-node places from the container down to the shape's element: one, or three
    /// through an `mc:AlternateContent`. The parser shares equal small subtrees, so this,
    /// never node identity, is what tells a shape from an equal one.
    #[must_use]
    pub fn steps(&self) -> Vec<usize> {
        match self.within {
            Some((branch, member)) => vec![self.place, branch, member],
            None => vec![self.place],
        }
    }
}

/// The shapes of `container`, in document order (z-order), with their places, read with
/// `reading` (the compatibility in scope above `container`).
#[must_use]
pub fn tree_members<'a>(container: &'a Element, reading: &Compatibility) -> Vec<TreeMember<'a>> {
    let inside = reading.within(container);
    let shape = |e: &Element| SHAPES.iter().any(|(tag, _)| *tag == local(e));
    let mut alternates = elements(container).filter(|e| shape(e)).count();
    let (mut index, mut tree_index) = (0, 0);
    let mut out = Vec::new();
    let placed = container
        .children()
        .iter()
        .enumerate()
        .filter_map(|(k, n)| n.as_element().map(|e| (k, &**e)));
    for (place, member) in placed {
        let (element, within, reading) = if shape(member) {
            (member, None, inside.clone())
        } else if local(member) == "AlternateContent" {
            match drawn_member(member, &inside) {
                Some(drawn) if shape(drawn.member) => (drawn.member, Some(drawn.at), drawn.reading),
                Some(_) => {
                    tree_index += 1;
                    continue;
                }
                None => continue,
            }
        } else {
            continue;
        };
        let alternate = within.is_some();
        let at = if alternate {
            alternates += 1;
            alternates - 1
        } else {
            index += 1;
            index - 1
        };
        out.push(TreeMember {
            element,
            index: at,
            tree_index,
            alternate,
            reading,
            place,
            within,
        });
        tree_index += 1;
    }
    out
}

/// A shape's local id before collisions: the stamp, the creation id, or `cNvPr@id` (with
/// its path where the part repeats it), or the path alone where it has none.
fn local_id(properties: &Element, path: &[usize], repeated: bool) -> String {
    if let Some(stamp) = stamp(properties) {
        return stamp.to_owned();
    }
    if let Some(creation) = creation_id(properties) {
        return format!("c{creation}");
    }
    match attr(properties, "id") {
        None => format!("#{}", dashed(path)),
        Some(id) if repeated => format!("{id}#{}", dashed(path)),
        Some(id) => id.to_owned(),
    }
}

/// `p:cNvPr`'s `a:ext` elements with URI `uri`.
pub(crate) fn extensions<'a>(properties: &'a Element, uri: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    child(properties, "extLst")
        .into_iter()
        .flat_map(|list| children(list, "ext"))
        .filter(move |ext| attr(ext, "uri") == Some(uri))
}

/// pptx-agent's stamp on a shape's `p:cNvPr`, where it has a non-empty one.
#[must_use]
pub fn stamp(properties: &Element) -> Option<&str> {
    extensions(properties, STAMP_URI)
        .filter_map(|ext| child(ext, "id").and_then(|node| attr(node, "val")))
        .find(|v| !v.is_empty())
}

/// `a16:creationId/@id` on a shape's `p:cNvPr`, its braces stripped, where non-empty.
#[must_use]
pub fn creation_id(properties: &Element) -> Option<&str> {
    extensions(properties, CREATION_ID_URI)
        .filter_map(|ext| child(ext, "creationId").and_then(|node| attr(node, "id")))
        .find(|v| !v.is_empty())
        .map(|v| v.trim_matches(|c| c == '{' || c == '}'))
}

/// A text of ASCII digits only, as a number.
fn whole(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// An index path as an address writes it: `0-2`.
fn dashed(path: &[usize]) -> String {
    path.iter().map(usize::to_string).collect::<Vec<_>>().join("-")
}

#[cfg(test)]
mod tests;
