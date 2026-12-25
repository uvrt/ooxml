//! Owns: a deck's review comments as pptx-agent 0.1's `edit/comments.py` reads and writes
//! them -- PowerPoint's modern (threaded) comments: a thread on a slide or on one shape of it,
//! with replies, resolved or open ([`threads`], [`locate`], [`with_thread`], [`with_reply`],
//! [`with_status`], [`with_text`], [`without_comment`]); and the legacy comments PowerPoint
//! still shows (`ppt/comments/comment<n>.xml` with `commentAuthors.xml`), read only (decision
//! ppt-legacy-comments-listed-2026-12-09: PowerPoint 16.106 shows them and keeps them as they
//! are on a save, observation comments-legacy-and-modern-2026-12-09).
//!
//! The parts, as 0.1 measured them on PowerPoint for Mac: the authors in `ppt/authors.xml`
//! (related from the presentation); one comments part per slide,
//! `ppt/comments/modernComment_<sldId hex>_<creation id hex>.xml`, related from the slide and
//! named again in the slide's `p:extLst` (a `p:ext` holding `p188:commentRel`, first); a thread
//! `p188:cm` anchored by `pc:sldMkLst` (its slide, by `sldId` and its `p14:creationId`) or
//! `ac:deMkLst` (a shape: the moniker of its kind, its `cNvPr` id and its `a16:creationId`,
//! else the nil GUID); threads in order of `created`. A slide without a creation id is 0, in
//! the name too; a thread that names 0 on a slide that has one is found by its `sldId`, here
//! and in PowerPoint, which gives it the id when it saves (observation
//! comment-slide-ids-2026-12-25). Ids are uuid5 GUIDs of the content and the call's date, so the same calls give
//! the same bytes; a comment's address is `c:` and its GUID's first eight hex digits.
//!
//! Must not: decide what a call may do (the tool does), or stamp, measure or commit.

use crate::copies::{rebuilt, with_attribute};
use crate::new_parts::{a, A, R};
use crate::slide_list::{creation_id_of, without_comments};
use crate::{ShapeIndex, SlideEntry, SlidesError};
use ooxml_base::uuid::{braced_upper, uuid5};
use ooxml_opc::name::rels_for;
use ooxml_opc::release::{release, removed_keeping_layout, Released};
use ooxml_opc::write::{unused_name, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, elements, local, text};
use ooxml_xml::{Children, Element, Node, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub mod merge;

/// PowerPoint 2018's comments namespace.
pub const P188: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
/// The slide monikers' namespace.
pub const PC: &str = "http://schemas.microsoft.com/office/powerpoint/2013/main/command";
/// The drawing-element monikers' namespace.
pub const AC: &str = "http://schemas.microsoft.com/office/drawing/2013/main/command";
/// A slide's modern comments.
pub const REL_COMMENTS: &str = "http://schemas.microsoft.com/office/2018/10/relationships/comments";
/// The presentation's comment authors.
pub const REL_AUTHORS: &str = "http://schemas.microsoft.com/office/2018/10/relationships/authors";
/// A modern comments part's content type.
pub const CT_COMMENTS: &str = "application/vnd.ms-powerpoint.comments+xml";
/// The authors part's content type.
pub const CT_AUTHORS: &str = "application/vnd.ms-powerpoint.authors+xml";
/// A slide's legacy comments.
const REL_LEGACY: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
/// The presentation's legacy comment authors.
const REL_LEGACY_AUTHORS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentAuthors";
/// The slide's `p:ext` naming its comments part.
const COMMENT_REL_URI: &str = "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}";
const SHAPE_CREATION_URI: &str = "{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}";
const NIL_GUID: &str = "{00000000-0000-0000-0000-000000000000}";
/// The namespace of the ids made here (0.1's `_IDS`, 6b1f5c1e-3a52-4f0b-9d4e-7a0c2b9e5d11).
const IDS: [u8; 16] = [
    0x6b, 0x1f, 0x5c, 0x1e, 0x3a, 0x52, 0x4f, 0x0b, 0x9d, 0x4e, 0x7a, 0x0c, 0x2b, 0x9e, 0x5d, 0x11,
];
/// The moniker of each kind of drawing element, by the shape element's local name
/// ([MS-ODRAWXML] 2.29.3).
const MONIKERS: [(&str, &str); 6] = [
    ("sp", "spMk"),
    ("grpSp", "grpSpMk"),
    ("graphicFrame", "graphicFrameMk"),
    ("cxnSp", "cxnSpMk"),
    ("pic", "picMk"),
    ("contentPart", "inkMk"),
];

/// A reply in a thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// Its GUID, braced.
    pub id: String,
    /// Its author's name (empty where the authors do not list it).
    pub author: String,
    /// Its `created`, as written.
    pub created: String,
    /// Its text: `\n` between paragraphs, `\v` for a line break.
    pub text: String,
}

/// A thread (the comment, where it is, its replies), or a legacy comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    /// `c:` and the GUID's first eight hex digits; a legacy comment's `c:L<authorId>.<idx>`.
    pub address: String,
    /// Its GUID, braced (empty for a legacy comment).
    pub id: String,
    /// Its slide's id.
    pub slide_id: u32,
    /// The address of the shape it is on (`256.3`), or `None` for the slide.
    pub shape: Option<String>,
    /// Its author's name (empty where the authors do not list it).
    pub author: String,
    /// Its `created`, as written (a legacy comment's `dt`, as UTC to the second, or empty).
    pub created: String,
    /// Its text.
    pub text: String,
    /// Whether it is resolved.
    pub done: bool,
    /// Its replies, in order.
    pub replies: Vec<Reply>,
    /// Whether it is a legacy comment (read only).
    pub legacy: bool,
}

impl Thread {
    /// What it is on: its shape's address, or `s:<sldId>`.
    #[must_use]
    pub fn target(&self) -> String {
        self.shape.clone().unwrap_or_else(|| format!("s:{}", self.slide_id))
    }
}

/// `c:` and a GUID's first eight hex digits.
fn address_of(id: &str) -> String {
    let bare = id.trim_matches(|c| c == '{' || c == '}');
    format!("c:{}", bare.chars().take(8).collect::<String>())
}

/// The part `source` relates to by `rel_type` that the package has (the first).
fn related(package: &Package, source: &str, rel_type: &str) -> Result<Option<String>, SlidesError> {
    Ok(package
        .relationships(source)?
        .iter()
        .filter(|r| !r.external && r.rel_type == rel_type)
        .filter_map(|r| r.target_part.clone())
        .find(|p| package.has_part(p)))
}

fn xml(package: &Package, part: &str) -> Result<Tree, SlidesError> {
    package
        .tree(part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))
}

/// A slide's modern comments part, where it has one.
///
/// # Errors
/// The package's error for relationships it cannot read.
pub fn comments_part(package: &Package, slide_part: &str) -> Result<Option<String>, SlidesError> {
    related(package, slide_part, REL_COMMENTS)
}

/// The parts listing the comments' authors, modern and legacy, where the deck has them.
///
/// # Errors
/// The package's error for relationships it cannot read.
pub fn authors_parts(package: &Package, presentation: &str) -> Result<Vec<String>, SlidesError> {
    Ok([REL_AUTHORS, REL_LEGACY_AUTHORS]
        .into_iter()
        .map(|rel| related(package, presentation, rel))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// A slide's legacy comments part, where it has one.
///
/// # Errors
/// The package's error for relationships it cannot read.
pub fn legacy_part(package: &Package, slide_part: &str) -> Result<Option<String>, SlidesError> {
    related(package, slide_part, REL_LEGACY)
}

/// The modern authors: id to name.
fn authors(package: &Package, presentation: &str) -> Result<BTreeMap<String, String>, SlidesError> {
    let Some(part) = related(package, presentation, REL_AUTHORS)? else {
        return Ok(BTreeMap::new());
    };
    let tree = xml(package, &part)?;
    Ok(elements(tree.root())
        .filter(|e| local(e) == "author")
        .filter_map(|e| {
            Some((
                attr(e, "id")?.to_owned(),
                attr(e, "name").unwrap_or_default().to_owned(),
            ))
        })
        .collect())
}

/// The text of a `p188:txBody`: its paragraphs' `a:t` and `a:br` (`\v`), `\n` between them.
fn text_of(body: Option<&Element>) -> String {
    fn walk(element: &Element, out: &mut String) {
        for inner in elements(element) {
            match local(inner) {
                "t" if inner.name().namespace() == Some(A) => out.push_str(&text(inner)),
                "br" if inner.name().namespace() == Some(A) => out.push('\u{b}'),
                _ => walk(inner, out),
            }
        }
    }
    let Some(body) = body else { return String::new() };
    let paragraphs: Vec<String> = elements(body)
        .filter(|p| local(p) == "p")
        .map(|p| {
            let mut out = String::new();
            walk(p, &mut out);
            out
        })
        .collect();
    paragraphs.join("\n")
}

fn first<'e>(element: &'e Element, name: &str) -> Option<&'e Element> {
    elements(element).find(|e| local(e) == name)
}

/// The drawing-element moniker of an `ac:deMkLst`: its last child that is one.
fn marker(anchor: &Element) -> Option<&Element> {
    elements(anchor)
        .filter(|e| e.name().namespace() == Some(AC) && MONIKERS.iter().any(|(_, m)| *m == local(e)))
        .last()
}

/// The threads (then the legacy comments) on `slides`, slide by slide, in document order.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn threads(package: &Package, presentation: &str, slides: &[SlideEntry]) -> Result<Vec<Thread>, SlidesError> {
    let names = authors(package, presentation)?;
    let legacy_names = legacy_authors(package, presentation)?;
    let mut out = Vec::new();
    for slide in slides {
        if let Some(part) = comments_part(package, &slide.part)? {
            let shapes = shape_addresses(package, slide)?;
            let tree = xml(package, &part)?;
            for node in elements(tree.root()).filter(|e| local(e) == "cm") {
                out.push(thread(node, slide.id, &shapes, &names));
            }
        }
        if let Some(part) = related(package, &slide.part, REL_LEGACY)? {
            let tree = xml(package, &part)?;
            for node in elements(tree.root()).filter(|e| local(e) == "cm") {
                out.push(legacy(node, slide.id, &legacy_names));
            }
        }
    }
    Ok(out)
}

/// Each `cNvPr` id of the slide's shapes (groups' members too) to the first shape's address.
fn shape_addresses(package: &Package, slide: &SlideEntry) -> Result<BTreeMap<String, String>, SlidesError> {
    let tree = xml(package, &slide.part)?;
    let mut out = BTreeMap::new();
    let index = ShapeIndex::of_part(tree.root());
    for shape in index.shapes() {
        if let Some(id) = &shape.cnv_id {
            out.entry(id.clone())
                .or_insert_with(|| format!("{}.{}", slide.id, shape.local));
        }
    }
    Ok(out)
}

fn thread(
    node: &Element,
    slide_id: u32,
    shapes: &BTreeMap<String, String>,
    names: &BTreeMap<String, String>,
) -> Thread {
    let anchor = elements(node).filter(|e| local(e) == "deMkLst").last();
    let shape = anchor
        .and_then(marker)
        .and_then(|m| attr(m, "id"))
        .and_then(|id| shapes.get(id).cloned());
    let name = |e: &Element| {
        names
            .get(attr(e, "authorId").unwrap_or_default())
            .cloned()
            .unwrap_or_default()
    };
    let replies = first(node, "replyLst")
        .map(|list| {
            elements(list)
                .filter(|e| local(e) == "reply")
                .map(|reply| Reply {
                    id: attr(reply, "id").unwrap_or_default().to_owned(),
                    author: name(reply),
                    created: attr(reply, "created").unwrap_or_default().to_owned(),
                    text: text_of(first(reply, "txBody")),
                })
                .collect()
        })
        .unwrap_or_default();
    let id = attr(node, "id").unwrap_or_default().to_owned();
    Thread {
        address: address_of(&id),
        id,
        slide_id,
        shape,
        author: name(node),
        created: attr(node, "created").unwrap_or_default().to_owned(),
        text: text_of(first(node, "txBody")),
        done: attr(node, "status") == Some("resolved"),
        replies,
        legacy: false,
    }
}

/// `package` without the comment authors no comment on `slides` names any more, modern and
/// legacy (each `authorId` of a thread, a reply or a legacy comment is a name): an authors
/// part left listing none released with its relationship and content type, as a deck that
/// never had a comment is (round 61: an uploaded deck keeps no name of its reviewers). What
/// it decided on is in the [`Released`] (every slide's comments, the authors parts).
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn without_unused_authors(
    package: &Package,
    presentation: &str,
    slides: &[SlideEntry],
) -> Result<Released, SlidesError> {
    let mut out = Released {
        package: package.clone(),
        changed: BTreeSet::new(),
        removed: BTreeSet::new(),
        unreferenced: BTreeSet::new(),
        read: BTreeSet::from([rels_for(presentation)]),
        extensions: BTreeSet::new(),
    };
    // the ids each kind of comment names, read from every slide's comments
    let (mut modern, mut legacy) = (BTreeSet::new(), BTreeSet::new());
    for slide in slides {
        out.read.insert(rels_for(&slide.part));
        let parts = [
            (comments_part(package, &slide.part)?, &mut modern),
            (legacy_part(package, &slide.part)?, &mut legacy),
        ];
        for (part, named) in parts {
            let Some(part) = part else { continue };
            out.read.insert(part.clone());
            author_ids(xml(package, &part)?.root(), named);
        }
    }
    let named = [modern, legacy];
    for ((rel_type, tag), named) in [(REL_AUTHORS, "author"), (REL_LEGACY_AUTHORS, "cmAuthor")]
        .into_iter()
        .zip(&named)
    {
        let Some(part) = related(&out.package, presentation, rel_type)? else {
            continue;
        };
        out.read.insert(part.clone());
        let tree = xml(&out.package, &part)?;
        let unused = |e: &Element| local(e) == tag && attr(e, "id").is_none_or(|id| !named.contains(id));
        if !elements(tree.root()).any(unused) {
            continue;
        }
        if elements(tree.root()).any(|e| local(e) == tag && !unused(e)) {
            let root = removed_keeping_layout(tree.root(), unused);
            out.package = out.package.with_tree(&part, tree.with_root(Arc::new(root)))?;
            out.changed.insert(part);
            continue;
        }
        let ids: Vec<String> = out
            .package
            .relationships(presentation)?
            .iter()
            .filter(|r| r.rel_type == rel_type && r.target_part.as_deref() == Some(part.as_str()))
            .map(|r| r.id.clone())
            .collect();
        let released = release(&out.package, presentation, &ids)?;
        out.package = released.package;
        out.changed.extend(released.changed);
        out.removed.extend(released.removed);
        out.unreferenced.extend(released.unreferenced);
        out.read.extend(released.read);
        out.extensions.extend(released.extensions);
    }
    Ok(out)
}

/// Every `authorId` in `root` (a thread's, each reply's; a legacy comment's).
fn author_ids(root: &Element, out: &mut BTreeSet<String>) {
    for element in elements(root) {
        if let Some(id) = attr(element, "authorId") {
            out.insert(id.to_owned());
        }
        author_ids(element, out);
    }
}

/// The legacy authors: id to name.
fn legacy_authors(package: &Package, presentation: &str) -> Result<BTreeMap<String, String>, SlidesError> {
    let Some(part) = related(package, presentation, REL_LEGACY_AUTHORS)? else {
        return Ok(BTreeMap::new());
    };
    let tree = xml(package, &part)?;
    Ok(elements(tree.root())
        .filter(|e| local(e) == "cmAuthor")
        .filter_map(|e| {
            Some((
                attr(e, "id")?.to_owned(),
                attr(e, "name").unwrap_or_default().to_owned(),
            ))
        })
        .collect())
}

fn legacy(node: &Element, slide_id: u32, names: &BTreeMap<String, String>) -> Thread {
    let author = attr(node, "authorId").unwrap_or_default();
    // `dt` is written without a zone (`2026-06-01T12:30:00.000`): to the second, as UTC
    let created = attr(node, "dt")
        .and_then(|dt| dt.get(..19))
        .map(|dt| format!("{dt}Z"))
        .unwrap_or_default();
    Thread {
        address: format!("c:L{author}.{}", attr(node, "idx").unwrap_or_default()),
        id: String::new(),
        slide_id,
        shape: None,
        author: names.get(author).cloned().unwrap_or_default(),
        created,
        text: first(node, "text").map(text).unwrap_or_default(),
        done: false,
        replies: Vec::new(),
        legacy: true,
    }
}

/// A modern comment an address (`c:3F2A9C1B`, any case) or GUID names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// The comments part holding it.
    pub part: String,
    /// Its slide.
    pub slide: SlideEntry,
    /// Its thread's GUID.
    pub thread: String,
    /// Its own GUID (the thread's, or a reply's).
    pub node: String,
}

impl Located {
    /// Whether it is a thread (not a reply).
    #[must_use]
    pub fn is_thread(&self) -> bool {
        self.thread == self.node
    }
}

/// The comment `identifier` names: `None` where none does, or more than one.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn locate(package: &Package, slides: &[SlideEntry], identifier: &str) -> Result<Option<Located>, SlidesError> {
    let key = identifier.trim();
    let key = key.strip_prefix("c:").unwrap_or(key);
    let key = key.trim_matches(|c| c == '{' || c == '}').to_uppercase();
    if key.is_empty() {
        return Ok(None);
    }
    let mut found = Vec::new();
    for slide in slides {
        let Some(part) = comments_part(package, &slide.part)? else {
            continue;
        };
        let tree = xml(package, &part)?;
        for cm in elements(tree.root()).filter(|e| local(e) == "cm") {
            let thread = attr(cm, "id").unwrap_or_default();
            let replies = first(cm, "replyLst")
                .into_iter()
                .flat_map(elements)
                .filter(|e| local(e) == "reply");
            for node in std::iter::once(cm).chain(replies) {
                let id = attr(node, "id").unwrap_or_default();
                let guid = id.trim_matches(|c| c == '{' || c == '}').to_uppercase();
                if guid == key || guid.chars().take(8).collect::<String>() == key {
                    found.push(Located {
                        part: part.clone(),
                        slide: slide.clone(),
                        thread: thread.to_owned(),
                        node: id.to_owned(),
                    });
                }
            }
        }
    }
    Ok((found.len() == 1).then(|| found.remove(0)))
}

/// How a new comment is written: by `author` at `created` (UTC, `2026-01-05T09:00:00Z`), its
/// text marked `language`.
#[derive(Debug, Clone, Copy)]
pub struct Writing<'a> {
    /// The author's name.
    pub author: &'a str,
    /// When.
    pub created: &'a str,
    /// The text's language.
    pub language: &'a str,
}

/// The shape a new thread is anchored to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeAnchor {
    /// Its address (`256.3`).
    pub address: String,
    /// Its moniker's local name (`spMk`).
    pub moniker: &'static str,
    /// Its `cNvPr` id.
    pub cnv_id: String,
    /// Its `a16:creationId`, where it has one.
    pub creation: Option<String>,
}

impl ShapeAnchor {
    /// The anchor of the shape `element` at `address` (its `cNvPr` id `cnv_id`); `None` where
    /// it is of no kind a moniker names, or has no id.
    #[must_use]
    pub fn of(element: &Element, address: &str, cnv_id: Option<&str>) -> Option<ShapeAnchor> {
        let moniker = MONIKERS.iter().find(|(kind, _)| *kind == local(element))?.1;
        Some(ShapeAnchor {
            address: address.to_owned(),
            moniker,
            cnv_id: cnv_id?.to_owned(),
            creation: creation_id(element),
        })
    }
}

/// The comments part of the slide `slide_part` in `package` with each thread that `from`
/// (another editor's version of the deck) has not anchored to the shapes it was on, given the
/// `cNvPr` ids renumbered on the slide (`ids`: before, and after); with its name. `None` where no
/// such thread is on one.
///
/// # Errors
/// The package's for a part it cannot read.
pub fn anchors_following(
    package: &Package,
    from: &Package,
    slide_part: &str,
    ids: &BTreeMap<String, u64>,
) -> Result<Option<(String, Tree)>, SlidesError> {
    let Some(part) = comments_part(package, slide_part)? else {
        return Ok(None);
    };
    let theirs = match comments_part(from, slide_part)? {
        Some(part) => Some(xml(from, &part)?),
        None => None,
    };
    let theirs: BTreeSet<&str> = theirs
        .iter()
        .flat_map(|tree| elements(tree.root()).filter_map(|cm| attr(cm, "id")))
        .collect();
    let tree = xml(package, &part)?;
    let mut changed = false;
    let mut children = tree.root().children().to_vec();
    for node in &mut children {
        let Some(cm) = node.as_element().filter(|e| local(e) == "cm") else {
            continue;
        };
        if attr(cm, "id").is_some_and(|id| theirs.contains(id)) {
            continue;
        }
        let anchored = rebuilt(cm, &mut Vec::new(), &mut |element, _| {
            let id = MONIKERS
                .iter()
                .any(|(_, moniker)| *moniker == local(element))
                .then(|| ids.get(attr(element, "id")?))??;
            changed = true;
            Some(with_attribute(element, "id", &id.to_string()))
        });
        *node = Node::Element(Arc::new(anchored));
    }
    let root = || tree.root().with_children(Children::from_vec(children));
    Ok(changed.then(|| (part, tree.with_root(Arc::new(root())))))
}

/// The `a16:creationId` `element` (itself included) holds: the first.
fn creation_id(element: &Element) -> Option<String> {
    if matches!(local(element), "ext") && attr(element, "uri") == Some(SHAPE_CREATION_URI) {
        if let Some(value) = first(element, "creationId")
            .and_then(|n| attr(n, "id"))
            .filter(|v| !v.is_empty())
        {
            return Some(value.to_owned());
        }
    }
    elements(element).find_map(creation_id)
}

/// `Dana Reviewer` -> `DR`: the first letter of each word, at most three.
fn initials_of(name: &str) -> String {
    let spaced = name.replace('-', " ");
    let letters: String = spaced
        .split(ooxml_base::pystr::py_space)
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphabetic())
        .take(3)
        .collect();
    let out = letters.to_uppercase();
    if out.is_empty() {
        name.chars().take(1).collect::<String>().to_uppercase()
    } else {
        out
    }
}

/// `package` with `name` among the authors (the authors part made where there is none);
/// its id.
fn with_author(package: &Package, presentation: &str, name: &str) -> Result<(Package, String), SlidesError> {
    let (mut package, part) = match related(package, presentation, REL_AUTHORS)? {
        Some(part) => (package.clone(), part),
        None => {
            let part = if package.has_part("ppt/authors.xml") {
                unused_name(package, "ppt/authors{n}.xml")
            } else {
                "ppt/authors.xml".to_owned()
            };
            let root = Owned::named(Some("p188"), "authorLst", Some(P188))
                .declaring("a", A)
                .declaring("r", R)
                .declaring("p188", P188);
            let made = package.with_new_tree(&part, Tree::from_root(Arc::new(root.close())));
            let made = with_override(&made, &part, CT_AUTHORS)?;
            let (made, _) = with_relationship(&made, presentation, REL_AUTHORS, &part)?;
            (made, part)
        }
    };
    let tree = xml(&package, &part)?;
    if let Some(id) = elements(tree.root())
        .filter(|e| local(e) == "author")
        .find(|e| attr(e, "name") == Some(name))
        .and_then(|e| attr(e, "id"))
    {
        return Ok((package, id.to_owned()));
    }
    let id = braced_upper(&uuid5(&IDS, &format!("author:{name}")));
    let mut root = Owned::open(tree.root());
    root.push(
        Owned::named(Some("p188"), "author", Some(P188))
            .with_attr("id", &id)
            .with_attr("name", name)
            .with_attr("initials", &initials_of(name))
            .with_attr("userId", name)
            .with_attr("providerId", "None"),
    );
    package = package.with_tree(&part, tree.with_root(Arc::new(root.close())))?;
    Ok((package, id))
}

/// The first eight hex digits of every comment's and reply's GUID.
fn used_ids(package: &Package, slides: &[SlideEntry]) -> Result<BTreeSet<String>, SlidesError> {
    let mut used = BTreeSet::new();
    for slide in slides {
        let Some(part) = comments_part(package, &slide.part)? else {
            continue;
        };
        let tree = xml(package, &part)?;
        for cm in elements(tree.root()).filter(|e| local(e) == "cm") {
            let replies = first(cm, "replyLst")
                .into_iter()
                .flat_map(elements)
                .filter(|e| local(e) == "reply");
            for node in std::iter::once(cm).chain(replies) {
                let id = attr(node, "id")
                    .unwrap_or_default()
                    .trim_matches(|c| c == '{' || c == '}');
                used.insert(id.chars().take(8).collect::<String>().to_uppercase());
            }
        }
    }
    Ok(used)
}

/// A new GUID from `seed` whose first eight digits no comment has.
fn new_id(package: &Package, slides: &[SlideEntry], seed: &str) -> Result<String, SlidesError> {
    let used = used_ids(package, slides)?;
    let mut counter = 0u64;
    loop {
        let id = braced_upper(&uuid5(&IDS, &format!("{seed}:{counter}")));
        if !used.contains(id.get(1..9).unwrap_or_default()) {
            return Ok(id);
        }
        counter += 1;
    }
}

/// `p188:txBody` of `text`: a paragraph per line, `\v` a line break.
fn body(text: &str, language: &str) -> Owned {
    let mut body = Owned::named(Some("p188"), "txBody", Some(P188))
        .with(a("bodyPr"))
        .with(a("lstStyle"));
    for line in text.split('\n') {
        let mut paragraph = a("p");
        for (index, piece) in line.split('\u{b}').enumerate() {
            if index > 0 {
                paragraph.push(a("br"));
            }
            if !piece.is_empty() {
                paragraph.push(
                    a("r")
                        .with(a("rPr").with_attr("lang", language))
                        .with(a("t").with_text(piece)),
                );
            }
        }
        if paragraph.is_empty() {
            paragraph.push(a("endParaRPr").with_attr("lang", language));
        }
        body.push(paragraph);
    }
    body
}

/// `<prefix:local>` declaring its own prefix, as PowerPoint writes the monikers.
fn declared(prefix: &str, namespace: &str, name: &str) -> Owned {
    Owned::named(Some(prefix), name, Some(namespace)).declaring(prefix, namespace)
}

/// The number of `slide`'s `p14:creationId`, 0 where it has none.
fn slide_creation(package: &Package, slide: &SlideEntry) -> Result<u32, SlidesError> {
    let id = creation_id_of(xml(package, &slide.part)?.root());
    Ok(id.and_then(|id| id.parse().ok()).unwrap_or(0))
}

/// `package` with a comments part for `slide` (made, related and named in the slide's
/// extensions where it has none); its name.
fn with_comments_part(package: &Package, slide: &SlideEntry) -> Result<(Package, String), SlidesError> {
    if let Some(part) = comments_part(package, &slide.part)? {
        return Ok((package.clone(), part));
    }
    let name = format!(
        "ppt/comments/modernComment_{:X}_{:X}.xml",
        slide.id,
        slide_creation(package, slide)?
    );
    let part = if package.has_part(&name) {
        unused_name(package, &format!("ppt/comments/modernComment_{:X}_{{n}}.xml", slide.id))
    } else {
        name
    };
    let root = Owned::named(Some("p188"), "cmLst", Some(P188))
        .declaring("a", A)
        .declaring("r", R)
        .declaring("p188", P188);
    let made = package.with_new_tree(&part, Tree::from_root(Arc::new(root.close())));
    let made = wired(&made, &slide.part, &part)?;
    Ok((made, part))
}

/// Whether `element` is the slide's `p:ext` naming its comments part.
#[must_use]
pub fn is_comment_rel(element: &Element) -> bool {
    local(element) == "ext" && attr(element, "uri") == Some(COMMENT_REL_URI)
}

/// `package` with the modern comments part `part` wired to the slide `slide`: declared,
/// related from it, and named in its extensions once -- in its first extension list (a later
/// one's extensions moved into it), before the others where it is new (measured: before the
/// slide's creation id); another `commentRel` extension, or one naming another relationship,
/// dropped.
fn wired(package: &Package, slide: &str, part: &str) -> Result<Package, SlidesError> {
    let made = with_override(package, part, CT_COMMENTS)?;
    let (made, rid) = with_relationship(&made, slide, REL_COMMENTS, part)?;
    let tree = xml(&made, slide)?;
    let mut root = Owned::open(tree.root());
    let lists = root.places("extLst");
    let list = match lists.first() {
        Some(&at) => at,
        None => {
            root.push(crate::new_parts::p("extLst"));
            root.place("extLst").unwrap_or_default()
        }
    };
    for &later in lists.iter().skip(1).rev() {
        if let Some(mut extra) = root.remove(later) {
            if let Some(first) = root.at(list) {
                first.take_elements(&mut extra);
            }
        }
    }
    let names = |e: &Element| {
        elements(e)
            .find(|c| local(c) == "commentRel")
            .and_then(|c| c.attribute(Some(R), "id"))
            == Some(rid.as_str())
    };
    if let Some(list) = root.at(list) {
        let rels: Vec<(usize, bool)> = list
            .places("ext")
            .into_iter()
            .filter_map(|at| list.read(at).filter(|e| is_comment_rel(e)).map(|e| (at, names(&e))))
            .collect();
        let kept = rels.iter().find(|(_, named)| *named).map(|(at, _)| *at);
        for (at, _) in rels.iter().rev() {
            if Some(*at) != kept {
                list.remove(*at);
            }
        }
        if kept.is_none() {
            let extension = crate::new_parts::p("ext")
                .with_attr("uri", COMMENT_REL_URI)
                .with(declared("p188", P188, "commentRel").with_ns_attr(("r", R), "id", &rid));
            let at = list.first_after_text();
            list.insert(at, extension);
        }
    }
    let after = root.close();
    if after == **tree.root() {
        return Ok(made);
    }
    Ok(made.with_tree(slide, tree.with_root(Arc::new(after)))?)
}

/// `package` with the slide `slide`'s modern comments as the part `part` now holds them
/// (another editor's version merged in, `merge`): wired to it ([`wired`]) where it holds a
/// thread; else without it, its relationship, its declaration and the slide's extension, as
/// a slide whose last thread is deleted is left.
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn rewired(package: &Package, slide: &str, part: &str) -> Result<Package, SlidesError> {
    let threads = package
        .tree(part)?
        .is_some_and(|tree| elements(tree.root()).any(|e| local(e) == "cm"));
    if threads {
        return wired(package, slide, part);
    }
    without_comments(package, slide)
}

/// `package` with a new thread on `slide` (or on its shape `shape`) saying `text`; its GUID.
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn with_thread(
    package: &Package,
    presentation: &str,
    slides: &[SlideEntry],
    slide: &SlideEntry,
    shape: Option<&ShapeAnchor>,
    text: &str,
    writing: Writing<'_>,
) -> Result<(Package, String), SlidesError> {
    let (package, author) = with_author(package, presentation, writing.author)?;
    let (package, part) = with_comments_part(&package, slide)?;
    let seed = format!(
        "cm:{}:{}:{}:{}:{text}",
        slide.id,
        shape.map(|s| s.address.as_str()).unwrap_or_default(),
        writing.author,
        writing.created
    );
    let id = new_id(&package, slides, &seed)?;
    let cid = slide_creation(&package, slide)?.to_string();
    let sld_id = slide.id.to_string();
    let anchor = match shape {
        None => declared("pc", PC, "sldMkLst")
            .with(Owned::named(Some("pc"), "docMk", Some(PC)))
            .with(
                Owned::named(Some("pc"), "sldMk", Some(PC))
                    .with_attr("cId", &cid)
                    .with_attr("sldId", &sld_id),
            ),
        Some(shape) => declared("ac", AC, "deMkLst")
            .with(declared("pc", PC, "docMk"))
            .with(
                declared("pc", PC, "sldMk")
                    .with_attr("cId", &cid)
                    .with_attr("sldId", &sld_id),
            )
            .with(
                Owned::named(Some("ac"), shape.moniker, Some(AC))
                    .with_attr("id", &shape.cnv_id)
                    .with_attr("creationId", shape.creation.as_deref().unwrap_or(NIL_GUID)),
            ),
    };
    let thread = Owned::named(Some("p188"), "cm", Some(P188))
        .with_attr("id", &id)
        .with_attr("authorId", &author)
        .with_attr("created", writing.created)
        .with(anchor)
        .with(body(text, writing.language));
    let tree = xml(&package, &part)?;
    let mut root = Owned::open(tree.root());
    // measured: threads in order of created
    let later = root.places("cm").into_iter().find(|at| {
        root.read(*at)
            .is_some_and(|cm| attr(&cm, "created").unwrap_or_default() > writing.created)
    });
    match later {
        Some(at) => root.insert(at, thread),
        None => root.push(thread),
    }
    let package = package.with_tree(&part, tree.with_root(Arc::new(root.close())))?;
    Ok((package, id))
}

/// `package` with the part `part`'s thread `thread` changed by `change`.
fn with_changed_thread(
    package: &Package,
    part: &str,
    thread: &str,
    change: impl FnOnce(&mut Owned),
) -> Result<Package, SlidesError> {
    let tree = xml(package, part)?;
    let mut root = Owned::open(tree.root());
    let at = root
        .places("cm")
        .into_iter()
        .find(|at| root.read(*at).is_some_and(|cm| attr(&cm, "id") == Some(thread)));
    if let Some(cm) = at.and_then(|at| root.at(at)) {
        change(cm);
    }
    Ok(package.with_tree(part, tree.with_root(Arc::new(root.close())))?)
}

/// `package` with a reply at the end of the thread `located` names; its GUID.
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn with_reply(
    package: &Package,
    presentation: &str,
    slides: &[SlideEntry],
    located: &Located,
    text: &str,
    writing: Writing<'_>,
) -> Result<(Package, String), SlidesError> {
    let (package, author) = with_author(package, presentation, writing.author)?;
    let seed = format!("reply:{}:{}:{}:{text}", located.thread, writing.author, writing.created);
    let id = new_id(&package, slides, &seed)?;
    let reply = Owned::named(Some("p188"), "reply", Some(P188))
        .with_attr("id", &id)
        .with_attr("authorId", &author)
        .with_attr("created", writing.created)
        .with(body(text, writing.language));
    let package = with_changed_thread(&package, &located.part, &located.thread, |cm| {
        if cm.place("replyLst").is_none() {
            let list = Owned::named(Some("p188"), "replyLst", Some(P188));
            match cm.place("txBody") {
                Some(at) => cm.insert(at, list),
                None => cm.push(list),
            }
        }
        if let Some(list) = cm.child("replyLst") {
            list.push(reply);
        }
    })?;
    Ok((package, id))
}

/// `package` with the thread `located` names resolved, or open again.
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn with_status(package: &Package, located: &Located, resolved: bool) -> Result<Package, SlidesError> {
    with_changed_thread(package, &located.part, &located.thread, |cm| {
        if !resolved {
            cm.remove_attr("status");
            return;
        }
        // measured attribute order: id, authorId, status, then the rest
        let element = cm.clone().close();
        let rest: Vec<(String, String)> = element
            .attributes()
            .iter()
            .filter(|a| a.name.namespace().is_none() && !matches!(a.name.local(), "id" | "authorId"))
            .map(|a| (a.name.local().to_owned(), a.value.to_string()))
            .collect();
        for (name, _) in &rest {
            cm.remove_attr(name);
        }
        cm.set_attr("status", "resolved");
        for (name, value) in rest.iter().filter(|(n, _)| n != "status") {
            cm.set_attr(name, value);
        }
    })
}

/// `package` with the text of the comment or reply `located` names replaced.
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn with_text(package: &Package, located: &Located, text: &str, language: &str) -> Result<Package, SlidesError> {
    let node = located.node.clone();
    let is_thread = located.is_thread();
    with_changed_thread(package, &located.part, &located.thread, |cm| {
        let target = if is_thread {
            Some(cm)
        } else {
            cm.child("replyLst").and_then(|list| {
                let at = list
                    .places("reply")
                    .into_iter()
                    .find(|at| list.read(*at).is_some_and(|r| attr(&r, "id") == Some(node.as_str())))?;
                list.at(at)
            })
        };
        if let Some(target) = target {
            match target.place("txBody") {
                Some(at) => {
                    target.remove(at);
                    target.insert(at, body(text, language));
                }
                None => target.push(body(text, language)),
            }
        }
    })
}

/// `package` without the thread (its replies too) or the reply `located` names; a slide left
/// without threads loses its comments part.
///
/// # Errors
/// The package's error for a part it cannot read or write.
pub fn without_comment(package: &Package, located: &Located) -> Result<Package, SlidesError> {
    let tree = xml(package, &located.part)?;
    let mut root = Owned::open(tree.root());
    let at = root.places("cm").into_iter().find(|at| {
        root.read(*at)
            .is_some_and(|cm| attr(&cm, "id") == Some(located.thread.as_str()))
    });
    if let Some(at) = at {
        if located.is_thread() {
            root.remove_with_tail(at);
        } else if let Some(cm) = root.at(at) {
            if let Some(list_at) = cm.place("replyLst") {
                if let Some(list) = cm.at(list_at) {
                    let reply = list.places("reply").into_iter().find(|r| {
                        list.read(*r)
                            .is_some_and(|e| attr(&e, "id") == Some(located.node.as_str()))
                    });
                    if let Some(reply) = reply {
                        list.remove_with_tail(reply);
                    }
                }
                if cm.read(list_at).is_some_and(|l| l.child_elements().next().is_none()) {
                    cm.remove_with_tail(list_at);
                }
            }
        }
    }
    let left = root.places("cm").len();
    let package = package.with_tree(&located.part, tree.with_root(Arc::new(root.close())))?;
    if left > 0 {
        return Ok(package);
    }
    without_comments(&package, &located.slide.part)
}
