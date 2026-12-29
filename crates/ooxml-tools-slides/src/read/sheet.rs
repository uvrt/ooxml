//! Owns: the shapes of one slide, layout or master as the reads list them ([`Sheet`]: every
//! shape of the part's tree, a group before its members, each with its address, kind,
//! placeholder, frame and text, as pptx-agent 0.1's `Shape` reads them), and a layout's
//! placeholders with their boxes ([`Sheet::placeholders`]).
//!
//! The member of an `mc:AlternateContent` PowerPoint draws is a shape like any other
//! (`ooxml_slides::tree_members`; decision `alternate-content-drawn-2026-12-02`): 0.1 read
//! none, so its address is the only one 0.1 does not have.
//!
//! A layout placeholder with no frame of its own takes the frame of the master placeholder it
//! inherits from, matched as the resolver matches it (`ooxml_slides_layout::placeholder`,
//! measured in PowerPoint: the one master placeholder of its kind). 0.1 took the first of the
//! kind and read every type but a title's, date's, footer's, number's and header's as a body
//! (decision `describe-placeholder-box-2026-12-02`; on the 423 decks 0.1 reads, no box differs).
//!
//! Must not: change a part, or resolve a shape's look (the resolver's).

use ooxml_base::pyfmt::round2;
use ooxml_base::pystr::py_int;
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_slides::{tree_members, Deck, ShapeIndex, SlidesError, EMU_PER_POINT};
use ooxml_slides_layout::placeholder::master_type_matches;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Element, Tree};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::Arc;

/// Each shape element and the element its `p:nvPr` is under.
const KINDS: [(&str, &str); 5] = [
    ("sp", "nvSpPr"),
    ("pic", "nvPicPr"),
    ("cxnSp", "nvCxnSpPr"),
    ("grpSp", "nvGrpSpPr"),
    ("graphicFrame", "nvGraphicFramePr"),
];

/// A frame, EMU: left, top, width, height.
pub(crate) type Frame = (i64, i64, i64, i64);

/// One shape of a sheet.
pub(crate) struct Shape<'t> {
    /// The element.
    pub element: &'t Element,
    /// Whether it is a member of the tree itself, not of a group.
    pub top: bool,
    /// Its local id (`3`, `3#0-2`), where the index has it.
    pub local: Option<String>,
    /// Its `p:ph`.
    pub placeholder: Option<&'t Element>,
    /// Its index path in the part's shape tree as the resolver reads it (an
    /// `mc:AlternateContent` holding a member is one member there).
    pub path: Vec<usize>,
}

impl Shape<'_> {
    /// `sp`, `pic`, `cxnSp`, `grpSp` or `graphicFrame`.
    pub fn kind(&self) -> &str {
        local(self.element)
    }

    /// Its placeholder type as stated (`None`: a content placeholder).
    pub fn placeholder_type(&self) -> Option<&str> {
        self.placeholder.and_then(|ph| attr(ph, "type"))
    }

    /// Whether it is hidden (`cNvPr@hidden`).
    pub fn hidden(&self) -> bool {
        let holder = KINDS.iter().find(|(tag, _)| *tag == self.kind());
        let own = holder.and_then(|(_, holder)| child(child(self.element, holder)?, "cNvPr"));
        matches!(own.and_then(|own| attr(own, "hidden")), Some("1" | "true"))
    }

    /// Its own preset geometry (0.1's `Shape.preset`): the preset's name, `custom` for a
    /// freeform, `None` without geometry of its own.
    pub fn preset(&self) -> Option<&str> {
        let properties = child(self.element, "spPr")?;
        if let Some(geometry) = child(properties, "prstGeom") {
            return attr(geometry, "prst");
        }
        child(properties, "custGeom").map(|_| "custom")
    }

    /// All its text, raw: paragraphs joined by `\n`, a line break read as `\n` (0.1's
    /// `Shape.text`); empty for a shape without a text body of its own.
    pub fn text(&self) -> String {
        let Some(body) = child(self.element, "txBody") else {
            return String::new();
        };
        let paragraphs: Vec<String> = elements(body)
            .filter(|p| local(p) == "p")
            .map(|p| {
                let mut out = String::new();
                every(p, &mut |node| match local(node) {
                    "t" => out.push_str(&ooxml_xml::view::text(node)),
                    "br" => out.push('\n'),
                    _ => {}
                });
                out
            })
            .collect();
        paragraphs.join("\n")
    }

    /// Its own `a:xfrm` (a graphic frame's `p:xfrm`).
    pub fn xfrm(&self) -> Option<&Element> {
        match self.kind() {
            "graphicFrame" => child(self.element, "xfrm"),
            "grpSp" => child(self.element, "grpSpPr").and_then(|p| child(p, "xfrm")),
            _ => child(self.element, "spPr").and_then(|p| child(p, "xfrm")),
        }
    }

    /// Whether its own frame is turned.
    pub fn turned(&self) -> bool {
        let rotation = self.xfrm().and_then(|x| attr(x, "rot"));
        rotation.is_some_and(|r| r.trim() != "0")
    }

    /// Its frame as its own `a:xfrm` states it whole (0.1's `frame_of`): an `a:off` and an
    /// `a:ext`, a missing coordinate 0.
    pub fn own_frame(&self) -> Option<Frame> {
        let xfrm = self.xfrm()?;
        let (off, ext) = (child(xfrm, "off")?, child(xfrm, "ext")?);
        let number = |e: &Element, name: &str| attr(e, name).map_or(Some(0), py_int);
        Some((
            number(off, "x")?,
            number(off, "y")?,
            number(ext, "cx")?,
            number(ext, "cy")?,
        ))
    }

    /// Its frame coordinate by coordinate, each its own where stated, else `inherited`'s
    /// (0.1's `Shape.bounds`); `None` where one is known from neither.
    pub fn bounds(&self, inherited: Option<Frame>) -> Option<Frame> {
        let xfrm = self.xfrm();
        let own = |holder: &str, name: &str| {
            xfrm.and_then(|x| child(x, holder))
                .and_then(|e| attr(e, name))
                .and_then(py_int)
        };
        let pick = |own: Option<i64>, from: fn(Frame) -> i64| own.or_else(|| inherited.map(from));
        Some((
            pick(own("off", "x"), |f| f.0)?,
            pick(own("off", "y"), |f| f.1)?,
            pick(own("ext", "cx"), |f| f.2)?,
            pick(own("ext", "cy"), |f| f.3)?,
        ))
    }
}

/// One part's shapes.
pub(crate) struct Sheet {
    tree: Option<Tree>,
    index: Arc<ShapeIndex>,
}

impl Sheet {
    /// The shapes of `part` of `deck`.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn of(deck: &Deck, part: &str) -> Result<Sheet, SlidesError> {
        Ok(Sheet {
            tree: deck.package().tree(part)?,
            index: deck.shape_index(part)?,
        })
    }

    /// Every shape, in document order, a group before its members.
    pub fn shapes(&self) -> Vec<Shape<'_>> {
        let mut out = Vec::new();
        flatten(self.members(), &mut out);
        out
    }

    /// The addresses of its shapes by index path, `of` before the dot (`257.3`, `L7.3`).
    pub fn addresses(&self, of: impl Display) -> HashMap<Vec<usize>, String> {
        let shapes = self.shapes().into_iter();
        shapes
            .filter_map(|s| Some((s.path.clone(), format!("{of}.{}", s.local?))))
            .collect()
    }

    /// The tree's own shapes, each group with its members.
    pub fn members(&self) -> Vec<Member<'_>> {
        let Some(root) = self.tree.as_ref().map(|t| &**t.root()) else {
            return Vec::new();
        };
        let common = child(root, "cSld");
        let reading = Compatibility::powerpoint().along([Some(root), common].into_iter().flatten());
        common
            .and_then(|c| child(c, "spTree"))
            .map(|t| self.walk(t, &reading, &mut Vec::new(), &mut Vec::new()))
            .unwrap_or_default()
    }

    /// The part's root element.
    pub fn root(&self) -> Option<&Element> {
        self.tree.as_ref().map(|t| &**t.root())
    }

    fn walk<'t>(
        &'t self,
        container: &'t Element,
        reading: &Compatibility,
        path: &mut Vec<usize>,
        tree_path: &mut Vec<usize>,
    ) -> Vec<Member<'t>> {
        let mut out = Vec::new();
        for found in tree_members(container, reading) {
            let member = found.element;
            let Some((_, holder)) = KINDS.iter().find(|(tag, _)| *tag == local(member)) else {
                continue;
            };
            path.push(found.index);
            tree_path.push(found.tree_index);
            let placeholder = child(member, holder)
                .and_then(|h| child(h, "nvPr"))
                .and_then(|n| child(n, "ph"));
            let members = if local(member) == "grpSp" {
                self.walk(member, &found.reading, path, tree_path)
            } else {
                Vec::new()
            };
            out.push(Member {
                shape: Shape {
                    element: member,
                    top: path.len() == 1,
                    local: self.index.local_at(path).map(str::to_owned),
                    placeholder,
                    path: tree_path.clone(),
                },
                members,
            });
            path.pop();
            tree_path.pop();
        }
        out
    }
}

/// A shape with its members (a group's).
pub(crate) struct Member<'t> {
    /// The shape.
    pub shape: Shape<'t>,
    /// A group's members, in order.
    pub members: Vec<Member<'t>>,
}

fn flatten<'t>(members: Vec<Member<'t>>, out: &mut Vec<Shape<'t>>) {
    for member in members {
        out.push(member.shape);
        flatten(member.members, out);
    }
}

/// A shape's address on a sheet (`256.3`, `L2.5`).
pub(crate) fn address(sheet: &str, local: Option<&str>) -> Value {
    local.map_or(Value::Null, |l| Value::from(format!("{sheet}.{l}")))
}

/// A layout's placeholder as `describe` lists it.
pub(crate) struct Placeholder {
    /// Its type as stated (`None`: content).
    pub kind: Option<String>,
    /// Its `idx`, where a whole number.
    pub idx: Option<i64>,
    /// Its frame: its own, else the master placeholder's it inherits from.
    pub bounds: Option<Frame>,
    /// Its local id.
    pub local: Option<String>,
    /// Its custom prompt, where it has one.
    pub prompt: Option<String>,
}

/// The frame a layout placeholder of type `kind` (`None`: `obj`) inherits from `master`'s
/// placeholders: the one master placeholder of its kind.
pub(crate) fn master_frame(master: &[Shape<'_>], kind: Option<&str>) -> Option<Frame> {
    let wanted = kind.unwrap_or("obj");
    let mut found = master
        .iter()
        .filter(|s| s.top && s.placeholder.is_some())
        .filter(|s| master_type_matches(s.placeholder_type().unwrap_or("obj"), wanted));
    let first = found.next()?;
    found.next().is_none().then(|| first.own_frame()).flatten()
}

/// The top-level placeholders of a layout's `shapes`, in order, over its master's.
pub(crate) fn placeholders(shapes: &[Shape<'_>], master: &[Shape<'_>]) -> Vec<Placeholder> {
    shapes
        .iter()
        .filter(|s| s.top)
        .filter_map(|shape| {
            let ph = shape.placeholder?;
            let kind = attr(ph, "type").map(str::to_owned);
            let idx = attr(ph, "idx")
                .filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|i| i.parse().ok());
            let custom = matches!(attr(ph, "hasCustomPrompt"), Some("1" | "true"));
            Some(Placeholder {
                bounds: shape.own_frame().or_else(|| master_frame(master, kind.as_deref())),
                kind,
                idx,
                local: shape.local.clone(),
                prompt: custom.then(|| shape.text()),
            })
        })
        .collect()
}

/// EMU as points, two decimals.
pub(crate) fn pt(emu: i64) -> Value {
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    Value::from(round2(emu as f64 / EMU_PER_POINT))
}

/// A frame as `{x, y, w, h}` in points.
pub(crate) fn box_pt(frame: Option<Frame>) -> Value {
    let Some((x, y, w, h)) = frame else {
        return Value::Null;
    };
    let mut out = Map::new();
    out.insert("x".into(), pt(x));
    out.insert("y".into(), pt(y));
    out.insert("w".into(), pt(w));
    out.insert("h".into(), pt(h));
    Value::Object(out)
}

/// `visit` on `root` and each element under it, in document order.
fn every<'a>(root: &'a Element, visit: &mut impl FnMut(&'a Element)) {
    visit(root);
    for child in root.child_elements() {
        every(child, visit);
    }
}
