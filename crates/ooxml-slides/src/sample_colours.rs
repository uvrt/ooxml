//! Owns: the record a slide made from a sample keeps of the sample's colours as they were when
//! it was made, or last followed it ([`Record`], the slide tag [`SAMPLE_TAG`], kept as
//! [`crate::provenance::tags`] keeps a slide's tags): which slide the sample is ([`Sample`]) and
//! per shape its fill, its outline's colour and its text's, per table cell its fill and its
//! text's ([`Look`]). `ppt_follow_sample` tells by it a colour the sample changed since from
//! one the copy gave a value of its own. Beside them the numbers each shape is drawn by
//! ([`crate::sample_boxes`]) and how its text is formatted ([`crate::sample_text`]).
//!
//! **A colour** is what the shape itself states, as one word: nothing (empty: the style's, the
//! group's or the table style's shows), `none`, `group`, an RGB colour in upper case, a theme
//! colour's name, or a digest of anything else, taken whole (a gradient, a picture's bytes, a
//! colour with modifiers). Colours are compared as written: `accent1` is not the RGB it has in
//! this theme, `ff0000` is `FF0000`. A text's is each colour its runs with text state, once, in
//! order (its end properties' where it has none).
//!
//! **The record** holds ids and colours only, never text or a value. It is ours, not content:
//! [`crate::touched`] passes over it ([`other_tags`]) and a redline copy drops it with every
//! `UVRT_` tag. At most [`KEPT`] are held (a copy of a copy has its original's too), in at most
//! [`LIMIT`] characters: past it the texts' formats go (the oldest's first), then the oldest,
//! then the numbers, then the slide keeps none. A
//! record that cannot be read is none; a shape it does not name, or whose id is not the one
//! recorded, has none. Each also names the slides its sample came from
//! ([`crate::sample_origins`]).
//!
//! **Whose it is**: PowerPoint takes the tag along wherever the slide goes (measured, 16.106),
//! also into a deck whose slide of the sample's id is another. So the record names the slide it
//! was written on, by both its ids (PowerPoint gives a slide it pastes or duplicates another
//! `p14:creationId`, and one without an id none: a copy made here always has one). It is read
//! on that slide, and on one PowerPoint duplicated from it: where the slide named is in the
//! deck with the same record. Anywhere else, and where it names no slide (as the first
//! records did not), it is none.
//!
//! Must not: decide what follows (the tool does).

use crate::ids::ShapeIndex;
use crate::provenance::tags::{slide_stored, slide_value, Stored, REL_TAGS};
use crate::reshape::shape_at;
use crate::sample_boxes::Placed;
use crate::sample_origins::named_elsewhere;
use crate::sample_text::{formats_of, Texts};
use crate::slide_list::{creation_id_of, with_creation_id_from};
use crate::touched::canonical;
use crate::{Deck, SlideEntry, SlidesError};
use ooxml_base::sha256::sha256;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::{Children, Element, Node};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The slide tag of the record. Upper case: PowerPoint upper-cases tag names.
pub const SAMPLE_TAG: &str = "UVRT_SAMPLE";
/// The most characters of a slide's record.
pub const LIMIT: usize = 32_768;
/// The most samples a slide's record holds, the newest first.
pub const KEPT: usize = 3;
/// The record's version.
const VERSION: u64 = 1;
/// The relationships' namespace.
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The elements that fill a shape, an outline, a cell or a run.
pub const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];

/// Which slide a sample is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// Its `p:sldId`.
    pub id: u32,
    /// Its `p14:creationId`, where it has one.
    pub creation: Option<String>,
    /// Whether it is in another deck than the copy.
    pub elsewhere: bool,
}

impl Sample {
    /// The slide `id`, its part's root `root`; `elsewhere`: in another deck than the copy.
    #[must_use]
    pub fn of(id: u32, root: &Element, elsewhere: bool) -> Sample {
        Sample {
            id,
            creation: creation_id_of(root),
            elsewhere,
        }
    }

    /// Whether `other` is this slide: its id in the same deck or not, and its creation id (one
    /// that only one of them has is another slide's).
    #[must_use]
    pub fn is(&self, other: &Sample) -> bool {
        self == other
    }
}

/// The colours a shape or a table's cell states (the module's words).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Colours {
    /// Its fill.
    pub fill: String,
    /// Its outline's colour (a cell's borders are not read).
    pub line: String,
    /// Its text's.
    pub text: Vec<String>,
}

/// What a shape states: a table, cell by cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Painted {
    /// Any shape but a table.
    Shape(Colours),
    /// A table's rows of cells.
    Table(Vec<Vec<Colours>>),
}

/// What an `r:` attribute points at, as compared: a part's bytes' digest, or the address of an
/// external target (the id itself where it dangles).
fn target(package: &Package, part: &str, id: &str) -> String {
    let related = package.relationships(part).ok();
    let Some(relationship) = related.as_ref().and_then(|r| r.get(id)) else {
        return id.to_owned();
    };
    let bytes = relationship
        .target_part
        .as_deref()
        .and_then(|p| package.read(p).ok().flatten());
    bytes.map_or_else(|| relationship.target.clone(), |b| digest(&b))
}

/// Twelve digits of the SHA-256 of `bytes`.
pub(crate) fn digest(bytes: &[u8]) -> String {
    sha256(bytes).iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// `element` with each relationship id in it read as what it points at.
pub(crate) fn resolved(element: &Element, at: (&Package, &str)) -> Element {
    let mut owned = Owned::open(element);
    for a in element.attributes().iter().filter(|a| a.name.namespace() == Some(R)) {
        owned.set_ns_attr(("r", R), a.name.local(), &target(at.0, at.1, &a.value));
    }
    let element = owned.close();
    let nodes = element.children().iter().map(|node| match node.as_element() {
        Some(inner) => Node::Element(Arc::new(resolved(inner, at))),
        None => node.clone(),
    });
    element.with_children(Children::from_vec(nodes.collect()))
}

/// The element that fills `holder` (`p:spPr`, `a:ln`, `a:tcPr`, `a:rPr`, ...).
#[must_use]
pub fn fill_in(holder: &Element) -> Option<&Element> {
    holder
        .child_elements()
        .map(|c| &**c)
        .find(|c| FILLS.contains(&local(c)))
}

/// The colour `holder` states, `at` the package and part it is in.
pub(crate) fn colour(holder: Option<&Element>, at: (&Package, &str)) -> String {
    let Some(fill) = holder.and_then(fill_in) else {
        return String::new();
    };
    match local(fill) {
        "noFill" => return "none".to_owned(),
        "grpFill" => return "group".to_owned(),
        "solidFill" => {
            let mut inner = fill.child_elements();
            if let (Some(only), None) = (inner.next(), inner.next()) {
                let value = attr(only, "val").filter(|v| v.bytes().all(|b| b.is_ascii_alphanumeric()));
                match (local(only), value, only.child_elements().next()) {
                    ("srgbClr", Some(rgb), None) => return rgb.to_uppercase(),
                    ("schemeClr", Some(name), None) if !name.is_empty() => return name.to_owned(),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    format!("~{}", digest(canonical(&resolved(fill, at)).as_bytes()))
}

/// The colours the text of `body` states.
fn text_colours(body: Option<&Element>, at: (&Package, &str)) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let paragraphs = || body.into_iter().flat_map(|b| children(b, "p"));
    let runs = paragraphs().flat_map(|p| p.child_elements()).map(|r| &**r);
    for run in runs.filter(|r| matches!(local(r), "r" | "fld") && !r.text_content().trim().is_empty()) {
        let colour = colour(child(run, "rPr"), at);
        if !out.contains(&colour) {
            out.push(colour);
        }
    }
    if out.is_empty() {
        out.push(colour(paragraphs().find_map(|p| child(p, "endParaRPr")), at));
    }
    out
}

/// The table in a graphic frame.
#[must_use]
pub fn table_in(shape: &Element) -> Option<&Element> {
    child(child(child(shape, "graphic")?, "graphicData")?, "tbl")
}

impl Colours {
    /// As kept: `fill/line/text.text`.
    fn to_json(&self) -> Value {
        Value::from(format!("{}/{}/{}", self.fill, self.line, self.text.join(".")))
    }

    /// The colours `value` keeps.
    fn parse(value: &Value) -> Option<Colours> {
        let mut parts = value.as_str()?.splitn(3, '/').map(str::to_owned);
        Some(Colours {
            fill: parts.next()?,
            line: parts.next()?,
            text: parts.next()?.split('.').map(str::to_owned).collect(),
        })
    }
}

impl Painted {
    /// As kept: a shape's [`Colours`], or a table's rows of them.
    fn to_json(&self) -> Value {
        match self {
            Painted::Shape(colours) => colours.to_json(),
            Painted::Table(rows) => rows
                .iter()
                .map(|row| row.iter().map(Colours::to_json).collect::<Value>())
                .collect(),
        }
    }

    /// What `value` keeps.
    fn parse(value: &Value) -> Option<Painted> {
        let Some(rows) = value.as_array() else {
            return Colours::parse(value).map(Painted::Shape);
        };
        let row = |row: &Value| row.as_array()?.iter().map(Colours::parse).collect();
        rows.iter().map(row).collect::<Option<_>>().map(Painted::Table)
    }

    /// What `shape` states, `part` of `package` the part it is in.
    #[must_use]
    pub fn of(shape: &Element, package: &Package, part: &str) -> Painted {
        let at = (package, part);
        if let Some(table) = table_in(shape) {
            let cell = |cell: &Element| Colours {
                fill: colour(child(cell, "tcPr"), at),
                line: String::new(),
                text: text_colours(child(cell, "txBody"), at),
            };
            let rows = children(table, "tr").map(|row| children(row, "tc").map(cell).collect());
            return Painted::Table(rows.collect());
        }
        let properties = child(shape, "spPr").or_else(|| child(shape, "grpSpPr"));
        Painted::Shape(Colours {
            fill: colour(properties, at),
            line: colour(properties.and_then(|p| child(p, "ln")), at),
            text: text_colours(child(shape, "txBody"), at),
        })
    }

    /// Whether it states any colour.
    fn states(&self) -> bool {
        let states = |c: &Colours| !(c.fill.is_empty() && c.line.is_empty() && c.text.iter().all(String::is_empty));
        match self {
            Painted::Shape(colours) => states(colours),
            Painted::Table(rows) => rows.iter().flatten().any(states),
        }
    }
}

/// What a slide's shapes state, by `cNvPr@id` (an id two shapes have left out).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    colours: BTreeMap<String, Painted>,
    /// The numbers they are drawn by; none of a record that left them out.
    boxes: BTreeMap<String, Placed>,
    /// How their text is formatted, those that have one; `None` of a record that left it out.
    texts: Option<BTreeMap<String, Texts>>,
}

impl Look {
    /// The look of the slide `part` of `package`, its root `root`.
    #[must_use]
    pub fn of(root: &Element, package: &Package, part: &str) -> Look {
        let mut found: BTreeMap<String, Option<(Painted, Placed, Option<Texts>)>> = BTreeMap::new();
        for shape in ShapeIndex::of_part(root).shapes() {
            let (Some(id), Some(element)) = (shape.cnv_id.as_deref(), shape_at(root, &shape.path)) else {
                continue;
            };
            let stated = (
                Painted::of(element, package, part),
                Placed::of(element),
                Texts::of(element, package, part),
            );
            found
                .entry(id.to_owned())
                .and_modify(|held| *held = None)
                .or_insert(Some(stated));
        }
        let mut look = Look::default();
        let mut texts = BTreeMap::new();
        for (id, stated) in found {
            if let Some((painted, placed, text)) = stated {
                texts.extend(text.map(|t| (id.clone(), t)));
                look.boxes.insert(id.clone(), placed);
                look.colours.insert(id, painted);
            }
        }
        look.texts = Some(texts);
        look
    }

    /// What the shape `id` states.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Painted> {
        self.colours.get(id)
    }

    /// The numbers the shape `id` is drawn by.
    #[must_use]
    pub fn placed(&self, id: &str) -> Option<&Placed> {
        self.boxes.get(id)
    }

    /// How the text of the shape `id` is formatted.
    #[must_use]
    pub fn text(&self, id: &str) -> Option<&Texts> {
        self.texts.as_ref()?.get(id)
    }
}

/// What a copy keeps of its sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The sample.
    pub sample: Sample,
    /// Its look when recorded, by the sample's own ids.
    look: Look,
    /// The copy's ids of the sample's shapes, where they differ.
    renamed: BTreeMap<String, String>,
    /// The slides the sample came from, the nearest first.
    from: Vec<Sample>,
    /// Whether its texts' formats are those of its sample as it is now, not as recorded.
    assumed: bool,
}

impl Record {
    /// The record of `sample` looking as `look`; `pairs`: its shapes the copy has, each the
    /// sample's id and the copy's (the others are left out).
    #[must_use]
    pub fn new<'p>(sample: Sample, look: &Look, pairs: impl IntoIterator<Item = &'p (String, String)>) -> Record {
        let mut record = Record {
            sample,
            look: Look::default(),
            renamed: BTreeMap::new(),
            from: Vec::new(),
            assumed: false,
        };
        let mut texts = look.texts.as_ref().map(|_| BTreeMap::new());
        for (theirs, mine) in pairs {
            let Some(painted) = look.get(theirs) else {
                continue;
            };
            record.look.colours.insert(theirs.clone(), painted.clone());
            if let Some(placed) = look.placed(theirs) {
                record.look.boxes.insert(theirs.clone(), placed.clone());
            }
            if let (Some(texts), Some(text)) = (&mut texts, look.text(theirs)) {
                texts.insert(theirs.clone(), text.clone());
            }
            if theirs != mine {
                record.renamed.insert(theirs.clone(), mine.clone());
            }
        }
        record.look.texts = texts;
        record
    }

    /// It, naming `from` as the slides its sample came from.
    #[must_use]
    pub fn with_from(self, from: Vec<Sample>) -> Record {
        Record { from, ..self }
    }

    /// The sample, and the slides it came from.
    pub fn lineage(&self) -> impl Iterator<Item = &Sample> {
        std::iter::once(&self.sample).chain(&self.from)
    }

    /// The copy's ids of the sample's shapes, where they differ.
    #[must_use]
    pub fn renamed(&self) -> &BTreeMap<String, String> {
        &self.renamed
    }

    /// It with the sample's shapes by the ids another version of the sample has them under:
    /// `ids`, from the sample's to that version's, where they differ.
    #[must_use]
    pub fn under(&self, ids: &BTreeMap<String, String>) -> Record {
        let taken: BTreeSet<&String> = ids.values().collect();
        let mut out = Record {
            sample: self.sample.clone(),
            look: Look::default(),
            renamed: BTreeMap::new(),
            from: self.from.clone(),
            assumed: self.assumed,
        };
        out.look.texts = self.look.texts.as_ref().map(|_| BTreeMap::new());
        for (id, painted) in &self.look.colours {
            let new = match ids.get(id) {
                Some(new) => new,
                None if taken.contains(id) => continue,
                None => id,
            };
            out.look.colours.insert(new.clone(), painted.clone());
            if let Some(placed) = self.look.boxes.get(id) {
                out.look.boxes.insert(new.clone(), placed.clone());
            }
            if let (Some(texts), Some(text)) = (&mut out.look.texts, self.look.text(id)) {
                texts.insert(new.clone(), text.clone());
            }
            let mine = self.copy_id(id);
            if new != mine {
                out.renamed.insert(new.clone(), mine.to_owned());
            }
        }
        out
    }

    /// What the sample's shape `theirs` stated, where the copy's shape `mine` was made from it.
    #[must_use]
    pub fn base(&self, theirs: &str, mine: &str) -> Option<&Painted> {
        self.look.get(theirs).filter(|_| self.copy_id(theirs) == mine)
    }

    /// The numbers the sample's shape `theirs` was drawn by, as [`Record::base`].
    #[must_use]
    pub fn placed(&self, theirs: &str, mine: &str) -> Option<&Placed> {
        self.look.placed(theirs).filter(|_| self.copy_id(theirs) == mine)
    }

    /// How the text of the sample's shape `theirs` was formatted, as [`Record::base`].
    #[must_use]
    pub fn text(&self, theirs: &str, mine: &str) -> Option<&Texts> {
        self.look.text(theirs).filter(|_| self.copy_id(theirs) == mine)
    }

    /// Whether it says how the sample's texts were formatted (one of an earlier release, or
    /// over its limit, does not).
    #[must_use]
    pub fn has_texts(&self) -> bool {
        self.look.texts.is_some()
    }

    /// Whether its texts' formats are only its sample's as it is now ([`Record::assuming`]).
    #[must_use]
    pub fn is_assumed(&self) -> bool {
        self.assumed
    }

    /// It, its sample's texts formatted as `now`, the sample's look now: nothing recorded them.
    /// It as it is where a colour or a number of the sample is not as recorded any more: then
    /// a text's format may not be either.
    #[must_use]
    pub fn assuming(mut self, now: &Look) -> Record {
        let same = |(id, was): (&String, &Painted)| {
            now.get(id) == Some(was) && self.look.boxes.get(id).is_none_or(|b| now.placed(id) == Some(b))
        };
        if self.look.colours.iter().all(same) {
            let ids = self.look.colours.keys();
            let texts = ids.filter_map(|id| Some((id.clone(), now.text(id)?.clone())));
            self.look.texts = Some(texts.collect());
            self.assumed = true;
        }
        self
    }

    /// The shapes recorded: the sample's id, the copy's, and what the sample's stated.
    pub fn shapes(&self) -> impl Iterator<Item = (&str, &str, &Painted)> {
        let shapes = self.look.colours.iter();
        shapes.map(|(id, p)| (id.as_str(), self.copy_id(id), p))
    }

    /// The copy's id of the sample's shape `theirs`.
    fn copy_id<'a>(&'a self, theirs: &'a str) -> &'a str {
        self.renamed.get(theirs).map_or(theirs, String::as_str)
    }

    /// As kept: the sample, `shapes` and their `boxes` (those that state any) by its ids, and
    /// the copy's `ids` of them where they differ. A reader that knows no `boxes` passes over
    /// them.
    fn to_json(&self) -> Value {
        let shapes = self.look.colours.iter();
        let shapes: Map<String, Value> = shapes.map(|(id, p)| (id.clone(), p.to_json())).collect();
        let mut out = Map::new();
        out.insert("id".into(), json!(self.sample.id));
        if let Some(creation) = &self.sample.creation {
            out.insert("creation".into(), json!(creation));
        }
        if self.sample.elsewhere {
            out.insert("elsewhere".into(), json!(true));
        }
        out.insert("shapes".into(), Value::Object(shapes));
        if !self.look.boxes.is_empty() {
            let boxes = self.look.boxes.iter();
            let boxes: Map<String, Value> = boxes.map(|(id, p)| (id.clone(), Value::from(p.kept()))).collect();
            out.insert("boxes".into(), Value::Object(boxes));
        }
        if let Some(texts) = &self.look.texts {
            let mut formats = Vec::new();
            let of: Map<String, Value> = texts.iter().map(|(id, t)| (id.clone(), t.kept(&mut formats))).collect();
            out.insert("text".into(), json!({"formats": formats, "of": of}));
        }
        if !self.renamed.is_empty() {
            out.insert("ids".into(), json!(self.renamed));
        }
        if !self.from.is_empty() {
            out.insert("from".into(), self.from.iter().map(Sample::kept).collect());
        }
        Value::Object(out)
    }

    /// The record `value` keeps; `None` where it is not one.
    fn parse(value: &Value) -> Option<Record> {
        let texts = value.get("text").and_then(|text| {
            let formats = formats_of(text.get("formats")?)?;
            let of = text.get("of")?.as_object()?.iter();
            of.map(|(id, t)| Some((id.clone(), Texts::parse(t, &formats)?)))
                .collect()
        });
        let shapes = value.get("shapes")?.as_object()?.iter();
        let ids = value.get("ids").and_then(Value::as_object);
        let boxes = value.get("boxes").and_then(Value::as_object);
        let from = value.get("from").and_then(Value::as_array);
        Some(Record {
            sample: Sample {
                id: u32::try_from(value.get("id")?.as_u64()?).ok()?,
                creation: value.get("creation").and_then(Value::as_str).map(str::to_owned),
                elsewhere: value.get("elsewhere").and_then(Value::as_bool).unwrap_or(false),
            },
            look: Look {
                colours: shapes
                    .map(|(id, p)| Some((id.clone(), Painted::parse(p)?)))
                    .collect::<Option<_>>()?,
                boxes: boxes
                    .into_iter()
                    .flatten()
                    .map(|(id, p)| Some((id.clone(), Placed::parse(p.as_str()?)?)))
                    .collect::<Option<_>>()?,
                texts,
            },
            renamed: ids
                .into_iter()
                .flatten()
                .map(|(a, b)| Some((a.clone(), b.as_str()?.to_owned())))
                .collect::<Option<_>>()?,
            from: from.into_iter().flatten().filter_map(Sample::parse).collect(),
            assumed: false,
        })
    }
}

/// What the slide `part` keeps under the tag, where it can be read.
fn stored(package: &Package, part: &str) -> Option<Value> {
    let text = slide_value(package, part, SAMPLE_TAG).ok().flatten()?;
    let value = serde_json::from_str::<Value>(&text).ok()?;
    (value.get("v").and_then(Value::as_u64) == Some(VERSION)).then_some(value)
}

/// The slide `id` of part `part` as a record names it: its id, and its creation id.
fn named(package: &Package, id: u32, part: &str) -> Value {
    let tree = package.tree(part).ok().flatten();
    json!([id, tree.and_then(|t| creation_id_of(t.root()))])
}

/// The records the slide `entry` of `deck` keeps, the newest first; none where it keeps none
/// that can be read, or another slide's (the module's rule). With the part of the slide it was
/// duplicated from, where that told.
#[must_use]
pub fn records<'d>(deck: &'d Deck, entry: &SlideEntry) -> (Vec<Record>, Option<&'d str>) {
    let package = deck.package();
    let none = (Vec::new(), None);
    let Some(value) = stored(package, &entry.part) else {
        return none;
    };
    let on = value.get("on").cloned().unwrap_or_default();
    let mut told = None;
    if on != named(package, entry.id, &entry.part) {
        let id = on.get(0).and_then(Value::as_u64).and_then(|id| u32::try_from(id).ok());
        let Some(first) = id.filter(|id| *id != entry.id).and_then(|id| deck.slide(id)) else {
            return none;
        };
        if on != named(package, first.id, &first.part) || stored(package, &first.part).as_ref() != Some(&value) {
            return none;
        }
        told = Some(first.part.as_str());
    }
    let of = value.get("of").and_then(Value::as_array);
    (of.into_iter().flatten().filter_map(Record::parse).collect(), told)
}

/// `package` with `record` kept on the slide `id` (its part `part`) in place of the one it had
/// of that sample, `others` after it, within [`KEPT`] and [`LIMIT`].
///
/// # Errors
/// As [`slide_stored`].
pub fn recorded(
    package: &Package,
    (id, part): (u32, &str),
    record: &Record,
    others: &[Record],
) -> Result<Stored, SlidesError> {
    let others = others.iter().filter(|o| !o.sample.is(&record.sample));
    let mut of: Vec<Value> = std::iter::once(record)
        .chain(others)
        .take(KEPT)
        .map(Record::to_json)
        .collect();
    let on = named(package, id, part);
    let mut value = None;
    while !of.is_empty() {
        let text = json!({"v": VERSION, "on": on, "of": of}).to_string();
        if text.len() <= LIMIT {
            value = Some(text);
            break;
        }
        let mut each = of.iter_mut().rev().filter_map(Value::as_object_mut);
        let text = each.find_map(|r| r.remove("text"));
        let last = match of.as_mut_slice() {
            _ if text.is_some() => text,
            [only] => only.as_object_mut().and_then(|r| r.remove("boxes")),
            _ => None,
        };
        if last.is_none() {
            of.pop();
        }
    }
    slide_stored(package, part, SAMPLE_TAG, value.as_deref())
}

/// `package` with the slide `id` (its part `copy`), just made whole from the slide `sample` and
/// still looking as it does, keeping its record and `others`, those the sample itself has
/// ([`records`]), and the slides `from` it came from
/// ([`origins`](crate::sample_origins::origins)); a `p14:creationId` given where it has none, as PowerPoint gives a slide it
/// duplicates. `None` where nothing tells it from any slide of its layout (placeholders only,
/// no colour, box or text format stated). A shape of its own that states no colour is recorded as
/// stating none: else a colour a copy then gives it would read as one nothing records.
///
/// # Errors
/// A part that is not XML; as [`slide_stored`].
pub fn copied(
    package: &Package,
    (id, copy): (u32, &str),
    sample: Sample,
    (mut others, mut from): (Vec<Record>, Vec<Sample>),
) -> Result<Option<Stored>, SlidesError> {
    let tree = package
        .tree(copy)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{copy} is not XML")))?;
    let look = Look::of(tree.root(), package, copy);
    let index = ShapeIndex::of_part(tree.root());
    let placeholder = |path: &[usize]| {
        shape_at(tree.root(), path)
            .and_then(|s| s.child_elements().find_map(|c| child(c, "nvPr")))
            .is_some_and(|nv| child(nv, "ph").is_some())
    };
    let states = look.colours.values().any(Painted::states)
        || !look.boxes.values().all(Placed::is_empty)
        || look.texts.iter().flatten().any(|(_, t)| t.states());
    if !states && index.shapes().iter().all(|s| placeholder(&s.path)) {
        return Ok(None);
    }
    let pairs: Vec<(String, String)> = look.colours.keys().map(|id| (id.clone(), id.clone())).collect();
    // (of its sample, here where they named one here)
    if sample.elsewhere {
        for other in &mut others {
            other.sample.elsewhere = true;
            other.from = named_elsewhere(std::mem::take(&mut other.from));
        }
        from = named_elsewhere(from);
    }
    let known = creation_id_of(tree.root()).is_some();
    let package = match known {
        true => package.clone(),
        false => with_creation_id_from(package, copy, format!("{copy}:{id}").as_bytes(), true)?,
    };
    let mut stored = recorded(
        &package,
        (id, copy),
        &Record::new(sample, &look, &pairs).with_from(from),
        &others,
    )?;
    stored.package.get_or_insert(package);
    Ok(Some(stored))
}

/// The slide `part`'s own tags but the record, each a name and its value: what another tool
/// keeps on the slide.
#[must_use]
pub fn other_tags(package: &Package, part: &str) -> Vec<(String, String)> {
    let slide = package.tree(part).ok().flatten();
    let id = slide.as_ref().and_then(|t| {
        let tags = child(child(child(t.root(), "cSld")?, "custDataLst")?, "tags")?;
        tags.attribute(Some(R), "id").map(str::to_owned)
    });
    let held = package.relationships(part).ok().and_then(|related| {
        let relationship = related.get(&id?)?.clone();
        (relationship.rel_type == REL_TAGS).then_some(relationship.target_part)?
    });
    let list = held.and_then(|tags| package.tree(&tags).ok().flatten());
    list.iter()
        .flat_map(|t| children(t.root(), "tag"))
        .map(|tag| ["name", "val"].map(|a| attr(tag, a).unwrap_or_default().to_owned()))
        .map(|[name, value]| (name.to_uppercase(), value))
        .filter(|(name, _)| name != SAMPLE_TAG)
        .collect()
}

#[cfg(test)]
mod tests;
