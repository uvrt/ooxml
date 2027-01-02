//! Owns: `ppt_add_svg` (new since 0.1): a drawing written as SVG made into a slide's own
//! shapes, in one undo step. `ooxml_drawingml::svg_design` says what the SVG draws; here each
//! thing gets its id, its name (the SVG's id) and its ref, its colours the theme's where they
//! are the same ([`paint`]), its text laid out, put where the SVG has it and moved into the
//! shape it stands in ([`words`]), the images it names found and placed as pictures ([`pictures`]), its
//! `title` and `desc` the alternative text, the values its text names by reference put in ([`values`]),
//! the looks of the deck it names put on what was made ([`looks`]), the shapes
//! of the slide it names given their places in it ([`placed`]); and the reply says
//! what was made and where ([`listing`]), what was not, and which text stayed apart, with why.
//!
//! Must not: read SVG, write DrawingML itself (`ooxml_slides::new_shapes`, `shape_props`), or
//! change anything the slide has but the place and size of a shape the drawing names.

mod listing;
mod looks;
mod once;
mod paint;
mod pictures;
mod placed;
mod values;
mod words;

use crate::args::{AddSvg, AddSvgText};
use crate::call::DeckCall;
use crate::checks::{Measuring, Told};
use crate::edit::{DeckEdit, Working};
use crate::looks::readable::Asked;
use crate::place::{host_at, Host};
use crate::shapes::add_picture::Related;
use crate::shapes::new_look::theme_part;
use crate::shapes::set_shape::nv_tag;
use looks::Known;
use ooxml_drawingml::freeform::Freeform;
use ooxml_drawingml::svg_design::{
    self, turned_box, Alt, Design, Form, Given, Item, Made, Note, Objects, Overflow, Picture, Place, Shape, TextBlock,
};
use ooxml_drawingml::svg_picture::{looks_like_svg, parse_svg, SVG_NS};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::{default_name, group, shape_name, with_shapes_added, FREEFORM_NAME, TEXT_BOX_NAME};
use ooxml_slides::{ShapeIndex, Sheet};
use ooxml_slides_layout::SheetContext;
use ooxml_tools::refs::{fold_ref, is_ref_name};
use ooxml_tools::written::InMarkup;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_pictures::{image_blob, PictureInputs};
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Tree};
use paint::{Palette, Unnamed};
use pictures::Shown;
use placed::{Placed, Put};
use serde_json::{json, Map, Value};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use values::Values;
use words::{Laid, Words};

const WHERE: &str = "tools-slides:add_svg";
/// The largest SVG read, in bytes.
const LIMIT: usize = 1024 * 1024;
/// The most names said without a ref.
const NAMED: usize = 20;
/// The most elements a note names: those that take most of the slide.
const NOTED: usize = 5;
/// The SVG a refusal gives as one that works.
const EXAMPLE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 960 540\"><rect id=\"card\" x=\"60\" \
                       y=\"60\" width=\"200\" height=\"80\" rx=\"8\" fill=\"var(--accent1)\"/></svg>";

/// `ppt_add_svg`.
pub fn add_svg(args: &AddSvg, call: &DeckCall<'_>) -> ToolResult {
    match added(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn added(args: &AddSvg, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let host = host_at(call.deck, &args.slide, "slide")?;
    if !matches!(host.sheet, Sheet::Slide(_)) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "an SVG is made into shapes on a slide, not on a layout or master",
            WayOut::one(Value::from("ppt_add_shape")),
        )
        .at("slide"));
    }
    let tree = source(args, call)?;
    let images = Shown::of(tree.root(), call, field(args))?;
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let edit = SvgEdit {
        args,
        tree,
        images,
        pictures: call.pictures,
        language: &language,
        measuring: call.measuring(),
        markup: call.markup,
        readable: Asked::of(call),
    };
    let mut out = call.editor()?.run(&edit)?.out;
    let mut take = |key: &str| out.as_object_mut().and_then(|o| o.remove(key)).unwrap_or_default();
    let texts = |value: Value| -> Vec<String> {
        let texts = value.as_array().into_iter().flatten().filter_map(Value::as_str);
        texts.map(str::to_owned).collect()
    };
    let mut done = Done::new(format!(
        "{} on {}",
        take("tally").as_str().unwrap_or_default(),
        host.place()
    ));
    done.created = texts(take("created"));
    done.changed = texts(take("changed"));
    done.warnings = texts(take("warnings"));
    if let Value::Object(refs) = take("refs") {
        let address = |(name, a): (String, Value)| Some((name, a.as_str()?.to_owned()));
        done.offered = refs.into_iter().filter_map(address).collect();
    }
    done.data = out
        .as_object()
        .filter(|o| !o.is_empty())
        .map(|o| Value::Object(o.clone()).into());
    Ok(done)
}

/// The argument that gives the SVG.
fn field(args: &AddSvg) -> &'static str {
    if args.svg.is_some() {
        "svg"
    } else {
        "image"
    }
}

/// A refusal of the SVG, at the argument that gave it.
fn refused(args: &AddSvg, message: impl Into<String>) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(EXAMPLE))).at(field(args))
}

/// The SVG the call gives, read as untrusted data. Its namespaces are written in where the
/// markup leaves them out, as an SVG in a web page may.
fn source(args: &AddSvg, call: &DeckCall<'_>) -> Result<Tree, ToolError> {
    let data: Vec<u8> = match (&args.svg, &args.image) {
        (Some(svg), _) => svg.trim().as_bytes().to_vec(),
        (None, image) => {
            let retry = TryCall {
                tool: call.tool.to_owned(),
                arguments: call.arguments.clone(),
                fill: vec!["image".to_owned()],
            };
            let Some(blobs) = call.blobs else {
                let what = "ppt_add_svg image without the session's blobs";
                return Err(ToolError::not_supported(what, WayOut::call(retry)).at("image"));
            };
            image_blob(blobs, image.as_deref().unwrap_or_default(), &retry)?.to_vec()
        }
    };
    if data.len() > LIMIT {
        return Err(refused(
            args,
            format!(
                "the SVG is {} bytes; the limit is {LIMIT}: ppt_add_picture places a larger one",
                data.len()
            ),
        ));
    }
    if !looks_like_svg(&data) {
        return Err(refused(args, "not an SVG: give its markup, from <svg to </svg>"));
    }
    let mut text = String::from_utf8_lossy(&data).into_owned();
    let mut declared = String::new();
    if !text.contains(SVG_NS) {
        declared.push_str(&format!(" xmlns=\"{SVG_NS}\""));
    }
    if text.contains("xlink:") && !text.contains("xmlns:xlink") {
        declared.push_str(" xmlns:xlink=\"http://www.w3.org/1999/xlink\"");
    }
    if let (false, Some(at)) = (declared.is_empty(), text.find("<svg")) {
        text.insert_str(at + 4, &declared);
    }
    parse_svg(text.as_bytes()).map_err(|error| refused(args, error.0))
}

/// The edit: the drawing's shapes added over what the slide has.
struct SvgEdit<'a> {
    args: &'a AddSvg,
    tree: Tree,
    /// The images it names.
    images: Shown,
    /// What an SVG's fallback is drawn with.
    pictures: PictureInputs<'a>,
    /// The language new text takes.
    language: &'a str,
    measuring: Measuring<'a>,
    /// What the references in its text say.
    markup: &'a [InMarkup],
    /// How a look's text on a fill of the drawing's own is weighed.
    readable: Asked<'a>,
}

/// One thing of the drawing, as it is made.
#[derive(Debug, Clone)]
struct Node {
    id: u64,
    name: String,
    /// The SVG's ids it goes by.
    ids: Vec<String>,
    /// Its alternative text.
    alt: Alt,
    kind: Kind,
    /// The groups that placed it.
    place: Place,
}

#[derive(Debug, Clone)]
enum Kind {
    /// A shape, with the text in it.
    Shape(Box<Shape>, Option<Words>),
    Text(Words),
    /// A picture, and what it shows once that is stored.
    Picture(Box<Picture>, Option<Related>),
    Group(Vec<Node>),
}

impl DeckEdit for SvgEdit<'_> {
    /// It adds shapes over the slide's own, and reads what its text and colours come from.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let host = host_at(working.deck(), &self.args.slide, "slide")?;
        working.reads_design(&host.part);
        let theme = theme_part(working, &host.part)
            .map(|theme| working.tree(&theme))
            .transpose()?;
        let unnamed = theme.map(|theme| Unnamed::of(theme.root())).unwrap_or_default();
        let deck = working.deck().clone();
        let (width, height) = deck.size();
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        let points = |emu: i64| emu as f64 / super::EMU_PER_POINT;
        let slide = (points(width), points(height));
        let given = self.args.box_.as_ref();
        let area = given.map_or((0.0, 0.0, slide.0, slide.1), |b| (b.x, b.y, b.w, b.h));
        if area.2 <= 0.0 || area.3 <= 0.0 {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "box needs a width and a height",
                WayOut::one(json!({"x": 0, "y": 0, "w": slide.0, "h": slide.1})),
            )
            .at("box"));
        }
        let office = Arc::clone(working.office());
        let context = SheetContext::new(&deck, &office, &host.part)
            .ok()
            .flatten()
            .ok_or_else(|| ToolError::internal(format!("{} does not resolve", host.part), WHERE))?;
        let mut palette = Palette::new(&context, self.measuring.resolver(&deck), unnamed);
        let before = working.tree(&host.part)?;
        let values = Values::of(self.markup, field(self.args));
        let given = (&**self.tree.root(), field(self.args));
        let looks = Known::default();
        let placed = Placed::of(working, &host, given, self.markup, self.measuring)?;
        let Design {
            items,
            mut notes,
            moved,
            overflow,
        } = self.read(
            working,
            (&host, &before),
            area,
            (&mut palette, &values, &placed, &looks),
        )?;
        // (what is drawn is laid out beside them in their places)
        let (put, before) = match moved.as_slice() {
            [] => (Vec::new(), before),
            moved => (placed.put(working, &before, moved)?, working.tree(&host.part)?),
        };
        let trial = |working: &mut Working, nodes: &[Node]| self.laid(working, &host, &before, nodes);
        let mut ids = working.new_shape_ids(&host.key, &host.part, count(&items))?.into_iter();
        let mut names = Names::of(before.root());
        let mut nodes = palette.dressed(numbered(items, &mut ids, &mut names));
        // (before the texts are settled: what is on the slide while they are laid out is what stays)
        let place = (host.part.as_str(), field(self.args));
        self.images
            .stored(working, place, self.pictures, &mut nodes, &mut notes)?;
        let apart = self.args.text == Some(AddSvgText::Separate);
        let (nodes, stayed) = words::settled(working, nodes, slide, apart, &trial)?;
        self.put(working, &host, &before, (&nodes, true))?;
        let (mut untaken, filled) = looks.put(working, &host, &nodes)?;
        values.keep(working, &host.part, &nodes)?;
        untaken.extend(self.readable.unread(working, &filled)?);
        let (mut out, told) = said(
            (&self.args.doc, &host),
            &nodes,
            (notes, overflow, &put),
            &palette,
            &names,
            stayed,
            slide,
        );
        if let Some(warnings) = out.get_mut("warnings").and_then(Value::as_array_mut) {
            warnings.extend(placed.notes.iter().chain(&untaken).map(|note| json!(note)));
        }
        values.tell(&mut out);
        working.tells(told);
        Ok(out)
    }
}

impl SvgEdit<'_> {
    /// What the SVG draws in `area` of the slide as it is `before`.
    ///
    /// # Errors
    /// The SVG's refusal; that of a value or a shape it names; a text or a table that cannot be laid out.
    fn read(
        &self,
        working: &mut Working,
        (host, before): (&Host, &Tree),
        area: (f64, f64, f64, f64),
        (palette, values, placed, looks): (&mut Palette<'_>, &Values<'_>, &Placed<'_>, &Known),
    ) -> Result<Design, ToolError> {
        let trial = |working: &mut Working, nodes: &[Node]| self.laid(working, host, before, nodes);
        // (what is only measured is not told of)
        let mut plain = palette.clone();
        let (last, mut failed) = (last_id(before.root()), None);
        // (the texts are laid out with it, and the tables)
        let working = RefCell::new(working);
        let mut measure = |blocks: &[TextBlock]| {
            let mut working = working.borrow_mut();
            let sized = words::sized(&mut working, blocks, last, &mut |nodes| plain.dressed(nodes), &trial);
            sized.map_err(|e| failed = Some(e)).ok()
        };
        let known = |address: &str| self.images.known(address);
        let read = svg_design::read(
            self.tree.root(),
            area,
            Given {
                theme: &|spec| palette.look(spec),
                images: &known,
                values: &|text| values.put_in(text),
                objects: Objects {
                    known: &|code| placed.known(code),
                    tall: &|id, width| placed.tall(&mut working.borrow_mut(), before, id, width),
                },
                looks: &|name, element| looks.dress(&mut working.borrow_mut(), (name, element), field(self.args)),
            },
            &mut measure,
        );
        let read = read.map_err(|e| failed.take().unwrap_or_else(|| refused(self.args, e.0)));
        values.refused()?;
        placed.failed()?;
        looks.failed()?;
        read
    }

    /// `nodes` over what the slide had `before`; `worn`: what a look gives their texts left to it.
    fn put(
        &self,
        working: &mut Working,
        host: &Host,
        before: &Tree,
        (nodes, worn): (&[Node], bool),
    ) -> Result<(), ToolError> {
        let lost = || ToolError::internal(format!("{} has no shape tree", host.part), WHERE);
        let made = nodes.iter().map(|n| self.element(n, worn)).collect::<Result<_, _>>()?;
        let root = with_shapes_added(before.root(), made).ok_or_else(lost)?;
        working.put(&host.part, before.with_root(Arc::new(root)));
        Ok(())
    }

    /// `nodes` put on the slide and their text laid out there, by shape id.
    fn laid(
        &self,
        working: &mut Working,
        host: &Host,
        before: &Tree,
        nodes: &[Node],
    ) -> Result<HashMap<u64, Laid>, ToolError> {
        self.put(working, host, before, (nodes, false))?;
        let deck = working.deck_now()?;
        let root = working.tree(&host.part)?;
        let index = ShapeIndex::of_part(root.root());
        let ids: HashMap<&[usize], u64> = index
            .shapes()
            .iter()
            .filter_map(|s| Some((s.path.as_slice(), s.cnv_id.as_deref()?.parse().ok()?)))
            .collect();
        let entry = deck.slides().iter().find(|s| s.part == host.part);
        let laid = entry.and_then(|entry| {
            crate::checks::measured_slide(&deck, entry, self.measuring, |fitting, slide, _| {
                ooxml_slides_layout::fit::fit_slide_bodies(fitting, slide)
                    .iter()
                    .filter_map(|fit| Some((*ids.get(fit.path.as_slice())?, Laid::of(fit)?)))
                    .collect()
            })
        });
        laid.ok_or_else(|| ToolError::internal(format!("{} cannot be laid out", host.part), WHERE))
    }

    /// The element of `node`, with its alternative text: its `desc` and its `title`, or the one
    /// it has as the text PowerPoint shows.
    fn element(&self, node: &Node, worn: bool) -> Result<Element, ToolError> {
        let made = self.undescribed(node, worn)?;
        let alt = pictures::alt_of(node);
        let (title, text) = match (&alt.title, &alt.desc) {
            (Some(title), Some(desc)) => (Some(title), desc),
            (Some(one), None) | (None, Some(one)) => (None, one),
            (None, None) => return Ok(made),
        };
        let mut owned = Owned::open(&made);
        let named = owned
            .child(nv_tag(made.name().local()))
            .and_then(|nv| nv.child("cNvPr"));
        let named = named.ok_or_else(|| ToolError::internal(format!("{} has no name", node.name), WHERE))?;
        named.set_attr("descr", text);
        if let Some(title) = title {
            named.set_attr("title", title);
        }
        Ok(owned.close())
    }

    fn undescribed(&self, node: &Node, worn: bool) -> Result<Element, ToolError> {
        let look = worn.then(|| looks::under(node)).flatten();
        let lost = || ToolError::internal(format!("{} has no properties", node.name), WHERE);
        match &node.kind {
            Kind::Shape(shape, words) => {
                // (a trial shows the corner the look gives it after this)
                let shape = if worn {
                    Cow::Borrowed(&**shape)
                } else {
                    looks::cornered(shape)
                };
                let made = paint::element(node, &shape, self.language)?;
                match words {
                    Some(words) => words.inside(&made, look).ok_or_else(lost),
                    None => Ok(made),
                }
            }
            Kind::Text(words) => words.text_box(node, self.language, look).ok_or_else(lost),
            Kind::Picture(picture, related) => {
                let related = related.as_ref().ok_or_else(lost)?;
                Ok(pictures::element(node, picture, related))
            }
            Kind::Group(members) => {
                let [x, y, right, bottom] = members.iter().map(bounds).fold(NOWHERE, around);
                let (x, y, right, bottom) = (super::emu(x), super::emu(y), super::emu(right), super::emu(bottom));
                let members = members
                    .iter()
                    .map(|m| self.element(m, worn))
                    .collect::<Result<_, _>>()?;
                Ok(group(node.id, &node.name, (x, y, right - x, bottom - y), members))
            }
        }
    }
}

/// A box left, top, right, bottom.
type Box4 = [f64; 4];
/// The box around nothing.
const NOWHERE: Box4 = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

fn around(a: Box4, b: Box4) -> Box4 {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The box `node` takes on the slide, points.
fn bounds(node: &Node) -> Box4 {
    match &node.kind {
        Kind::Shape(shape, _) => shape.form.extent(),
        Kind::Text(words) => turned_box(words.frame(), words.block.degrees),
        Kind::Picture(picture, _) => picture.extent(),
        Kind::Group(members) => members.iter().map(bounds).fold(NOWHERE, around),
    }
}

fn extent(path: &Freeform) -> Box4 {
    let (x0, y0, x1, y1) = path.extent();
    [x0, y0, x1, y1]
}

/// How many ids `items` need.
fn count(items: &[Item]) -> usize {
    let members = |item: &Item| match &item.made {
        Made::Group(members) => count(members),
        _ => 0,
    };
    items.iter().map(|item| 1 + members(item)).sum()
}

/// The greatest id under `root`.
fn last_id(root: &Element) -> u64 {
    let own = (root.name().local() == "cNvPr").then(|| root.attribute(None, "id")?.parse().ok());
    root.child_elements()
        .map(|child| last_id(child))
        .fold(own.flatten().unwrap_or(0), u64::max)
}

/// The names on the slide, and which of the SVG's ids are given to more than one shape.
struct Names {
    taken: HashSet<String>,
    /// Each id that is the name of a shape there already, with the name it got.
    renamed: Vec<(String, String)>,
}

impl Names {
    fn of(root: &Element) -> Names {
        fn collect(element: &Element, taken: &mut HashSet<String>) {
            for child in element.child_elements() {
                if child.name().local() == "cNvPr" {
                    taken.extend(child.attribute(None, "name").map(str::to_owned));
                } else if child.name().local() != "txBody" {
                    collect(child, taken);
                }
            }
        }
        let mut taken = HashSet::new();
        collect(root, &mut taken);
        Names {
            taken,
            renamed: Vec::new(),
        }
    }

    /// The name of a shape with the id `id`: the id, with a number where another has it.
    fn give(&mut self, id: &str) -> String {
        let mut name = id.to_owned();
        let mut number = 2;
        while self.taken.contains(&name) {
            name = format!("{id} {number}");
            number += 1;
        }
        if name != id {
            self.renamed.push((id.to_owned(), name.clone()));
        }
        self.taken.insert(name.clone());
        name
    }
}

/// `items` with an id and a name each, a group before its members.
fn numbered(items: Vec<Item>, ids: &mut impl Iterator<Item = u64>, names: &mut Names) -> Vec<Node> {
    let mut out = Vec::new();
    for item in items {
        let Some(id) = ids.next() else { break };
        let base = match &item.made {
            Made::Shape(shape) => match &shape.form {
                Form::Preset { name, .. } => shape_name(name),
                Form::Path(_) => FREEFORM_NAME,
                Form::Line(..) => "Straight Connector",
            },
            Made::Text(_) => TEXT_BOX_NAME,
            Made::Picture(picture) if picture.vector => "Graphic",
            Made::Picture(_) => "Picture",
            Made::Group(_) => "Group",
        };
        let name = match item.ids.first() {
            Some(own) => names.give(own),
            None => default_name(base, id),
        };
        let kind = match item.made {
            Made::Shape(shape) => Kind::Shape(shape, None),
            Made::Text(block) => Kind::Text(Words::new(block)),
            Made::Picture(picture) => Kind::Picture(picture, None),
            Made::Group(members) => Kind::Group(numbered(members, ids, names)),
        };
        out.push(Node {
            id,
            name,
            ids: item.ids,
            alt: item.alt,
            kind,
            place: item.place,
        });
    }
    out
}

/// Every node of `nodes`, a group before its members.
fn every<'n>(nodes: &'n [Node], out: &mut Vec<&'n Node>) {
    for node in nodes {
        out.push(node);
        if let Kind::Group(members) = &node.kind {
            every(members, out);
        }
    }
}

/// The ref each of the SVG's ids is for the one shape it names; an id that has none is said in
/// `warnings`: one of two shapes would else be taken for the other.
fn referred(all: &[&Node], address: &dyn Fn(&Node) -> String, warnings: &mut Vec<String>) -> Map<String, Value> {
    let mut shapes: Vec<(String, String, Vec<String>)> = Vec::new();
    for node in all {
        for id in &node.ids {
            let folded = if is_ref_name(id) {
                Some(id.clone())
            } else {
                fold_ref(id)
            };
            let key = folded.unwrap_or_default();
            match shapes
                .iter_mut()
                .find(|(k, i, _)| (*k == key && !key.is_empty()) || i == id)
            {
                Some((.., addresses)) => addresses.push(address(node)),
                None => shapes.push((key, id.clone(), vec![address(node)])),
            }
        }
    }
    let (named, unnamed): (Vec<_>, Vec<_>) = shapes.into_iter().partition(|(k, _, a)| !k.is_empty() && a.len() == 1);
    let refs: Map<String, Value> = named
        .into_iter()
        .filter_map(|(key, _, addresses)| Some((key, Value::from(addresses.into_iter().next()?))))
        .collect();
    if !unnamed.is_empty() {
        let each = unnamed.iter().map(|(_, id, a)| format!("{id}: {}", a.join(", ")));
        warnings.push(format!(
            "no $ref for an id used twice, or not a-z, 0-9 and _; use the shapes' ids: {}",
            listed(each)
        ));
    }
    refs
}

/// How many of each kind `all` are, and how many shapes the slide had are `placed`, in words.
fn tallied(all: &[&Node], placed: usize) -> String {
    let mut counts = [0usize; 6];
    let mut inside = 0;
    for node in all {
        let place = match &node.kind {
            Kind::Shape(shape, words) => {
                inside += usize::from(words.is_some());
                match shape.form {
                    Form::Preset { .. } => 0,
                    Form::Path(_) => 1,
                    Form::Line(..) => 2,
                }
            }
            Kind::Text(_) => 3,
            Kind::Picture(..) => 4,
            Kind::Group(_) => 5,
        };
        if let Some(count) = counts.get_mut(place) {
            *count += 1;
        }
    }
    let kinds = [
        "shape(s)",
        "freeform(s)",
        "line(s)",
        "text box(es)",
        "picture(s)",
        "group(s)",
    ];
    let made: Vec<String> = kinds
        .iter()
        .zip(counts)
        .filter(|(_, n)| *n > 0)
        .map(|(what, n)| format!("{n} {what}"))
        .collect();
    let mut made = format!(
        "Made {}",
        if made.is_empty() {
            "nothing".to_owned()
        } else {
            made.join(", ")
        }
    );
    if inside > 0 {
        made.push_str(&format!(", {inside} text(s) in their shapes,"));
    }
    match placed {
        0 => made,
        _ if all.is_empty() => format!("Placed {placed} shape(s) it had"),
        _ => format!("{}, and placed {placed} shape(s) it had", made.trim_end_matches(',')),
    }
}

/// What the reply says of `nodes`, made on `host`, and the collisions that tells.
fn said(
    (doc, host): (&str, &Host),
    nodes: &[Node],
    (notes, overflow, put): (Vec<Note>, Vec<Overflow>, &[Put]),
    palette: &Palette<'_>,
    names: &Names,
    stayed: words::Stayed,
    slide: (f64, f64),
) -> (Value, Vec<Told>) {
    let mut all = Vec::new();
    every(nodes, &mut all);
    let made = tallied(&all, put.len());
    let address = |node: &Node| host.address(&node.id.to_string());
    let mut warnings = Vec::new();
    let refs = referred(&all, &address, &mut warnings);
    if !names.renamed.is_empty() {
        let each = names.renamed.iter().map(|(id, name)| format!("{id} is {name:?}"));
        let each = listed(each);
        warnings.push(format!("shapes on the slide have these names already: {each}"));
    }
    let whole = |b: Box4| b[0] <= 1.0 && b[1] <= 1.0 && b[2] >= slide.0 - 1.0 && b[3] >= slide.1 - 1.0;
    let back = all
        .iter()
        .find(|n| matches!(&n.kind, Kind::Shape(s, _) if s.fill.is_some()));
    if let Some(back) = back.filter(|n| whole(bounds(n))) {
        warnings.push(format!(
            "{} covers the whole slide, the template's design and placeholders too: leave it out, or delete it and \
             set the slide's background (ppt_set_shape)",
            address(back)
        ));
    }
    let apart: Map<String, Value> = stayed.into_iter().map(|(why, n)| (why.to_owned(), json!(n))).collect();
    let list = listing::Listing::of(&all, &refs, &address, slide, &overflow);
    let mut out = json!({
        "tally": made,
        "created": all.iter().map(|n| address(n)).collect::<Vec<_>>(),
        "changed": put.iter().map(|p| &p.id).collect::<Vec<_>>(),
        "warnings": warnings,
        "refs": refs,
        "not_made": noted(&notes, true),
        "approximated": noted(&notes, false),
        "text_apart": apart,
        "made": list.made(),
        "made_left_out": list.left_out(doc, &host.place()),
        "placed": Some(put.iter().map(|p| &p.row).collect::<Vec<_>>()).filter(|rows| !rows.is_empty()),
        "edges": list.edges(),
        "edges_left_out": list.edges_left_out(),
        "overflow": listing::overflowing(&overflow, &refs, put),
        "fonts": palette.fonts_said(),
        "theme_colours": Some(palette.themed).filter(|n| *n > 0),
    });
    // (what there is nothing to say of is left out)
    if let Some(object) = out.as_object_mut() {
        object.retain(|_, v| !v.is_null() && v.as_object().is_none_or(|o| !o.is_empty()));
    }
    (out, list.told(&overflow))
}

/// The first of `each`, and how many more there are.
fn listed(each: impl Iterator<Item = String>) -> String {
    let all: Vec<String> = each.collect();
    let mut out = all.iter().take(NAMED).cloned().collect::<Vec<_>>().join("; ");
    if all.len() > NAMED {
        out.push_str(&format!("; and {} more", all.len() - NAMED));
    }
    out
}

/// `notes` of what is missing (or not exact), each with the elements it holds for: the largest
/// first, then how many more.
fn noted(notes: &[Note], missing: bool) -> Map<String, Value> {
    let mut out: BTreeMap<&str, Vec<&Note>> = BTreeMap::new();
    for note in notes.iter().filter(|n| n.missing == missing) {
        out.entry(&note.what).or_default().push(note);
    }
    let said = |(what, mut of): (&str, Vec<&Note>)| {
        // (a stable sort: among equals the first in the SVG)
        of.sort_by(|a, b| b.size.total_cmp(&a.size));
        let named: Vec<&str> = of.iter().take(NOTED).map(|n| n.label.as_str()).collect();
        let mut text = named.join(", ");
        if of.len() > NOTED {
            text.push_str(&format!(" and {} more", of.len() - NOTED));
        }
        (what.to_owned(), json!(text))
    };
    out.into_iter().map(said).collect()
}
