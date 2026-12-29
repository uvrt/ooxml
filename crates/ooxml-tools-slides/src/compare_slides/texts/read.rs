//! Owns: what the slides of a run say, place by place ([`slide_texts`]): the paragraphs of each shape, a
//! group's members too, a table's cells, a diagram's nodes, a chart's titles, series, categories and
//! values, the alternative texts and the speaker notes. A place is the same on every slide of the
//! run: that of a top-level shape by `ooxml_slides::matching`, that of a group's member by its id,
//! which a copy keeps.
//!
//! Left out: footer, date and number placeholders, and paragraphs that are fields only.
//!
//! Must not: say what is old ([`super::old`] does) or change the deck.

use crate::charts::frame_chart_part;
use crate::like_shapes::each_top_shape;
use crate::read::outline::{fields_only, node_texts, non_visual, notes_text, visible_cells};
use crate::read::sheet::{Shape, Sheet};
use crate::text::HEADER_FOOTER;
use ooxml_base::pystr::py_flat;
use ooxml_chart::data::{chart_data, Point};
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_fonts::OfficeTables;
use ooxml_slides::matching::{match_shapes, SlideShape};
use ooxml_slides::table::table_of;
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_tools::fold::loose;
use ooxml_tools::ToolError;
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::Element;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const WHERE: &str = "tools-slides:compare_slides:texts";
/// What of a chart says something, as an entry names it.
const CHART: [&str; 6] = [
    "title",
    "axis_title:category",
    "axis_title:value",
    "series",
    "categories",
    "values",
];

/// A slide to read, its deck and what its addresses are written after (`d2/` for another deck's).
#[derive(Clone, Copy)]
pub(super) struct Slide<'d> {
    pub deck: &'d Deck,
    pub entry: &'d SlideEntry,
    pub prefix: &'d str,
}

/// Where a text stands on every slide of a run: the group of corresponding top-level shapes, and the
/// id of the member it is in, 0 for the shape itself.
pub(super) type Place = (usize, u64);
/// Where the notes stand: after every shape.
const NOTES: Place = (usize::MAX, 0);

/// Which text of its place one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    /// A paragraph, by its number: another slide may have it at another one.
    Paragraph(usize),
    /// A table's cell: its row and column.
    Cell(usize, usize),
    /// A diagram's node.
    Node(usize),
    /// One of [`CHART`].
    Chart(usize),
    /// The alternative text.
    AltText,
}

impl Part {
    /// What an entry calls it, where its address does not say.
    pub(super) fn name(self) -> Option<&'static str> {
        match self {
            Part::Chart(n) => CHART.get(n).copied(),
            Part::AltText => Some("alt_text"),
            _ => None,
        }
    }
}

/// A text, as it is written and as it is compared.
#[derive(Debug, Clone)]
pub(super) struct Text {
    pub text: String,
    /// Its spaces and capitals aside.
    pub key: String,
}

impl Text {
    pub(super) fn new(text: String) -> Text {
        let flat = py_flat(&text);
        let key = loose(&flat).unwrap_or(flat);
        Text { text, key }
    }

    /// Whether it has a letter or a digit.
    fn says(&self) -> bool {
        self.key.chars().any(char::is_alphanumeric)
    }
}

/// What one shape says, or a slide's notes; no text where it could say something.
#[derive(Debug, Clone, Default)]
pub(super) struct Holder {
    /// `259.10`, `259/notes`.
    pub address: String,
    pub texts: BTreeMap<Part, Text>,
}

impl Holder {
    /// Which of its texts is the same as `text`, the text `part` of its place on another slide.
    fn alike(&self, part: Part, text: &Text) -> Option<Part> {
        let is_same = |own: &Text| own.key == text.key;
        if let Part::Paragraph(_) = part {
            let mut paragraphs = self.texts.iter().filter(|(p, _)| matches!(p, Part::Paragraph(_)));
            return paragraphs.find(|(_, own)| is_same(own)).map(|(p, _)| *p);
        }
        self.texts.get(&part).filter(|own| is_same(own)).map(|_| part)
    }

    /// Its texts that say anything.
    pub(super) fn said(&self) -> impl Iterator<Item = (Part, &Text)> {
        self.texts
            .iter()
            .filter(|(_, text)| text.says())
            .map(|(part, text)| (*part, text))
    }

    /// Where its text `part` is: `259.3`, `259.3/p2` beside other paragraphs, `259.10/cell1,2`.
    pub(super) fn address_of(&self, part: Part) -> String {
        let at = &self.address;
        let paragraphs = self.texts.keys().filter(|p| matches!(p, Part::Paragraph(_))).count();
        match part {
            Part::Paragraph(n) if paragraphs > 1 => format!("{at}/p{n}"),
            Part::Cell(row, column) => format!("{at}/cell{row},{column}"),
            Part::Node(n) => format!("{at}/node{n}"),
            _ => at.clone(),
        }
    }
}

/// What a slide says.
#[derive(Debug, Clone, Default)]
pub(super) struct SlideTexts {
    /// `s:259`, `d2/s:300`.
    pub address: String,
    pub places: BTreeMap<Place, Holder>,
}

impl SlideTexts {
    /// Which of its texts at `place` is the same as `text`, the text `part` there of another slide.
    pub(super) fn alike(&self, place: Place, part: Part, text: &Text) -> Option<Part> {
        self.places.get(&place)?.alike(part, text)
    }

    /// Whether it says something else there, or nothing where it could. A shape, a row or a node it
    /// has not is no change.
    pub(super) fn is_changed(&self, place: Place, part: Part, text: &Text) -> bool {
        let Some(holder) = self.places.get(&place) else {
            return false;
        };
        let may_lack = matches!(part, Part::Cell(..) | Part::Node(_)) && !holder.texts.contains_key(&part);
        !may_lack && holder.alike(part, text).is_none()
    }

    /// Whether it says all that `other` says, each text in its place, and nothing else.
    pub(super) fn says_what(&self, other: &SlideTexts) -> bool {
        let own = self.all();
        !own.is_empty() && own == other.all()
    }

    fn all(&self) -> Vec<(Place, Part, &str)> {
        let mut out = Vec::new();
        for (place, holder) in &self.places {
            out.extend(holder.said().map(|(part, text)| (*place, part, text.key.as_str())));
        }
        out
    }
}

/// What each of `slides` says; the places are numbered as the first slide has them, back to front.
///
/// # Errors
/// An internal error for a slide its deck cannot read.
pub(super) fn slide_texts(slides: &[Slide<'_>], office: &Arc<OfficeTables>) -> Result<Vec<SlideTexts>, ToolError> {
    let mut tops: Vec<(Vec<SlideShape>, Vec<Vec<usize>>)> = Vec::new();
    for slide in slides {
        let found = each_top_shape(slide.deck, office, &slide.entry.part, |shape, read, _| {
            (read, shape.path.clone())
        })?;
        tops.push(found.into_iter().unzip());
    }
    let shapes: Vec<(usize, &[SlideShape])> = tops.iter().enumerate().map(|(n, t)| (n, t.0.as_slice())).collect();
    let groups = match_shapes(&shapes);
    let mut out = Vec::new();
    for (n, (slide, (_, paths))) in slides.iter().zip(&tops).enumerate() {
        // the group each of its top-level shapes is in, by the shape's path
        let group_of: HashMap<&[usize], usize> = groups
            .iter()
            .enumerate()
            .filter_map(|(number, group)| Some((paths.get(group.on(&n)?)?.as_slice(), number)))
            .collect();
        out.push(texts_of_slide(slide, &group_of)?);
    }
    Ok(out)
}

fn texts_of_slide(slide: &Slide<'_>, group_of: &HashMap<&[usize], usize>) -> Result<SlideTexts, ToolError> {
    let internal = |e: SlidesError| ToolError::internal(e.to_string(), WHERE);
    let own = format!("{}{}", slide.prefix, slide.entry.id);
    let mut places = BTreeMap::new();
    let sheet = Sheet::of(slide.deck, &slide.entry.part).map_err(internal)?;
    let is_footer = |shape: &Shape<'_>| shape.placeholder_type().is_some_and(|t| HEADER_FOOTER.contains(&t));
    for shape in sheet.shapes().iter().filter(|shape| !is_footer(shape)) {
        let Some((top, inner)) = shape.path.split_at_checked(1) else {
            continue;
        };
        let Some(&group) = group_of.get(top) else {
            continue;
        };
        let id = non_visual(shape.element).and_then(|e| attr(e, "id"));
        let id = id.filter(|_| !inner.is_empty()).and_then(|id| id.parse().ok());
        places.entry((group, id.unwrap_or(0))).or_insert_with(|| Holder {
            address: format!("{own}.{}", shape.local.as_deref().unwrap_or_default()),
            texts: texts_of(slide, shape),
        });
    }
    let notes = notes_text(slide.deck, slide.entry).map_err(internal)?;
    let lines = notes.split('\n').enumerate();
    let lines = lines.map(|(n, line)| (Part::Paragraph(n), line.to_owned()));
    let notes = Holder {
        address: format!("{own}/notes"),
        texts: kept(lines),
    };
    places.insert(NOTES, notes);
    Ok(SlideTexts {
        address: format!("{}s:{}", slide.prefix, slide.entry.id),
        places,
    })
}

/// `found` as texts, the empty ones left out but for a cell's and a node's: emptied, they are there.
fn kept(found: impl IntoIterator<Item = (Part, String)>) -> BTreeMap<Part, Text> {
    let found = found
        .into_iter()
        .filter(|(part, text)| matches!(part, Part::Cell(..) | Part::Node(_)) || !text.trim().is_empty());
    found.map(|(part, text)| (part, Text::new(text))).collect()
}

/// What `shape` of `slide` says.
fn texts_of(slide: &Slide<'_>, shape: &Shape<'_>) -> BTreeMap<Part, Text> {
    let (deck, part, element) = (slide.deck, slide.entry.part.as_str(), shape.element);
    let mut found: Vec<(Part, String)> = Vec::new();
    if let Some(body) = child(element, "txBody") {
        let paragraphs = children(body, "p").enumerate().filter(|(_, p)| !fields_only(p));
        found.extend(paragraphs.map(|(n, p)| (Part::Paragraph(n), paragraph_text(p))));
    }
    if let Some(table) = table_of(element) {
        let cells = visible_cells(table).into_iter();
        found.extend(cells.map(|(row, column, text)| (Part::Cell(row, column), text)));
    }
    let nodes = node_texts(deck, part, element).into_iter().enumerate();
    found.extend(nodes.map(|(n, text)| (Part::Node(n), text)));
    found.extend(chart_texts(deck, part, element));
    let alternative = non_visual(element).and_then(|e| attr(e, "descr"));
    found.extend(alternative.map(|text| (Part::AltText, text.to_owned())));
    kept(found)
}

/// What the chart `frame` of `part` shows says; nothing for any other shape.
fn chart_texts(deck: &Deck, part: &str, frame: &Element) -> Vec<(Part, String)> {
    let chart = frame_chart_part(deck.package(), part, frame);
    let tree = chart.and_then(|chart| deck.package().tree(&chart).ok().flatten());
    let Some(data) = tree.and_then(|tree| chart_data(tree.root()).ok()) else {
        return Vec::new();
    };
    let text = |point: Option<&Point>| point.map(Point::text).unwrap_or_default();
    let line = |points: &mut dyn Iterator<Item = String>| points.collect::<Vec<_>>().join(", ");
    let axis = |name: &str| {
        let title = data.axis_titles.iter().find(|(axis, _)| *axis == name);
        text(title.and_then(|(_, title)| title.as_ref()))
    };
    let categories = match &data.category_dates {
        Some(dates) => line(&mut dates.iter().map(|d| d.clone().unwrap_or_default())),
        None => line(&mut data.categories.iter().map(|c| text(c.as_ref()))),
    };
    let values = data.series.iter().flat_map(|s| &s.values);
    let said = [
        text(data.title.as_ref()),
        axis("category"),
        axis("value"),
        line(&mut data.series.iter().map(|s| text(s.name.as_ref()))),
        categories,
        line(&mut values.map(|v| text(v.as_ref()))),
    ];
    let said = said.into_iter().enumerate();
    said.map(|(n, text)| (Part::Chart(n), text)).collect()
}
