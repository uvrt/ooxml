//! Owns: `ppt_read_slides`'s `geometry` entries ([`entries`]), as pptx-agent 0.1.27's
//! `_shape_json`: one per shape of each sheet asked for, a group before its members, with its
//! place in the stacking order, its frame and what it draws on the slide
//! (`ooxml_slides_layout::resolve::geometry`; a table's height its rows' as fitted,
//! `fit_tables`), its fill and outline (the colour as written with the colour it resolves to), its gradient,
//! shadow and soft edge (`effects`),
//! its text's sizes, weight and colours and its symbols (`symbols`), its connections, its picture's pixels
//! and its table's cells, and the table's cell it is tied to ([`tied_to`]); a freeform's outline as the path data `ppt_add_shape` takes
//! ([`outline`]), in the points of its `box`; a preset's stated adjustments ([`adjusted`]).
//!
//! What a shape looks like is the resolver's (`SheetContext`): the kind of fill drawn, the
//! colour drawn and the colour as stated where the resolver chose it (`FillSource`), the
//! text body's settings as they apply. A table's fit reads the call's clock
//! (`DeckCall::clock`) for its date and time fields.
//!
//! Must not: change the deck, or resolve a value itself (the resolver's).

use crate::checks::Measuring;
use crate::read::compact::Listed;
use crate::read::effects::{drawn_gradient_json, effects_into, gradient_json};
use crate::read::faces::{asked, faces_json, Drawing};
use crate::read::outline::{related, ReadError, REL};
use crate::read::sheet::{box_pt, pt, Frame, Member, Shape, Sheet};
use ooxml_base::pyfmt::{general, round2};
use ooxml_base::pystr::py_int;
use ooxml_colour::SourceColour;
use ooxml_drawingml::adjustments;
use ooxml_drawingml::freeform::path_data;
use ooxml_drawingml::guides::DEGREE;
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::read::geometry::geometry_spec;
use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::source::Fill;
use ooxml_schema::a::ShapeProperties;
use ooxml_slides::cell_bond::CellBond;
use ooxml_slides::{Deck, SlidesError};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::{fit_tables, resolve_slide, Element as Resolution, FillSource, Kind, SheetContext};
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// The fills a shape's properties may state, as 0.1's `FILL_TAGS`.
const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
/// The fills an outline may state.
const LINE_FILLS: [&str; 4] = ["noFill", "solidFill", "gradFill", "pattFill"];
/// Colour transforms 0.1 writes as a percentage.
const PERCENT: [&str; 20] = [
    "lumMod", "lumOff", "tint", "shade", "alpha", "alphaMod", "alphaOff", "satMod", "satOff", "sat", "lum", "red",
    "green", "blue", "redMod", "greenMod", "blueMod", "redOff", "greenOff", "blueOff",
];

/// A sheet to list and how its entries name it (`s:256`, `L2`).
pub(crate) struct Placed {
    /// The sheet.
    pub listed: Listed,
    /// Its name in each entry's `slide`.
    pub place: String,
}

/// One entry per shape of each of `sheets`, in order; with a placeholder's `idx` where
/// `templates` (a read with a layout or master in it). A table's text is measured as
/// `measuring` says, its date and time fields at its clock.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn entries(
    deck: &Deck,
    sheets: &[Placed],
    templates: bool,
    measuring: Measuring<'_>,
    drawing: Option<&Drawing<'_>>,
) -> Result<Vec<Value>, ReadError> {
    let mut out = Vec::new();
    for placed in sheets {
        let part = placed.listed.part.as_str();
        let prefix = placed.listed.prefix.as_str();
        let sheet = Sheet::of(deck, part)?;
        let context = SheetContext::new(deck, measuring.office, part)?;
        let mut shapes = Vec::new();
        walk(sheet.members(), None, &mut shapes);
        let ids: HashMap<&str, Option<String>> = shapes
            .iter()
            .rev()
            .filter_map(|(s, _, _)| Some((raw_id(s)?, s.local.clone())))
            .collect();
        let grids = grids(deck, part, &shapes, measuring)?;
        for (z, (shape, members, group)) in shapes.iter().enumerate() {
            let resolved = context.as_ref().and_then(|c| c.shape(&shape.path));
            let at = At {
                deck,
                part,
                prefix,
                context: context.as_ref(),
                ids: &ids,
                drawing,
            };
            let mut entry = at.entry(
                shape,
                members,
                resolved.as_ref(),
                grids.get(&shape.path).copied(),
                templates,
            );
            entry.insert("z".into(), Value::from(z));
            if let Some(g) = group {
                entry.insert("group".into(), Value::from(format!("{prefix}.{g}")));
            }
            if let Some(cell) = tied_to(&at, &sheet, shape.element) {
                entry.insert("cell".into(), Value::from(cell));
            }
            let mut ordered = Map::new();
            ordered.insert("slide".into(), Value::from(placed.place.clone()));
            ordered.extend(entry);
            out.push(Value::Object(ordered));
        }
    }
    Ok(out)
}

/// The table's cell `shape`, an icon or its group, is tied to and moves with, by address.
fn tied_to(at: &At<'_, '_>, sheet: &Sheet, shape: &Element) -> Option<String> {
    let bond = CellBond::of(shape)?;
    let index = at.deck.shape_index(at.part).ok()?;
    let cell = bond.cell(sheet.root()?, &index)?;
    Some(format!("{}.{}/cell{},{}", at.prefix, cell.table, cell.row, cell.column))
}

/// A shape, its members' addresses (a group's), and its group's local id.
type Walked<'t> = (Shape<'t>, Vec<Option<String>>, Option<String>);

fn walk<'t>(members: Vec<Member<'t>>, group: Option<String>, out: &mut Vec<Walked<'t>>) {
    for member in members {
        let local = member.shape.local.clone();
        let inner: Vec<Option<String>> = member.members.iter().map(|m| m.shape.local.clone()).collect();
        out.push((member.shape, inner, group.clone()));
        walk(member.members, local, out);
    }
}

/// What a picture plays (`video` or `audio`): the media file its `p:nvPr` names (PowerPoint
/// names one beside its embedded `p14:media` too), else the type of the part its `p14:media`
/// embeds (round 63).
pub(crate) fn media_of(deck: &Deck, part: &str, picture: &Element) -> Option<&'static str> {
    let properties = child(picture, "nvPicPr").and_then(|nv| child(nv, "nvPr"))?;
    let named = elements(properties).find_map(|element| match local(element) {
        "videoFile" | "quickTimeFile" => Some("video"),
        "audioFile" | "wavAudioFile" | "audioCd" => Some("audio"),
        _ => None,
    });
    if named.is_some() {
        return named;
    }
    let media = child(properties, "extLst")
        .into_iter()
        .flat_map(|list| children(list, "ext"))
        .find_map(|ext| child(ext, "media"))?;
    let package = deck.package();
    let target = related(package, part, media.attribute(Some(REL), "embed"))?;
    let kind = package.content_types().ok()?.of(&target)?.to_owned();
    match kind.split('/').next() {
        Some("video") => Some("video"),
        Some("audio") => Some("audio"),
        _ => None,
    }
}

/// The most characters of a freeform's path an entry gives.
const PATH_BUDGET: usize = 1_000;

/// A freeform's outline: its `path` in the points of its `box`, whole commands up to
/// [`PATH_BUDGET`] with how many more there are (`path_left_out`); `path_frame` where the shape
/// is then turned, flipped or scaled by its group; `path_unread`, why, where path data could
/// not say it exactly. Nothing for a preset.
fn outline(shape: &Shape<'_>, bounds: Option<Frame>, drawn: Option<Frame>, data: &mut Map<String, Value>) {
    let properties = child(shape.element, "spPr").filter(|p| child(p, "custGeom").is_some());
    let geometry = properties.and_then(|p| geometry_spec(ShapeProperties::of(p)));
    let (Some(geometry), Some((x, y, w, h))) = (geometry, bounds) else {
        return;
    };
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    let points = |v: i64| v as f64 / ooxml_slides::EMU_PER_POINT;
    let commands = match path_data(&geometry, (points(x), points(y), points(w), points(h))) {
        Ok(commands) => commands,
        Err(why) => {
            data.insert("path_unread".into(), Value::from(why));
            return;
        }
    };
    let mut path = String::new();
    let mut given = 0;
    for command in &commands {
        if path.len() + command.len() >= PATH_BUDGET {
            break;
        }
        if given > 0 {
            path.push(' ');
        }
        path.push_str(command);
        given += 1;
    }
    data.insert("path".into(), Value::from(path));
    if given < commands.len() {
        data.insert("path_left_out".into(), Value::from(commands.len() - given));
    }
    let set = |name: &str| {
        xfrm_of(shape)
            .and_then(|x| attr(x, name))
            .is_some_and(|v| v != "0" && v != "false")
    };
    if set("rot") || set("flipH") || set("flipV") || (drawn.is_some() && drawn != bounds) {
        data.insert(
            "path_frame".into(),
            Value::from("box, before rotation, flips and group"),
        );
    }
}

/// The adjustments a preset states, as `ppt_add_shape` and `ppt_set_shape` take them: an
/// angle in degrees with its `unit`, any other raw. Nothing where it states none.
fn adjusted(shape: &Shape<'_>, data: &mut Map<String, Value>) {
    let Some(geometry) = child(shape.element, "spPr").and_then(|p| child(p, "prstGeom")) else {
        return;
    };
    let preset = attr(geometry, "prst").unwrap_or_default();
    let given: Vec<Value> = adjustments::stated(geometry)
        .into_iter()
        .map(|(name, value)| {
            #[allow(clippy::cast_precision_loss, reason = "an angle is far below 2^52")]
            if adjustments::is_angle_of(preset, &name) {
                json!({"name": name, "value": value as f64 / DEGREE, "unit": "degrees"})
            } else {
                json!({"name": name, "value": value})
            }
        })
        .collect();
    if !given.is_empty() {
        data.insert("adjustments".into(), Value::Array(given));
    }
}

/// A shape's `p:cNvPr`.
fn info<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    elements(shape.element)
        .find(|e| local(e).starts_with("nv"))
        .and_then(|nv| child(nv, "cNvPr"))
}

fn raw_id<'t>(shape: &Shape<'t>) -> Option<&'t str> {
    info(shape).and_then(|i| attr(i, "id"))
}

/// The drawn grid of the table at `path` on the sheet `part` (its columns' widths and its rows'
/// heights, as [`entries`] gives a table's drawn box: what `Placement::drawn_bounds` takes);
/// `None` for any other shape. An edit's drawn boxes (`ppt_arrange`) read it.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn table_grid(
    deck: &Deck,
    part: &str,
    path: &[usize],
    measuring: Measuring<'_>,
) -> Result<Option<(f64, f64)>, SlidesError> {
    let sheet = Sheet::of(deck, part)?;
    let mut shapes = Vec::new();
    walk(sheet.members(), None, &mut shapes);
    shapes.retain(|(s, _, _)| s.path == path && table_of(s).is_some());
    if shapes.is_empty() {
        return Ok(None);
    }
    Ok(grids(deck, part, &shapes, measuring)?.remove(path))
}

/// Each table's drawn grid on a sheet, by its path: its columns' widths and its rows'
/// heights, each grown to fit its text on a slide (`fit_tables`), as stored elsewhere.
fn grids(
    deck: &Deck,
    part: &str,
    shapes: &[Walked<'_>],
    measuring: Measuring<'_>,
) -> Result<HashMap<Vec<usize>, (f64, f64)>, SlidesError> {
    let mut out = HashMap::new();
    let tables: Vec<(&Shape<'_>, &Element)> = shapes.iter().filter_map(|(s, _, _)| Some((s, table_of(s)?))).collect();
    if tables.is_empty() {
        return Ok(out);
    }
    let mut fitted: HashMap<Vec<usize>, f64> = HashMap::new();
    if let Some(entry) = deck.slides().iter().find(|e| e.part == part) {
        if let Some(slide) = resolve_slide(deck, measuring.office, entry)? {
            let measure = measuring.measure(deck);
            let fitting = measuring.fitting(deck, entry, &measure);
            for table in fit_tables(&fitting, &slide) {
                fitted.insert(table.path.clone(), table.height());
            }
        }
    }
    for (shape, table) in tables {
        let number = |e: &Element, name: &str| attr(e, name).and_then(py_int).unwrap_or(0);
        let width: i64 = child(table, "tblGrid")
            .map(|g| children(g, "gridCol").map(|c| number(c, "w")).sum())
            .unwrap_or(0);
        let stored: i64 = children(table, "tr").map(|r| number(r, "h")).sum();
        #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
        let grid = (width as f64, fitted.get(&shape.path).copied().unwrap_or(stored as f64));
        out.insert(shape.path.clone(), grid);
    }
    Ok(out)
}

fn table_of<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    child(shape.element, "graphic")
        .and_then(|g| child(g, "graphicData"))
        .and_then(|d| child(d, "tbl"))
}

/// What an entry is read with.
struct At<'a, 'd> {
    deck: &'d Deck,
    part: &'a str,
    prefix: &'a str,
    context: Option<&'a SheetContext<'d>>,
    ids: &'a HashMap<&'a str, Option<String>>,
    /// What the deck's text is drawn with (`None`: no raster, no `faces`).
    drawing: Option<&'a Drawing<'a>>,
}

impl At<'_, '_> {
    fn address(&self, local: Option<&String>) -> Value {
        local.map_or(Value::Null, |l| Value::from(format!("{}.{l}", self.prefix)))
    }

    fn entry(
        &self,
        shape: &Shape<'_>,
        members: &[Option<String>],
        resolved: Option<&Resolution>,
        grid: Option<(f64, f64)>,
        templates: bool,
    ) -> Map<String, Value> {
        let mut data = Map::new();
        data.insert("id".into(), self.address(shape.local.as_ref()));
        data.insert("kind".into(), Value::from(kind_of(shape)));
        if let Some(name) = info(shape).and_then(|i| attr(i, "name")).filter(|n| !n.is_empty()) {
            data.insert("name".into(), Value::from(name));
        }
        self.said(shape, &mut data);
        let bounds = shape.bounds(inherited_frame(shape, resolved));
        data.insert("box".into(), box_pt(bounds));
        let drawn = self
            .context
            .and_then(|c| c.placement(&shape.path))
            .and_then(|p| p.drawn_bounds(grid))
            .map(|(x, y, w, h)| (whole(x), whole(y), whole(w), whole(h)));
        if let (Some(drawn), Some(bounds)) = (drawn, bounds) {
            if drawn != bounds {
                data.insert("drawn".into(), box_pt(Some(drawn)));
            }
        }
        let rotation = xfrm_of(shape)
            .and_then(|x| attr(x, "rot"))
            .and_then(py_int)
            .unwrap_or(0);
        if rotation != 0 {
            #[allow(clippy::cast_precision_loss, reason = "a rotation is far below 2^52")]
            data.insert("rotation".into(), Value::from(rotation as f64 / 60_000.0));
        }
        if let Some(ph) = shape.placeholder {
            data.insert("placeholder".into(), Value::from(attr(ph, "type").unwrap_or("content")));
            if templates {
                if let Some(idx) = attr(ph, "idx").and_then(py_int) {
                    data.insert("idx".into(), Value::from(idx));
                }
            }
        }
        let kind = shape.kind();
        if kind == "sp" {
            data.insert("preset".into(), shape.preset().map_or(Value::Null, Value::from));
            adjusted(shape, &mut data);
            outline(shape, bounds, drawn, &mut data);
            Self::filled(shape, resolved, &mut data);
            if let Some((resolution, body)) = resolved.and_then(|r| body_of(r).map(|b| (r, b))) {
                self.text(shape, resolution.layer, body, &mut data);
            }
        }
        if matches!(kind, "sp" | "cxnSp" | "pic") {
            if let Some(line) = self.line(shape) {
                data.insert("line".into(), line);
            }
        }
        effects_into(shape, resolved.and_then(|r| r.effects.as_ref()), &mut data);
        match kind {
            "cxnSp" => {
                for (end, tag) in [("from", "stCxn"), ("to", "endCxn")] {
                    if let Some(connection) = self.connection(shape, tag) {
                        data.insert(end.into(), connection);
                    }
                }
            }
            "grpSp" => {
                data.insert(
                    "children".into(),
                    Value::Array(members.iter().map(|m| self.address(m.as_ref())).collect()),
                );
            }
            "pic" => {
                if let Some(image) = self.image(shape) {
                    data.insert("image".into(), image);
                }
            }
            "graphicFrame" => self.frame(shape, &mut data),
            _ => {}
        }
        if let Some(resolved) = resolved {
            crate::read::symbols::add_symbols(resolved, &mut data);
            if let Some(faces) = self.drawing.and_then(|d| faces_json(&asked(resolved), d)) {
                data.insert("faces".into(), faces);
            }
        }
        data
    }

    /// The fill drawn: a solid fill's colour as written and as resolved, another's kind;
    /// `none` where the chain states `a:noFill` or the style's `a:fillRef` is `idx="0"`.
    fn fill(resolved: Option<&Resolution>) -> Option<Value> {
        let Some(Kind::Shape(look)) = resolved.map(|r| &r.kind) else {
            return None;
        };
        let source = look.fill_source.as_ref();
        if let Some(FillSource::Stated { fill: Fill::Group, .. }) = source {
            return Some(json!({"kind": "group"}));
        }
        let Some(paint) = look.fill.as_ref() else {
            let none = matches!(source, Some(FillSource::Reference { idx: 0, .. }));
            return none.then(|| json!({"kind": "none"}));
        };
        let kind = match &paint.fill {
            Resolved::Solid(colour) => {
                let stated = match source {
                    Some(FillSource::Stated {
                        fill: Fill::Solid(stated),
                        ..
                    }) => Some(stated),
                    Some(FillSource::Reference { colour, .. }) => colour.as_ref(),
                    _ => None,
                };
                let mut out = Map::new();
                if let Some(stated) = stated {
                    out.insert("color".into(), Value::from(stated_text(stated)));
                }
                out.insert("hex".into(), Value::from(hex(colour.rgb)));
                return Some(Value::Object(out));
            }
            Resolved::None => "none",
            Resolved::Gradient(_) => "gradient",
            Resolved::Pattern { .. } => "pattern",
            Resolved::Image(_) => "image",
        };
        Some(json!({ "kind": kind }))
    }

    /// Its fill, and the gradient where it is one.
    fn filled(shape: &Shape<'_>, resolved: Option<&Resolution>, data: &mut Map<String, Value>) {
        if let Some(fill) = Self::fill(resolved) {
            data.insert("fill".into(), with_mode(fill, shape));
        }
        if let Some(gradient) = Self::gradient(resolved) {
            data.insert("gradient".into(), gradient);
        }
    }

    /// A gradient it is filled with, as the tools' `gradient` takes one: as the shape or its
    /// placeholder states it, else (its theme's) as drawn.
    fn gradient(resolved: Option<&Resolution>) -> Option<Value> {
        let Kind::Shape(look) = &resolved?.kind else {
            return None;
        };
        if let Some(FillSource::Stated {
            fill: Fill::Gradient(stated),
            ..
        }) = look.fill_source.as_ref()
        {
            return Some(gradient_json(stated));
        }
        match &look.fill.as_ref()?.fill {
            Resolved::Gradient(drawn) => Some(drawn_gradient_json(drawn)),
            _ => None,
        }
    }

    /// A colour as 0.1's `color_json` gives it: as written and as resolved on this sheet.
    fn colour_json(&self, colour: &Element) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("color".into(), Value::from(colour_text(colour)));
        let resolved = self
            .context
            .and_then(|c| c.colours().resolve(&colour_node(colour)?).ok().flatten());
        if let Some(r) = resolved {
            out.insert("hex".into(), Value::from(hex(r.rgb)));
        }
        out
    }

    /// Its text: whole, the sizes of its runs, their colours as written, the colour it is
    /// drawn in and where that comes from, and the body's settings as they apply.
    fn text(
        &self,
        shape: &Shape<'_>,
        sheet: ooxml_slides_layout::Layer,
        body: &ResolvedBody,
        data: &mut Map<String, Value>,
    ) {
        let text = child(shape.element, "txBody")
            .map(crate::read::compact::body_text)
            .unwrap_or_default();
        if text.is_empty() {
            return;
        }
        data.insert("text".into(), Value::from(text));
        let runs = crate::read::compact::drawn_runs(shape, sheet, body);
        let scale = body.properties.font_scale;
        let mut sizes: Vec<f64> = Vec::new();
        for run in runs.iter().filter(|r| r.has_text) {
            let size = round2(run.size.unwrap_or(18.0) * scale);
            if !sizes.contains(&size) {
                sizes.push(size);
            }
        }
        sizes.sort_by(f64::total_cmp);
        if !sizes.is_empty() {
            data.insert(
                "sizes".into(),
                Value::Array(sizes.into_iter().map(Value::from).collect()),
            );
        }
        for (key, set) in [
            ("bold", styled(&runs, |r| r.bold)),
            ("italic", styled(&runs, |r| r.italic)),
        ] {
            if let Some(set) = set {
                data.insert(key.into(), set);
            }
        }
        let mut written: Vec<String> = Vec::new();
        for colour in runs.iter().filter(|r| r.has_text).filter_map(|r| r.written) {
            let text = colour_text(colour);
            if !written.contains(&text) {
                written.push(text);
            }
        }
        if !written.is_empty() {
            data.insert(
                "text_colors".into(),
                Value::Array(written.into_iter().map(Value::from).collect()),
            );
        }
        if let Some((colour, source)) = crate::read::compact::drawn_colour_and_source(&runs) {
            data.insert("text_color".into(), Value::from(colour));
            if let Some(source) = source {
                data.insert("color_source".into(), Value::from(source));
            }
        }
        let p = &body.properties;
        let (anchor, autofit) = (anchor_name(&p.anchor), autofit_name(&p.auto_fit));
        let inset = |v: f64| Value::from(round2(v / ooxml_slides::EMU_PER_POINT));
        data.insert(
            "frame".into(),
            json!({
                "insets": [inset(p.margin_left), inset(p.margin_top), inset(p.margin_right), inset(p.margin_bottom)],
                "anchor": anchor,
                "autofit": autofit,
                "wrap": p.wrap != "none",
            }),
        );
    }

    /// Its own outline, as stated: its colour, width and dash; not visible for `a:noFill`.
    fn line(&self, shape: &Shape<'_>) -> Option<Value> {
        let line = own_line(shape)?;
        if !line.visible {
            return Some(json!({"visible": false}));
        }
        let mut out = Map::new();
        if let Some(colour) = line.colour {
            out.extend(self.colour_json(colour));
        }
        if let Some(fade) = line.fade {
            out.insert("color".into(), Value::from(fade));
        }
        if let Some(width) = line.width {
            out.insert("width".into(), pt(width));
        }
        if let Some(dash) = line.dash.filter(|d| !d.is_empty()) {
            out.insert("dash".into(), Value::from(dash));
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }

    /// A connector's end: the shape it is glued to and the site.
    fn connection(&self, shape: &Shape<'_>, tag: &str) -> Option<Value> {
        let reference = child(shape.element, "nvCxnSpPr")
            .and_then(|n| child(n, "cNvCxnSpPr"))
            .and_then(|c| child(c, tag))?;
        let id = attr(reference, "id")?;
        let site = attr(reference, "idx").and_then(py_int)?;
        let target = self.ids.get(id)?;
        Some(json!({"shape": self.address(target.as_ref()), "site": site}))
    }

    /// What a shape says beside what it draws (round 61): its alt text and click link.
    fn said(&self, shape: &Shape<'_>, data: &mut Map<String, Value>) {
        for (key, field) in [("alt_text", "descr"), ("alt_title", "title")] {
            if let Some(value) = info(shape).and_then(|i| attr(i, field)).filter(|v| !v.is_empty()) {
                data.insert(key.into(), Value::from(value));
            }
        }
        if let Some(link) = info(shape)
            .and_then(|i| child(i, "hlinkClick"))
            .and_then(|h| self.link(h))
        {
            data.insert("link".into(), Value::from(link));
        }
    }

    /// Where a click hyperlink goes: its address (an external one), the slide it jumps to
    /// (`s:257`), else its action as written (`ppaction://hlinkshowjump?jump=nextslide`).
    fn link(&self, hyperlink: &Element) -> Option<String> {
        let id = hyperlink.attribute(Some(REL), "id").filter(|id| !id.is_empty());
        let action = attr(hyperlink, "action").filter(|a| !a.is_empty());
        let Some(id) = id else {
            return action.map(str::to_owned);
        };
        let relationships = self.deck.package().relationships(self.part).ok()?;
        let relationship = relationships.get(id)?;
        if relationship.external {
            return Some(relationship.target.clone());
        }
        let jumped = relationship
            .target_part
            .as_deref()
            .and_then(|part| self.deck.slides().iter().find(|s| s.part == part));
        match jumped {
            Some(slide) => Some(format!("s:{}", slide.id)),
            None => action.map(str::to_owned).or_else(|| Some(relationship.target.clone())),
        }
    }

    /// A picture's image: its pixels; whether it shows an SVG; whether it plays a video or a
    /// sound (round 61).
    fn image(&self, shape: &Shape<'_>) -> Option<Value> {
        let mut out = Map::new();
        if let Some(media) = media_of(self.deck, self.part, shape.element) {
            out.insert("media".into(), Value::from(media));
        }
        let Some(blip) = child(shape.element, "blipFill").and_then(|f| child(f, "blip")) else {
            return (!out.is_empty()).then_some(Value::Object(out));
        };
        let package = self.deck.package();
        let embed = blip.attribute(Some(REL), "embed");
        if let Some(data) = related(package, self.part, embed).and_then(|p| package.read(&p).ok().flatten()) {
            if let Some((w, h)) =
                ooxml_drawingml::picture_header::image_pixel_size(&data).filter(|(w, h)| *w > 0 && *h > 0)
            {
                out.insert("px".into(), json!([w, h]));
            }
        }
        let svg = crate::read::outline::shows_svg(self.deck, self.part, shape);
        if svg {
            out.insert("svg".into(), Value::from(true));
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }

    /// A graphic frame's table (its size, its cells' fills and text colours as written), chart
    /// or SmartArt.
    fn frame(&self, shape: &Shape<'_>, data: &mut Map<String, Value>) {
        let graphic = child(shape.element, "graphic").and_then(|g| child(g, "graphicData"));
        if let Some(table) = graphic.and_then(|d| child(d, "tbl")) {
            let rows: Vec<&Element> = children(table, "tr").collect();
            let columns = child(table, "tblGrid").map_or(0, |g| children(g, "gridCol").count());
            data.insert("table".into(), json!({"rows": rows.len(), "columns": columns}));
            let mut fills: Vec<(String, Vec<Value>)> = Vec::new();
            let mut texts: Vec<(String, Vec<Value>)> = Vec::new();
            let add = |into: &mut Vec<(String, Vec<Value>)>, key: String, at: &str| match into
                .iter_mut()
                .find(|(k, _)| *k == key)
            {
                Some((_, list)) => list.push(Value::from(at)),
                None => into.push((key, vec![Value::from(at)])),
            };
            for (r, row) in rows.iter().enumerate() {
                for (c, cell) in children(row, "tc").take(columns).enumerate() {
                    let at = format!("{r},{c}");
                    let fill = child(cell, "tcPr").and_then(fill_element);
                    if let Some(colour) = fill.filter(|f| local(f) == "solidFill").and_then(first_colour) {
                        add(&mut fills, colour_text(colour), &at);
                    }
                    for colour in run_colours(child(cell, "txBody")) {
                        add(&mut texts, colour, &at);
                    }
                }
            }
            let object = |list: Vec<(String, Vec<Value>)>| {
                Value::Object(list.into_iter().map(|(k, v)| (k, Value::Array(v))).collect())
            };
            if !fills.is_empty() {
                data.insert("cell_fills".into(), object(fills));
            }
            if !texts.is_empty() {
                data.insert("cell_text_colors".into(), object(texts));
            }
            cells(table, rows.len(), columns, data);
        } else if graphic.and_then(|d| child(d, "chart")).is_some() {
            data.insert("chart".into(), Value::from(true));
        } else if graphic.and_then(|d| child(d, "relIds")).is_some() {
            data.insert("smartart".into(), Value::from(true));
        } else if graphic.is_some_and(is_ole) {
            data.insert("ole".into(), Value::from(true));
        }
    }
}

/// Whether the text of `runs` has a style: `true`, `mixed`, or nothing where none of it has.
fn styled(
    runs: &[crate::read::compact::Drawn<'_>],
    has: impl Fn(&crate::read::compact::Drawn<'_>) -> bool,
) -> Option<Value> {
    // (white space shows no weight)
    let shown = || runs.iter().filter(|r| r.has_text && r.weight > 0);
    match (shown().any(&has), shown().all(&has)) {
        (false, _) => None,
        (true, true) => Some(Value::from(true)),
        (true, false) => Some(Value::from("mixed")),
    }
}

/// A picture fill's entry with how the shape's own picture fill is laid out (round 63):
/// `mode` `tile` or `stretch`.
fn with_mode(mut fill: Value, shape: &Shape<'_>) -> Value {
    let own = child(shape.element, "spPr").and_then(|p| child(p, "blipFill"));
    if let (Some(map), Some(own)) = (fill.as_object_mut(), own) {
        if map.get("kind").and_then(Value::as_str) == Some("image") {
            let mode = if child(own, "tile").is_some() {
                "tile"
            } else {
                "stretch"
            };
            map.insert("mode".into(), Value::from(mode));
        }
    }
    fill
}

/// The rows of a table's cell texts geometry gives at most (round 63).
const CELL_ROWS: usize = 50;
/// The columns of a table's cell texts geometry gives at most.
const CELL_COLUMNS: usize = 20;
/// The characters of one cell's text geometry gives at most.
const CELL_CHARS: usize = 200;
/// Where a table's whole text is read when geometry's cells are cut.
const WHOLE_TABLE: &str = "ppt_read_slides detail=outline";

/// A table's cell texts, row by row (`cells`): a cell a merge hides `null`, its paragraphs
/// apart by `\n`; within [`CELL_ROWS`], [`CELL_COLUMNS`] and [`CELL_CHARS`], and what did not
/// fit said in `cells_cut` with where the whole table is read (rule 4).
fn cells(table: &Element, rows: usize, columns: usize, data: &mut Map<String, Value>) {
    let (shown_rows, shown_columns) = (rows.min(CELL_ROWS), columns.min(CELL_COLUMNS));
    let mut grid = vec![vec![Value::Null; shown_columns]; shown_rows];
    let mut cut_cells = 0usize;
    for (r, c, text) in crate::read::outline::visible_cells(table) {
        let Some(slot) = grid.get_mut(r).and_then(|row| row.get_mut(c)) else {
            continue;
        };
        let text = match text.char_indices().nth(CELL_CHARS) {
            Some((at, _)) => {
                cut_cells += 1;
                format!("{}…", &text[..at])
            }
            None => text,
        };
        *slot = Value::from(text);
    }
    if shown_rows == 0 || shown_columns == 0 {
        return;
    }
    data.insert(
        "cells".into(),
        Value::Array(grid.into_iter().map(Value::Array).collect()),
    );
    if shown_rows < rows || shown_columns < columns || cut_cells > 0 {
        let mut cut = Map::new();
        if shown_rows < rows {
            cut.insert("rows_shown".into(), json!([shown_rows, rows]));
        }
        if shown_columns < columns {
            cut.insert("columns_shown".into(), json!([shown_columns, columns]));
        }
        if cut_cells > 0 {
            cut.insert("texts_cut".into(), json!({"cells": cut_cells, "at_chars": CELL_CHARS}));
        }
        cut.insert("read_whole".into(), Value::from(WHOLE_TABLE));
        data.insert("cells_cut".into(), Value::Object(cut));
    }
}

/// Whether a frame's graphic is an OLE object (`p:oleObj`, PowerPoint's within
/// `mc:AlternateContent` too).
fn is_ole(graphic: &Element) -> bool {
    const OLE_URI: &str = "http://schemas.openxmlformats.org/presentationml/2006/ole";
    fn holds_ole(element: &Element) -> bool {
        local(element) == "oleObj" || element.child_elements().any(|c| holds_ole(c))
    }
    attr(graphic, "uri") == Some(OLE_URI) || holds_ole(graphic)
}

/// A shape's own outline (`p:spPr/a:ln`, 0.1's `LineFormat`), as stated.
pub(crate) struct OwnLine<'t> {
    /// Whether it is drawn: not `a:noFill`.
    pub visible: bool,
    /// Its solid fill's colour.
    pub colour: Option<&'t Element>,
    /// Its gradient's colours in order, as the tools take them: `accent1 > accent2`.
    pub fade: Option<String>,
    /// Its width, EMU.
    pub width: Option<i64>,
    /// Its dash preset.
    pub dash: Option<&'t str>,
}

/// `shape`'s own outline, where it states one.
pub(crate) fn own_line<'t>(shape: &Shape<'t>) -> Option<OwnLine<'t>> {
    let line = child(shape.element, "spPr").and_then(|p| child(p, "ln"))?;
    let fill = elements(line).find(|e| LINE_FILLS.contains(&local(e)));
    Some(OwnLine {
        visible: !fill.is_some_and(|f| local(f) == "noFill"),
        colour: fill.filter(|f| local(f) == "solidFill").and_then(first_colour),
        fade: fill.filter(|f| local(f) == "gradFill").and_then(fade_text),
        width: attr(line, "w").and_then(py_int),
        dash: child(line, "prstDash").and_then(|d| attr(d, "val")),
    })
}

/// The colours of a gradient fill as the line tools take them, in order, one stated twice at
/// its end once.
fn fade_text(gradient: &Element) -> Option<String> {
    let stops = child(gradient, "gsLst").into_iter().flat_map(|l| children(l, "gs"));
    let at = |stop: &Element| attr(stop, "pos").and_then(py_int).unwrap_or(0);
    let mut stops: Vec<(i64, String)> = stops
        .filter_map(|stop| Some((at(stop), colour_text(first_colour(stop)?))))
        .collect();
    stops.sort_by_key(|(at, _)| *at);
    stops.dedup();
    let texts: Vec<String> = stops.into_iter().map(|(_, text)| text).collect();
    (!texts.is_empty()).then(|| texts.join(" > "))
}

/// The explicit colours of a text body's runs (fields among them) with text, each once.
fn run_colours(body: Option<&Element>) -> Vec<String> {
    let mut seen = Vec::new();
    for paragraph in body.into_iter().flat_map(|b| children(b, "p")) {
        for run in elements(paragraph).filter(|e| matches!(local(e), "r" | "fld")) {
            let has_text = child(run, "t").is_some_and(|t| !ooxml_xml::view::text(t).is_empty());
            let colour = child(run, "rPr")
                .and_then(fill_element)
                .filter(|f| local(f) == "solidFill")
                .and_then(first_colour);
            if let (true, Some(colour)) = (has_text, colour) {
                let text = colour_text(colour);
                if !seen.contains(&text) {
                    seen.push(text);
                }
            }
        }
    }
    seen
}

pub(crate) fn fill_element(properties: &Element) -> Option<&Element> {
    elements(properties).find(|e| FILLS.contains(&local(e)))
}

pub(crate) fn first_colour(holder: &Element) -> Option<&Element> {
    elements(holder).find(|e| {
        matches!(
            local(e),
            "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "hslClr" | "scrgbClr"
        )
    })
}

/// A colour as the resolver read it, written as [`colour_text`] writes its element: `#` and
/// the value of an sRGB colour, a scheme slot or system colour's name, then its transforms.
/// An sRGB value is upper-cased as the resolver reads it, where 0.1 kept a file's lower case
/// (decision `stated-hex-upper-case-2026-12-02`, a representation difference of Decision 12's
/// class: the colour is the same; one corpus deck, pptarena-082, 14 shapes).
pub(crate) fn stated_text(colour: &SourceColour) -> String {
    let mut parts = vec![match colour {
        SourceColour::Srgb { hex, .. } => format!("#{hex}"),
        SourceColour::Scheme { slot, .. } => slot.clone(),
        SourceColour::System { value, .. } => value.clone(),
    }];
    for transform in colour.transforms() {
        let name = transform.kind.name();
        if transform.kind.valueless() {
            parts.push(name.to_owned());
        } else if PERCENT.contains(&name) {
            parts.push(format!("{name}={}%", general(transform.value / 1000.0, 6)));
        } else {
            parts.push(format!("{name}={}", general(transform.value, 17)));
        }
    }
    parts.join(" ")
}

/// A colour as the tools write one (0.1's `color_text`): `accent2 lumMod=75%`, `#1F4E79`.
pub(crate) fn colour_text(colour: &Element) -> String {
    let value = attr(colour, "val").unwrap_or("");
    let mut parts = vec![if local(colour) == "srgbClr" {
        format!("#{value}")
    } else {
        value.to_owned()
    }];
    for transform in elements(colour) {
        let name = local(transform);
        match attr(transform, "val").and_then(py_int) {
            None => parts.push(name.to_owned()),
            #[allow(clippy::cast_precision_loss, reason = "a transform is far below 2^52")]
            Some(v) if PERCENT.contains(&name) => parts.push(format!("{name}={}%", general(v as f64 / 1000.0, 6))),
            Some(v) => parts.push(format!("{name}={v}")),
        }
    }
    parts.join(" ")
}

fn kind_of(shape: &Shape<'_>) -> &'static str {
    super::compact::kind_word(shape.kind())
}

fn xfrm_of<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    match shape.kind() {
        "graphicFrame" => child(shape.element, "xfrm"),
        "grpSp" => child(shape.element, "grpSpPr").and_then(|p| child(p, "xfrm")),
        _ => child(shape.element, "spPr").and_then(|p| child(p, "xfrm")),
    }
}

/// The frame a placeholder without one of its own is drawn with: the one along its chain.
fn inherited_frame(shape: &Shape<'_>, resolved: Option<&Resolution>) -> Option<Frame> {
    let resolved = resolved?;
    if shape.placeholder.is_none() || (resolved.chain.layout.is_none() && resolved.chain.master.is_none()) {
        return None;
    }
    let t = &resolved.transform;
    Some((
        whole(t.offset_x),
        whole(t.offset_y),
        whole(t.extent_width),
        whole(t.extent_height),
    ))
}

/// EMU to a whole EMU, ties to even (0.1's `round`).
fn whole(value: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "a frame's EMU fit an i64")]
    let rounded = value.round_ties_even() as i64;
    rounded
}

/// A body's anchor as the tools name it (0.1's `TextFrame.anchor`): `top`, `middle`...
pub(crate) fn anchor_name(anchor: &str) -> &str {
    match anchor {
        "t" => "top",
        "ctr" => "middle",
        "b" => "bottom",
        "just" => "justified",
        "dist" => "distributed",
        other => other,
    }
}

/// A body's autofit as the tools name it (0.1's `TextFrame.autofit`).
pub(crate) fn autofit_name(autofit: &str) -> &'static str {
    match autofit {
        "normAutofit" => "normal",
        "spAutofit" => "shape",
        _ => "none",
    }
}

pub(crate) fn body_of(resolved: &Resolution) -> Option<&ResolvedBody> {
    match &resolved.kind {
        Kind::Shape(look) => look.text.as_ref(),
        _ => None,
    }
}

pub(crate) fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}
