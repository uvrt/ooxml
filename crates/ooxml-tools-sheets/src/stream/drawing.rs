//! Owns: what a sheet's drawing shows, as the workbook stream lists it after the sheet's
//! table ([`objects`]): each picture (its alternative text, name, part or external target,
//! size) and each chart (the outline's `[chart: …]` summary, `ooxml_chart::data`), with the
//! cell its anchor starts at, in anchor order (by row, then column, then the file's order;
//! an absolute anchor, which names no cell, after them). Groups are read through; of an
//! `mc:AlternateContent`, its `mc:Fallback`.
//!
//! Must not: read a part other than the sheet's relationships, its drawing parts and their
//! charts' parts (each read whole: they are small), or keep them.

use ooxml_chart::data::outline_summary;
use ooxml_markdown::runs::escape;
use ooxml_opc::{OpcError, Package, Relationship};
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;

/// The relationships namespaces (transitional, strict).
const REL: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];
/// EMU per pixel at 96 dpi.
const EMU_PER_PX: i64 = 9_525;

/// A picture a drawing shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shown {
    /// Its alternative text (`xdr:cNvPr/@descr`).
    pub(super) alt: String,
    /// Its name (`xdr:cNvPr/@name`), where it has one.
    pub(super) title: Option<String>,
    /// Its media part, or an external picture's URI (empty where it names none).
    pub(super) target: String,
    /// The relationship that names it.
    pub(super) rel_id: Option<String>,
    /// Whether it is outside the package.
    pub(super) external: bool,
    /// Its size in EMU: its own frame's, else its anchor's.
    pub(super) size_emu: Option<(i64, i64)>,
}

impl Shown {
    /// Its size in pixels at 96 dpi.
    pub(super) fn size_px(&self) -> Option<(i64, i64)> {
        self.size_emu
            .map(|(cx, cy)| ((cx + EMU_PER_PX / 2) / EMU_PER_PX, (cy + EMU_PER_PX / 2) / EMU_PER_PX))
    }
}

/// What an anchor holds, as the stream lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    Picture(Shown),
    /// A chart's line: `[chart: …]`.
    Chart(String),
}

/// A picture or chart of a sheet's drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Object {
    /// The drawing part.
    pub(super) part: String,
    /// The cell its anchor starts at (row, column, from 1); `None` for an absolute anchor.
    pub(super) cell: Option<(u32, u32)>,
    pub(super) what: What,
}

/// The drawing part a sheet's relationship `r` names, where it names one.
pub(super) fn drawing(r: &Relationship) -> Option<String> {
    (!r.external && r.rel_type.ends_with("/drawing"))
        .then(|| r.target_part.clone())
        .flatten()
}

/// The pictures and charts the drawings of the sheet part `sheet` show, in anchor order.
///
/// # Errors
/// A drawing's, a chart's or a relationships part's XML error.
pub(super) fn objects(package: &Package, sheet: &str) -> Result<Vec<Object>, OpcError> {
    let mut found = Vec::new();
    let drawings: Vec<String> = package.relationships(sheet)?.iter().filter_map(drawing).collect();
    for part in drawings {
        let Some(tree) = package.tree(&part)? else {
            continue;
        };
        for anchor in elements(tree.root()) {
            let cell = match local(anchor) {
                "twoCellAnchor" | "oneCellAnchor" => child(anchor, "from").map(|from| {
                    let at = |name| {
                        child(from, name)
                            .and_then(|e| ooxml_xml::view::text(e).trim().parse::<u32>().ok())
                            .unwrap_or(0)
                    };
                    (at("row").saturating_add(1), at("col").saturating_add(1))
                }),
                "absoluteAnchor" => None,
                _ => continue,
            };
            let extent = size(child(anchor, "ext"));
            let mut on = On {
                package,
                part: &part,
                cell,
                extent,
                found: &mut found,
            };
            on.shapes(anchor)?;
        }
    }
    // stable: the file's order kept among objects anchored at one cell
    found.sort_by_key(|o| o.cell.map_or((1, 0, 0), |(row, column)| (0, row, column)));
    Ok(found)
}

/// An anchor being read.
struct On<'o> {
    package: &'o Package,
    part: &'o str,
    cell: Option<(u32, u32)>,
    /// The anchor's own extent (a one-cell or absolute anchor's).
    extent: Option<(i64, i64)>,
    found: &'o mut Vec<Object>,
}

impl On<'_> {
    /// The pictures and charts among `parent`'s children, groups read through.
    fn shapes(&mut self, parent: &Element) -> Result<(), OpcError> {
        for shape in elements(parent) {
            let what = match local(shape) {
                "pic" => Some(What::Picture(self.picture(shape)?)),
                "graphicFrame" => self.chart(shape)?.map(What::Chart),
                "grpSp" => {
                    self.shapes(shape)?;
                    None
                }
                "AlternateContent" => {
                    if let Some(fallback) = child(shape, "Fallback") {
                        self.shapes(fallback)?;
                    }
                    None
                }
                _ => None,
            };
            if let Some(what) = what {
                self.found.push(Object {
                    part: self.part.to_owned(),
                    cell: self.cell,
                    what,
                });
            }
        }
        Ok(())
    }

    fn picture(&self, shape: &Element) -> Result<Shown, OpcError> {
        let names = child(shape, "nvPicPr").and_then(|n| child(n, "cNvPr"));
        let blip = child(shape, "blipFill").and_then(|b| child(b, "blip"));
        let rels = self.package.relationships(self.part)?;
        let mut shown = Shown {
            alt: names.and_then(|c| attr(c, "descr")).unwrap_or_default().to_owned(),
            title: names
                .and_then(|c| attr(c, "name"))
                .filter(|n| !n.is_empty())
                .map(str::to_owned),
            target: String::new(),
            rel_id: None,
            external: false,
            size_emu: size(
                child(shape, "spPr")
                    .and_then(|p| child(p, "xfrm"))
                    .and_then(|x| child(x, "ext")),
            )
            .or(self.extent),
        };
        for name in ["embed", "link"] {
            let Some(id) = blip.and_then(|b| rel_attribute(b, name)) else {
                continue;
            };
            let Some(rel) = rels.get(id) else { continue };
            shown.target = rel.target_part.clone().unwrap_or_else(|| rel.target.clone());
            (shown.rel_id, shown.external) = (Some(id.to_owned()), rel.external);
            break;
        }
        Ok(shown)
    }

    /// A chart frame's line; `None` for a frame holding no chart.
    fn chart(&self, frame: &Element) -> Result<Option<String>, OpcError> {
        let chart = child(frame, "graphic")
            .and_then(|g| child(g, "graphicData"))
            .and_then(|d| child(d, "chart"));
        let Some(chart) = chart else {
            return Ok(None);
        };
        let rels = self.package.relationships(self.part)?;
        let part = rel_attribute(chart, "id")
            .and_then(|id| rels.get(id))
            .filter(|r| !r.external)
            .and_then(|r| r.target_part.clone());
        let tree = match part {
            Some(part) => self.package.tree(&part)?,
            None => None,
        };
        Ok(Some(match tree {
            Some(tree) => outline_summary(tree.root(), &escape),
            None => "[chart: chart]".to_owned(),
        }))
    }
}

/// An `ext`'s `cx` and `cy`.
fn size(ext: Option<&Element>) -> Option<(i64, i64)> {
    let ext = ext?;
    let read = |name| attr(ext, name).and_then(|v| v.trim().parse::<i64>().ok());
    Some((read("cx")?, read("cy")?))
}

/// The relationship attribute `name` of `element` (transitional or strict).
fn rel_attribute<'e>(element: &'e Element, name: &str) -> Option<&'e str> {
    REL.iter().find_map(|ns| element.attribute(Some(ns), name))
}
