//! Owns: a `w:drawing` as layout reads it -- docx2svg's `parse.drawing` and the drawing
//! parts of its document reader: an inline drawing's mark (`drawing:cx:cy:l:t:r:b`, its
//! extent and effect extent, EMU), what it shows (a picture by relationship, or a shape,
//! group, chart or SmartArt), a floating drawing's anchor as written (position, extent,
//! wrap, stacking), and a text box's blocks. Of an `mc:AlternateContent`, the branch the
//! readers read is drawn ([`crate::mc::chosen`]): Word's DrawingML Choice.
//!
//! Names are matched in exactly their namespaces ([`Ns`]: a strict document's too, where
//! Word writes a shape, a group and a text box's content in other ones), and coordinates
//! read as Word reads them ([`crate::xmlread::emu`]: an integer, or a universal measure; a
//! position's offset an integer).
//!
//! Must not: read how a shape is painted -- geometry, fill, outline, effects, a picture's
//! crop -- which its painter reads from the element kept as the graphic's `source`.

use crate::docx::fields::layout::Fields;
use crate::model::{Anchor, AnchorPosition, BodyValue, Graphic, InlineObject};
use crate::projection::reader::Reader;
use crate::value::{text, Text};
use crate::w;
use crate::xmlread::{attr_emu_in, attr_flag_in, attr_in, attr_int_in, child_in, children_in, Ns};
use ooxml_base::pystr::py_int;
use ooxml_xml::Element;
use std::collections::BTreeMap;
use std::sync::Arc;

const DRAWN_EFFECTS: &[&str] = &["outerShdw", "innerShdw", "glow", "softEdge"];

/// The `w:drawing` a run's object is: itself, or the one of the branch of an
/// `mc:AlternateContent` the readers read ([`crate::mc::chosen`]).
pub(crate) fn drawing_element(node: &Element) -> Option<&Element> {
    if Ns::W.named(node, "drawing") {
        return Some(node);
    }
    if crate::mc::is_alternate(node) {
        return crate::mc::chosen(node).and_then(|branch| child_in(branch, Ns::W, "drawing"));
    }
    None
}

/// The mark an inline object leaves in its run: `drawing:cx:cy:l:t:r:b` for a drawing with
/// one `wp:inline`, `drawing` for anything else.
pub(crate) fn object_mark(node: &Element) -> String {
    let Some(drawing) = drawing_element(node) else {
        return "drawing".into();
    };
    let inline: Vec<&Element> = children_in(drawing, Ns::WP, "inline").collect();
    let [only] = inline.as_slice() else {
        return "drawing".into();
    };
    let only = w::Inline::new(only);
    let Some(extent) = only.extent() else {
        return "drawing".into();
    };
    let effect = only.effect();
    let values = [
        extent.cx().unwrap_or(0),
        extent.cy().unwrap_or(0),
        effect.and_then(w::EffectExtent::l).unwrap_or(0),
        effect.and_then(w::EffectExtent::t).unwrap_or(0),
        effect.and_then(w::EffectExtent::r).unwrap_or(0),
        effect.and_then(w::EffectExtent::b).unwrap_or(0),
    ];
    let joined: Vec<String> = values.iter().map(ToString::to_string).collect();
    format!("drawing:{}", joined.join(":"))
}

/// A DrawingML boolean attribute (in no namespace), `default` where absent.
fn flag(element: &Element, name: &str, default: bool) -> bool {
    attr_flag_in(element, None, name).unwrap_or(default)
}

fn position(element: Option<w::Position<'_>>) -> AnchorPosition {
    let Some(p) = element else {
        return AnchorPosition::default();
    };
    // an integer: Word refuses a document with a measure here (strict-drawings-word.json)
    let offset = p.offset().and_then(|o| py_int(&crate::xmlread::text(o.element())));
    let align = p
        .align()
        .map(|a| crate::xmlread::text(a.element()))
        .filter(|t| !t.is_empty())
        .map(|t| text(t.trim()));
    AnchorPosition {
        relative: p.relative_from().map(text),
        offset,
        align,
    }
}

fn polygon(wrap: Option<&Element>) -> Option<Arc<[(i64, i64)]>> {
    let polygon = child_in(wrap?, Ns::WP, "wrapPolygon")?;
    let points: Vec<(i64, i64)> = polygon
        .child_elements()
        .filter(|p| Ns::WP.named(p, "start") || Ns::WP.named(p, "lineTo"))
        .map(|p| {
            let p = w::Point::new(p);
            (p.x().unwrap_or(0), p.y().unwrap_or(0))
        })
        .collect();
    (!points.is_empty()).then(|| Arc::from(points))
}

fn unsupported(sp_pr: Option<&Element>) -> Vec<Text> {
    let Some(sp_pr) = sp_pr else { return Vec::new() };
    let mut out: Vec<Text> = child_in(sp_pr, Ns::A, "effectLst")
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|n| !(Ns::A.holds(n.name().namespace()) && DRAWN_EFFECTS.contains(&n.name().local())))
        .map(|n| text(&format!("effect {}", n.name().local())))
        .collect();
    out.extend(
        ["effectDag", "scene3d", "sp3d"]
            .iter()
            .filter(|n| child_in(sp_pr, Ns::A, n).is_some())
            .map(|n| text(n)),
    );
    out
}

/// `a:xfrm`'s (`wpg:xfrm`'s) placement into `g`.
fn place(g: &mut Graphic, xfrm: Option<&Element>) {
    let Some(x) = xfrm.map(w::Xfrm::new) else { return };
    let point = |p: Option<w::Point<'_>>| {
        (
            p.and_then(w::Point::x).unwrap_or(0),
            p.and_then(w::Point::y).unwrap_or(0),
        )
    };
    let size = |e: Option<w::Extent<'_>>| {
        (
            e.and_then(w::Extent::cx).unwrap_or(0),
            e.and_then(w::Extent::cy).unwrap_or(0),
        )
    };
    g.offset = point(x.offset());
    g.extent = size(x.extent());
    g.rotation = x.rot().unwrap_or(0);
    g.flip_h = flag(x.element(), "flipH", false);
    g.flip_v = flag(x.element(), "flipV", false);
    if let Some(ch_ext) = x.child_extent() {
        g.child_offset = point(x.child_offset());
        g.child_extent = size(Some(ch_ext));
    }
}

/// The DrawingML transform among `holder`'s children (`a:xfrm`).
fn xfrm(holder: Option<&Element>) -> Option<&Element> {
    child_in(holder?, Ns::A, "xfrm")
}

fn body_settings(body: Option<&Element>) -> Vec<(Text, BodyValue)> {
    let Some(body) = body else { return Vec::new() };
    let mut out: BTreeMap<&str, BodyValue> = BTreeMap::new();
    for key in ["lIns", "tIns", "rIns", "bIns"] {
        if attr_in(body, None, key).is_some() {
            out.insert(key, BodyValue::Int(attr_emu_in(body, None, key)));
        }
    }
    for key in ["anchor", "vert", "wrap", "rot", "anchorCtr"] {
        if let Some(v) = attr_in(body, None, key) {
            out.insert(key, BodyValue::Str(text(v)));
        }
    }
    if let Some(fit) = body
        .child_elements()
        .filter(|c| Ns::A.holds(c.name().namespace()))
        .map(|c| c.name().local())
        .find(|l| matches!(*l, "noAutofit" | "spAutoFit" | "normAutofit"))
    {
        out.insert("fit", BodyValue::Str(text(fit)));
    }
    out.into_iter().map(|(k, v)| (text(k), v)).collect()
}

/// What a DrawingML element is to the reader: its kind, by its name in its namespace.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `c:chart`.
    Chart,
    /// `dgm:relIds`.
    Diagram,
    /// `pic:pic`.
    Picture,
    /// `wps:wsp`.
    Shape,
    /// `wpg:graphicFrame`.
    Frame,
    /// `wpg:wgp`, `wpg:grpSp`.
    Group,
}

impl Kind {
    fn of(element: &Element) -> Option<Kind> {
        let name = element.name();
        let ns = name.namespace();
        Some(match name.local() {
            "chart" if Ns::C.holds(ns) => Kind::Chart,
            "relIds" if Ns::DGM.holds(ns) => Kind::Diagram,
            "pic" if Ns::PIC.holds(ns) => Kind::Picture,
            "wsp" if Ns::WPS.holds(ns) => Kind::Shape,
            "graphicFrame" if Ns::WPG.holds(ns) => Kind::Frame,
            "wgp" | "grpSp" if Ns::WPG.holds(ns) => Kind::Group,
            _ => return None,
        })
    }
}

impl Reader<'_> {
    fn shape(&self, element: &Element, path: &str, fields: &mut Fields) -> Graphic {
        let sp_pr = child_in(element, Ns::WPS, "spPr");
        let body = child_in(element, Ns::WPS, "bodyPr");
        let content = child_in(element, Ns::WPS, "txbx").and_then(text_box_content);
        let blocks = content.map(|c| self.text_box_story(c, &format!("{path}/wps:txbx/w:txbxContent"), fields));
        let mut unsupported = unsupported(sp_pr);
        if child_in(element, Ns::WPS, "linkedTxbx").is_some() {
            unsupported.push(text("linked text box"));
        }
        let warp = body
            .and_then(|b| w::BodyPr::new(b).warp())
            .and_then(w::PrstTxWarp::preset);
        if let Some(warp) = warp.filter(|w| *w != "textNoShape") {
            unsupported.push(text(&format!("text warp {warp}")));
        }
        let mut g = Graphic {
            kind: text("shape"),
            text: Arc::from(blocks.unwrap_or_default()),
            body: Arc::from(body_settings(body)),
            unsupported: Arc::from(unsupported),
            path: text(path),
            ..Graphic::default()
        };
        place(&mut g, xfrm(sp_pr));
        g
    }

    fn group(&self, element: &Element, path: &str, fields: &mut Fields) -> Graphic {
        let group_pr = child_in(element, Ns::WPG, "grpSpPr");
        let mut members = Vec::new();
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for node in element.child_elements() {
            let prefix = match Kind::of(node) {
                Some(Kind::Shape) => "wps",
                Some(Kind::Picture) => "pic",
                Some(Kind::Group | Kind::Frame) if node.name().local() != "wgp" => "wpg",
                _ => continue,
            };
            let l = node.name().local();
            let count = counts.entry(l).or_insert(0);
            *count += 1;
            let member_path = format!("{path}/{prefix}:{l}[{count}]");
            let member = self.graphic(node, &member_path, fields).unwrap_or_else(|| Graphic {
                kind: text("other"),
                uri: Some(text(l)),
                path: text(path),
                ..Graphic::default()
            });
            members.push(Arc::new(member));
        }
        let mut g = Graphic {
            kind: text("group"),
            children: Arc::from(members),
            unsupported: Arc::from(unsupported(group_pr)),
            path: text(path),
            ..Graphic::default()
        };
        place(&mut g, xfrm(group_pr));
        g
    }

    fn graphic(&self, element: &Element, path: &str, fields: &mut Fields) -> Option<Graphic> {
        let refs = w::RelationshipRefs::new(element);
        let kind = Kind::of(element)?;
        let mut g = match kind {
            Kind::Chart if refs.id().is_some_and(|i| !i.is_empty()) => Graphic {
                kind: text("chart"),
                relationship: refs.id().map(text),
                path: text(path),
                ..Graphic::default()
            },
            Kind::Diagram if refs.data_model().is_some_and(|i| !i.is_empty()) => Graphic {
                kind: text("diagram"),
                relationship: refs.data_model().map(text),
                path: text(path),
                ..Graphic::default()
            },
            Kind::Chart | Kind::Diagram => return None,
            Kind::Picture => {
                let sp_pr = child_in(element, Ns::PIC, "spPr");
                let mut g = Graphic {
                    kind: text("picture"),
                    relationship: embedded(element).map(text),
                    unsupported: Arc::from(unsupported(sp_pr)),
                    path: text(path),
                    ..Graphic::default()
                };
                place(&mut g, xfrm(sp_pr));
                g
            }
            Kind::Shape => self.shape(element, path, fields),
            Kind::Frame => {
                let data = w::Graphic::new(child_in(element, Ns::A, "graphic")?).data()?;
                let content = data.element().child_elements().next()?;
                let mut inner = self.graphic(content, path, fields)?;
                if let Some(x) = child_in(element, Ns::WPG, "xfrm") {
                    place(&mut inner, Some(x));
                }
                inner
            }
            Kind::Group => self.group(element, path, fields),
        };
        if matches!(kind, Kind::Picture | Kind::Shape | Kind::Group) {
            g.source = Some(element.clone());
        }
        g.path = text(path);
        Some(g)
    }

    fn graphic_data(&self, data: w::GraphicData<'_>, path: &str, fields: &mut Fields) -> Graphic {
        let other = || Graphic {
            kind: text("other"),
            uri: data.uri().map(text),
            path: text(path),
            ..Graphic::default()
        };
        match data.element().child_elements().next() {
            Some(content) => self.graphic(content, path, fields).unwrap_or_else(other),
            None => other(),
        }
    }

    /// A floating drawing's anchor, or `None` for an object that is not one.
    pub(crate) fn anchor_of(&self, node: &Element, path: &str, fields: &mut Fields) -> Option<Anchor> {
        let view = w::Drawing::new(drawing_element(node)?).anchor()?;
        let anchor = view.element();
        let extent = view.extent();
        let effect = view.effect();
        let wrap = anchor
            .child_elements()
            .find(|c| Ns::WP.holds(c.name().namespace()) && c.name().local().starts_with("wrap"))
            .map(|e| &**e);
        let simple = flag(anchor, "simplePos", false).then(|| {
            let point = view.simple_position();
            (
                point.and_then(w::Point::x).unwrap_or(0),
                point.and_then(w::Point::y).unwrap_or(0),
            )
        });
        let data = view.graphic().and_then(w::Graphic::data);
        let graphic = data.map(|d| Arc::new(self.graphic_data(d, path, fields)));
        let int_or = |name: &str, default: i64| attr_int_in(anchor, None, name).unwrap_or(default);
        Some(Anchor {
            extent: (
                extent.and_then(w::Extent::cx).unwrap_or(0),
                extent.and_then(w::Extent::cy).unwrap_or(0),
            ),
            effect: [
                effect.and_then(w::EffectExtent::l),
                effect.and_then(w::EffectExtent::t),
                effect.and_then(w::EffectExtent::r),
                effect.and_then(w::EffectExtent::b),
            ]
            .map(|v| v.unwrap_or(0)),
            h: position(view.position_h()),
            v: position(view.position_v()),
            simple,
            wrap: wrap.map(|w| text(w.name().local())),
            wrap_text: wrap.and_then(|w| attr_in(w, None, "wrapText")).map(text),
            distance: ["distT", "distB", "distL", "distR"].map(|s| int_or(s, 0)),
            behind: flag(anchor, "behindDoc", false),
            relative_height: int_or("relativeHeight", 0),
            allow_overlap: flag(anchor, "allowOverlap", true),
            layout_in_cell: flag(anchor, "layoutInCell", true),
            locked: flag(anchor, "locked", false),
            graphic,
            identifier: view.properties().and_then(w::DocPr::id).map(text),
            polygon: polygon(wrap),
            vml: false,
        })
    }

    /// What an inline drawing shows: its picture's relationship, else its shape, group,
    /// chart or SmartArt.
    pub(crate) fn inline_object(&self, node: &Element, path: &str, fields: &mut Fields) -> InlineObject {
        let Some(drawing) = drawing_element(node) else {
            return InlineObject::None;
        };
        let Some(inline) = w::Drawing::new(drawing).inline() else {
            return InlineObject::None;
        };
        if let Some(picture) = picture(drawing) {
            return InlineObject::Picture(picture);
        }
        let Some(data) = inline.graphic().and_then(w::Graphic::data) else {
            return InlineObject::None;
        };
        let g = self.graphic_data(data, path, fields);
        if matches!(&*g.kind, "shape" | "group" | "chart" | "diagram") {
            InlineObject::Graphic(Arc::new(g))
        } else {
            InlineObject::None
        }
    }
}

/// Word 2006's WordprocessingML additions (`wne:`), where a strict document Word writes
/// holds a text box's content (`wne:txbxContent`, measured: `strict-drawings-word.json`).
const WNE: &str = "http://schemas.microsoft.com/office/word/2006/wordml";

/// Whether `element` is a text box's content: `w:txbxContent`, or in a strict document
/// Word writes `wne:txbxContent`.
pub(crate) fn is_text_box_content(element: &Element) -> bool {
    let name = element.name();
    name.local() == "txbxContent" && (Ns::W.holds(name.namespace()) || name.namespace() == Some(WNE))
}

/// A text box's content below its `wps:txbx` (`v:textbox`) ([`is_text_box_content`]).
pub(crate) fn text_box_content(holder: &Element) -> Option<&Element> {
    holder.child_elements().find(|c| is_text_box_content(c)).map(|c| &**c)
}

/// The relationship id a `pic:pic` shows: its `pic:blipFill`'s `a:blip`'s `r:embed`; `None`
/// where empty.
fn embedded(picture: &Element) -> Option<&str> {
    let blip = child_in(picture, Ns::PIC, "blipFill").and_then(|b| child_in(b, Ns::A, "blip"))?;
    w::RelationshipRefs::new(blip).embed().filter(|e| !e.is_empty())
}

/// The relationship id of the picture an inline drawing shows: a `pic:pic`'s blip, else
/// the first blip anywhere in it.
fn picture(drawing: &Element) -> Option<Text> {
    let mut first_blip: Option<Text> = None;
    let mut stack: Vec<&Element> = vec![drawing];
    while let Some(node) = stack.pop() {
        if Kind::of(node) == Some(Kind::Picture) {
            if let Some(embed) = embedded(node) {
                return Some(text(embed));
            }
        }
        if first_blip.is_none() && Ns::A.named(node, "blip") {
            first_blip = w::RelationshipRefs::new(node)
                .embed()
                .filter(|e| !e.is_empty())
                .map(text);
        }
        let mut kids: Vec<&Element> = node.child_elements().map(|e| &**e).collect();
        kids.reverse();
        stack.extend(kids);
    }
    first_blip
}

#[cfg(test)]
mod tests {
    use super::Reader;
    use crate::docx::fields::layout::Fields;
    use crate::model::{Anchor, Graphic};
    use crate::theme::ThemeColours;
    use crate::view::View;
    use ooxml_xml::Limits;
    use std::sync::Arc;

    /// A run holding a floating group -- a text box and a picture -- in `names`' vocabularies
    /// (prefix, namespace) and with `coordinates` written for its offsets and extents.
    fn run(names: &[(&str, &str)], coordinates: &[&str; 6]) -> ooxml_xml::Tree {
        let declared: String = names.iter().map(|(p, uri)| format!(r#" xmlns:{p}="{uri}""#)).collect();
        let [offset, extent, simple, effect, x, y] = coordinates;
        let xml = format!(
            r#"<w:r{declared}><w:drawing><wp:anchor simplePos="1" behindDoc="0" relativeHeight="5" distT="0" distB="0" distL="114300" distR="114300">
<wp:simplePos x="{simple}" y="{simple}"/>
<wp:positionH relativeFrom="column"><wp:posOffset>{offset}</wp:posOffset></wp:positionH>
<wp:positionV relativeFrom="paragraph"><wp:align>top</wp:align></wp:positionV>
<wp:extent cx="{extent}" cy="{extent}"/><wp:effectExtent l="{effect}" t="0" r="{effect}" b="0"/>
<wp:wrapTight wrapText="bothSides"><wp:wrapPolygon edited="0"><wp:start x="0" y="{effect}"/><wp:lineTo x="{x}" y="{y}"/></wp:wrapPolygon></wp:wrapTight>
<wp:docPr id="7" name="Group 7"/>
<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup">
<wpg:wgp><wpg:grpSpPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{extent}" cy="{extent}"/><a:chOff x="0" y="0"/><a:chExt cx="{extent}" cy="{extent}"/></a:xfrm></wpg:grpSpPr>
<wps:wsp><wps:spPr><a:xfrm rot="60000"><a:off x="{x}" y="0"/><a:ext cx="{extent}" cy="{extent}"/></a:xfrm></wps:spPr>
<wps:txbx><tb:txbxContent><w:p><w:r><w:t>In a box.</w:t></w:r></w:p></tb:txbxContent></wps:txbx><wps:bodyPr lIns="{effect}" anchor="ctr"><a:spAutoFit/></wps:bodyPr></wps:wsp>
<pic:pic><pic:blipFill><a:blip r:embed="rId5"/></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="{y}"/><a:ext cx="{extent}" cy="{extent}"/></a:xfrm></pic:spPr></pic:pic>
</wpg:wgp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
        );
        ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap()
    }

    /// `anchor` without the elements its graphics were read from (which differ in their
    /// names' namespaces), for comparing.
    fn read(tree: &ooxml_xml::Tree) -> Anchor {
        fn bare(g: &Graphic) -> Graphic {
            Graphic {
                source: None,
                children: g.children.iter().map(|c| Arc::new(bare(c))).collect(),
                ..g.clone()
            }
        }
        let colours = ThemeColours::default();
        let drawing = tree.root().child_elements().next().unwrap();
        let mut fields = Fields::new(true, true);
        let mut anchor = Reader::new(&colours, View::Final)
            .anchor_of(drawing, "w:p[1]/w:r[1]/wp:anchor[1]", &mut fields)
            .expect("an anchor");
        anchor.graphic = anchor.graphic.map(|g| Arc::new(bare(&g)));
        anchor
    }

    const TRANSITIONAL: &[(&str, &str)] = &[
        ("w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
        ("tb", "http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
        (
            "wp",
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        ),
        ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
        (
            "r",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        ),
        ("pic", "http://schemas.openxmlformats.org/drawingml/2006/picture"),
        (
            "wps",
            "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
        ),
        (
            "wpg",
            "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
        ),
    ];

    /// As a strict document Word writes them (`strict-drawings-word.json`): shapes and
    /// groups in strict's `wp:`, a text box's content in `wne:`.
    const STRICT: &[(&str, &str)] = &[
        ("w", "http://purl.oclc.org/ooxml/wordprocessingml/main"),
        ("tb", "http://schemas.microsoft.com/office/word/2006/wordml"),
        ("wp", "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing"),
        ("a", "http://purl.oclc.org/ooxml/drawingml/main"),
        ("r", "http://purl.oclc.org/ooxml/officeDocument/relationships"),
        ("pic", "http://purl.oclc.org/ooxml/drawingml/picture"),
        ("wps", "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing"),
        ("wpg", "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing"),
    ];

    #[test]
    fn a_strict_drawing_with_its_coordinates_as_measures_reads_as_its_transitional_twin() {
        // (a position's offset is an integer: Word refuses a document with a measure there)
        let integers = ["914400", "1828800", "-29209", "18000", "361800", "-36000"];
        let measures = ["914400", "2in", "-2.3pt", "0.5mm", "10.05mm", "-0.1cm"];
        let transitional = read(&run(TRANSITIONAL, &integers));
        assert_eq!(read(&run(STRICT, &measures)), transitional);
        assert_eq!(read(&run(TRANSITIONAL, &measures)), transitional);
        assert_eq!(transitional.h.offset, Some(914_400));
        let measured = ["1in", "2in", "-2.3pt", "0.5mm", "10.05mm", "-0.1cm"];
        assert_eq!(read(&run(STRICT, &measured)).h.offset, None);
        assert_eq!(transitional.simple, Some((-29_209, -29_209)));
        let group = transitional.graphic.as_deref().expect("the group");
        assert_eq!((&*group.kind, group.offset), ("group", (361_800, -36_000)));
        let kinds: Vec<&str> = group.children.iter().map(|c| &*c.kind).collect();
        assert_eq!(kinds, ["shape", "picture"]);
        assert_eq!(group.children[0].text.len(), 1, "the text box's paragraph");
        assert_eq!(group.children[1].relationship.as_deref(), Some("rId5"));
    }

    #[test]
    fn a_drawing_in_another_namespace_is_not_read() {
        let other: Vec<(&str, &str)> = TRANSITIONAL
            .iter()
            .map(|&(p, uri)| if p == "wp" { (p, "urn:other") } else { (p, uri) })
            .collect();
        let tree = run(&other, &["0"; 6]);
        let colours = ThemeColours::default();
        let drawing = tree.root().child_elements().next().unwrap();
        let read = Reader::new(&colours, View::Final).anchor_of(drawing, "p", &mut Fields::new(true, true));
        assert!(read.is_none());
    }
}
