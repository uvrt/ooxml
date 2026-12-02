//! Owns: `ppt_read_slides`'s `geometry` entries ([`entries`]), as pptx-agent 0.1.27's
//! `_shape_json`: one per shape of each sheet asked for, a group before its members, with its
//! place in the stacking order, its frame and what it draws on the slide
//! (`ooxml_slides_layout::resolve::geometry`; a table's height its rows' as fitted,
//! `fit_tables`), its fill and outline (the colour as written with the colour it resolves to),
//! its text's sizes and colours, its connections, its picture's pixels and its table's cells.
//!
//! What a shape looks like is the resolver's (`SheetContext`): the kind of fill drawn, the
//! colour drawn, the text body's settings as they apply. What a colour is written as is read
//! where the resolver found it: the shape's own `a:spPr`, its layout's and master's
//! placeholders', else its style's `a:fillRef` (inherited along its chain where it states
//! none, decision `placeholder-style-inherited-2026-12-02`).
//!
//! Must not: change the deck, or resolve a value itself (the resolver's).

use crate::read::compact::Listed;
use crate::read::outline::{related, ReadError, REL};
use crate::read::sheet::{box_pt, pt, Frame, Member, Shape, Sheet};
use ooxml_base::pyfmt::{general, round2};
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::resolve::Resolved;
use ooxml_slides::{Deck, PartKind, SlidesError};
use ooxml_slides_layout::faces::deck_measure;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::{fit_tables, resolve_slide, Element as Resolution, Fitting, Kind, SheetContext};
use ooxml_xml::view::{attr, child, children, elements, local, py_int};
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
/// `templates` (a read with a layout or master in it).
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn entries(deck: &Deck, sheets: &[Placed], templates: bool) -> Result<Vec<Value>, ReadError> {
    let mut out = Vec::new();
    for placed in sheets {
        let part = placed.listed.part.as_str();
        let prefix = placed.listed.prefix.as_str();
        let sheet = Sheet::of(deck, part)?;
        let context = SheetContext::new(deck, part)?;
        let chain = Chained::of(deck, part)?;
        let mut shapes = Vec::new();
        walk(sheet.members(), None, &mut shapes);
        let ids: HashMap<&str, Option<String>> = shapes
            .iter()
            .rev()
            .filter_map(|(s, _, _)| Some((raw_id(s)?, s.local.clone())))
            .collect();
        let grids = grids(deck, part, &shapes)?;
        for (z, (shape, members, group)) in shapes.iter().enumerate() {
            let resolved = context.as_ref().and_then(|c| c.shape(&shape.path));
            let at = At {
                deck,
                part,
                prefix,
                context: context.as_ref(),
                chain: &chain,
                ids: &ids,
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
            let mut ordered = Map::new();
            ordered.insert("slide".into(), Value::from(placed.place.clone()));
            ordered.extend(entry);
            out.push(Value::Object(ordered));
        }
    }
    Ok(out)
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

/// A shape's `p:cNvPr`.
fn info<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    elements(shape.element)
        .find(|e| local(e).starts_with("nv"))
        .and_then(|nv| child(nv, "cNvPr"))
}

fn raw_id<'t>(shape: &Shape<'t>) -> Option<&'t str> {
    info(shape).and_then(|i| attr(i, "id"))
}

/// The placeholders a sheet's placeholders inherit from: its layout's and master's trees.
struct Chained {
    layout: Option<Sheet>,
    master: Option<Sheet>,
}

impl Chained {
    fn of(deck: &Deck, part: &str) -> Result<Chained, SlidesError> {
        let (layout, master) = match deck.kind_of(part) {
            Some(PartKind::Slide) => {
                let layout = deck
                    .slides()
                    .iter()
                    .find(|e| e.part == part)
                    .and_then(|e| e.layout.clone());
                let master = layout.as_deref().and_then(|l| deck.master_of(l)).map(str::to_owned);
                (layout, master)
            }
            Some(PartKind::Layout) => (None, deck.master_of(part).map(str::to_owned)),
            _ => (None, None),
        };
        Ok(Chained {
            layout: layout.map(|l| Sheet::of(deck, &l)).transpose()?,
            master: master.map(|m| Sheet::of(deck, &m)).transpose()?,
        })
    }

    /// The top-level shape at tree index `index` of the layout's (or master's) tree.
    fn at(sheet: Option<&Sheet>, index: Option<usize>) -> Option<&Element> {
        let index = index?;
        sheet?
            .shapes()
            .into_iter()
            .find(|s| s.top && s.path == [index])
            .map(|s| s.element)
    }
}

/// Each table's drawn grid on a sheet, by its path: its columns' widths and its rows'
/// heights, each grown to fit its text on a slide (`fit_tables`), as stored elsewhere.
fn grids(deck: &Deck, part: &str, shapes: &[Walked<'_>]) -> Result<HashMap<Vec<usize>, (f64, f64)>, SlidesError> {
    let mut out = HashMap::new();
    let tables: Vec<(&Shape<'_>, &Element)> = shapes.iter().filter_map(|(s, _, _)| Some((s, table_of(s)?))).collect();
    if tables.is_empty() {
        return Ok(out);
    }
    let mut fitted: HashMap<Vec<usize>, f64> = HashMap::new();
    if let Some(entry) = deck.slides().iter().find(|e| e.part == part) {
        if let Some(slide) = resolve_slide(deck, entry)? {
            let measure = deck_measure(deck);
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
            let fitting = Fitting::new(deck, entry, Clock::from_unix(seconds), &measure);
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
    chain: &'a Chained,
    ids: &'a HashMap<&'a str, Option<String>>,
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
            data.insert("preset".into(), preset(shape));
            if let Some(fill) = self.fill(shape, resolved) {
                data.insert("fill".into(), fill);
            }
            if let Some(body) = resolved.and_then(body_of) {
                self.text(shape, body, &mut data);
            }
        }
        if matches!(kind, "sp" | "cxnSp" | "pic") {
            if let Some(line) = self.line(shape) {
                data.insert("line".into(), line);
            }
        }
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
        data
    }

    /// The fill drawn: a solid fill's colour as written and as resolved, another's kind.
    fn fill(&self, shape: &Shape<'_>, resolved: Option<&Resolution>) -> Option<Value> {
        if child(shape.element, "spPr")
            .and_then(fill_element)
            .is_some_and(|f| local(f) == "grpFill")
        {
            return Some(json!({"kind": "group"}));
        }
        let Some(Kind::Shape(look)) = resolved.map(|r| &r.kind) else {
            return None;
        };
        let Some(paint) = look.fill.as_ref() else {
            // nothing drawn: `none` where the chain says so (0.1's `Fill("none")`)
            return self.states_no_fill(shape, resolved).then(|| json!({"kind": "none"}));
        };
        let kind = match &paint.fill {
            Resolved::Solid(colour) => {
                let mut out = Map::new();
                if let Some(written) = self.fill_colour(shape, resolved) {
                    out.insert("color".into(), Value::from(colour_text(written)));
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

    /// The colour element a solid fill is written with: the nearest `a:spPr` along the
    /// chain that states a fill, else the nearest style's `a:fillRef`.
    fn fill_colour<'e>(&'e self, shape: &Shape<'e>, resolved: Option<&Resolution>) -> Option<&'e Element> {
        let holders = self.holders(shape, resolved);
        for holder in holders.into_iter().flatten() {
            if let Some(fill) = child(holder, "spPr").and_then(fill_element) {
                return (local(fill) == "solidFill").then(|| first_colour(fill)).flatten();
            }
        }
        holders
            .into_iter()
            .flatten()
            .find_map(|h| child(h, "style"))
            .and_then(|s| child(s, "fillRef"))
            .and_then(first_colour)
    }

    /// Whether the nearest `a:spPr` along the chain that states a fill states `a:noFill`, or
    /// none states one and the nearest style's `a:fillRef` is `idx="0"`.
    fn states_no_fill(&self, shape: &Shape<'_>, resolved: Option<&Resolution>) -> bool {
        let holders = self.holders(shape, resolved);
        if let Some(fill) = holders
            .into_iter()
            .flatten()
            .find_map(|h| child(h, "spPr").and_then(fill_element))
        {
            return local(fill) == "noFill";
        }
        holders
            .into_iter()
            .flatten()
            .find_map(|h| child(h, "style"))
            .and_then(|s| child(s, "fillRef"))
            .and_then(|r| attr(r, "idx"))
            .and_then(py_int)
            == Some(0)
    }

    /// The shape and the layout's and master's placeholders it inherits from.
    fn holders<'e>(&'e self, shape: &Shape<'e>, resolved: Option<&Resolution>) -> [Option<&'e Element>; 3] {
        let chain = resolved.map(|r| r.chain).unwrap_or_default();
        [
            Some(shape.element),
            Chained::at(self.chain.layout.as_ref(), chain.layout),
            Chained::at(self.chain.master.as_ref(), chain.master),
        ]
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
    fn text(&self, shape: &Shape<'_>, body: &ResolvedBody, data: &mut Map<String, Value>) {
        let text = child(shape.element, "txBody")
            .map(crate::read::compact::body_text)
            .unwrap_or_default();
        if text.is_empty() {
            return;
        }
        data.insert("text".into(), Value::from(text));
        let runs = crate::read::compact::drawn_runs(shape, body);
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
        let anchor = match p.anchor.as_str() {
            "t" => "top",
            "ctr" => "middle",
            "b" => "bottom",
            "just" => "justified",
            "dist" => "distributed",
            other => other,
        };
        let autofit = match p.auto_fit.as_str() {
            "normAutofit" => "normal",
            "spAutofit" => "shape",
            _ => "none",
        };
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
        let line = child(shape.element, "spPr").and_then(|p| child(p, "ln"))?;
        let fill = elements(line).find(|e| LINE_FILLS.contains(&local(e)));
        if fill.is_some_and(|f| local(f) == "noFill") {
            return Some(json!({"visible": false}));
        }
        let mut out = Map::new();
        if let Some(colour) = fill.filter(|f| local(f) == "solidFill").and_then(first_colour) {
            out.extend(self.colour_json(colour));
        }
        if let Some(width) = attr(line, "w").and_then(py_int) {
            out.insert("width".into(), pt(width));
        }
        if let Some(dash) = child(line, "prstDash").and_then(|d| attr(d, "val")) {
            if !dash.is_empty() {
                out.insert("dash".into(), Value::from(dash));
            }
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

    /// A picture's image: its pixels; whether it shows an SVG.
    fn image(&self, shape: &Shape<'_>) -> Option<Value> {
        let blip = child(shape.element, "blipFill").and_then(|f| child(f, "blip"))?;
        let package = self.deck.package();
        let mut out = Map::new();
        let embed = blip.attribute(Some(REL), "embed");
        if let Some(data) = related(package, self.part, embed).and_then(|p| package.read(&p).ok().flatten()) {
            if let Some((w, h)) = ooxml_render::image::image_pixel_size(&data).filter(|(w, h)| *w > 0 && *h > 0) {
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
        } else if graphic.and_then(|d| child(d, "chart")).is_some() {
            data.insert("chart".into(), Value::from(true));
        } else if graphic.and_then(|d| child(d, "relIds")).is_some() {
            data.insert("smartart".into(), Value::from(true));
        }
    }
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

fn fill_element(properties: &Element) -> Option<&Element> {
    elements(properties).find(|e| FILLS.contains(&local(e)))
}

fn first_colour(holder: &Element) -> Option<&Element> {
    elements(holder).find(|e| {
        matches!(
            local(e),
            "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "hslClr" | "scrgbClr"
        )
    })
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
    match shape.kind() {
        "sp" => "shape",
        "pic" => "picture",
        "cxnSp" => "connector",
        "grpSp" => "group",
        _ => "graphic_frame",
    }
}

fn xfrm_of<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    match shape.kind() {
        "graphicFrame" => child(shape.element, "xfrm"),
        "grpSp" => child(shape.element, "grpSpPr").and_then(|p| child(p, "xfrm")),
        _ => child(shape.element, "spPr").and_then(|p| child(p, "xfrm")),
    }
}

/// 0.1's `preset`: the preset's name, `custom` for a freeform, null without geometry.
fn preset(shape: &Shape<'_>) -> Value {
    let Some(properties) = child(shape.element, "spPr") else {
        return Value::Null;
    };
    if let Some(geometry) = child(properties, "prstGeom") {
        return attr(geometry, "prst").map_or(Value::Null, Value::from);
    }
    if child(properties, "custGeom").is_some() {
        return Value::from("custom");
    }
    Value::Null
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

fn body_of(resolved: &Resolution) -> Option<&ResolvedBody> {
    match &resolved.kind {
        Kind::Shape(look) => look.text.as_ref(),
        _ => None,
    }
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}
