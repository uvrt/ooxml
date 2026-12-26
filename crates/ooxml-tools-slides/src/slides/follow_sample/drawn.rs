//! Owns: what a text of the sample that states nothing of its own is drawn with ([`Drawn`]):
//! the size, weight, slant, line and face its paragraph inherits, as a run would state them.
//! Read from the slide with its runs' properties taken out, resolved once, and only when asked.
//!
//! Must not: decide what follows.

use ooxml_drawingml::drawable::RunProperties;
use ooxml_drawingml::text::Capitals;
use ooxml_fonts::OfficeTables;
use ooxml_slides::sample_text::TEXT_ITEMS;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{resolve_slide, Element as Shown, Kind};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_xml::view::local;
use ooxml_xml::{Children, Element, Node};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A shape's id, and a cell's row and column.
type At = (String, Option<(usize, usize)>);

pub(super) struct Drawn<'d> {
    deck: &'d Deck,
    entry: SlideEntry,
    office: Arc<OfficeTables>,
    /// Per text, its paragraphs'.
    found: OnceCell<BTreeMap<At, Vec<Option<RunProperties>>>>,
}

/// `element` with nothing stated by its runs.
fn bare(element: &Element) -> Element {
    let is_text = TEXT_ITEMS.contains(&local(element));
    let nodes = element.children().iter();
    let nodes = nodes.filter(|n| !is_text || n.as_element().is_none_or(|e| local(e) != "rPr"));
    let nodes = nodes.map(|node| match node.as_element() {
        Some(inner) => Node::Element(Arc::new(bare(inner))),
        None => node.clone(),
    });
    element.with_children(Children::from_vec(nodes.collect()))
}

fn each_text(shown: &[Shown], out: &mut BTreeMap<At, Vec<Option<RunProperties>>>) {
    let runs = |body: &ResolvedBody| -> Vec<Option<RunProperties>> {
        let each = body.paragraphs.iter();
        each.map(|p| p.runs.first().map(|r| r.properties.clone())).collect()
    };
    for element in shown {
        let Some(id) = &element.info.id else { continue };
        match &element.kind {
            Kind::Shape(look) => {
                out.extend(look.text.as_ref().map(|t| ((id.clone(), None), runs(t))));
            }
            Kind::Table(look) => {
                for (r, row) in look.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        out.extend(cell.text.as_ref().map(|t| ((id.clone(), Some((r, c))), runs(t))));
                    }
                }
            }
            Kind::Group { children, .. } => each_text(children, out),
            _ => {}
        }
    }
}

impl<'d> Drawn<'d> {
    pub(super) fn new(deck: &'d Deck, entry: &SlideEntry, office: &Arc<OfficeTables>) -> Drawn<'d> {
        Drawn {
            deck,
            entry: entry.clone(),
            office: Arc::clone(office),
            found: OnceCell::new(),
        }
    }

    fn read(&self) -> Option<BTreeMap<At, Vec<Option<RunProperties>>>> {
        let package = self.deck.package();
        let tree = package.tree(&self.entry.part).ok().flatten()?;
        let tree = tree.with_root(Arc::new(bare(tree.root())));
        let deck = Deck::read_from(package.with_tree(&self.entry.part, tree).ok()?, self.deck).ok()?;
        let slide = resolve_slide(&deck, &self.office, &self.entry).ok().flatten()?;
        let mut out = BTreeMap::new();
        // (the slide's own: a layout's or master's shape may have the same id)
        let own = |e: &Shown| e.layer == ooxml_slides_layout::resolve::Layer::Slide;
        let shown: Vec<Shown> = slide.elements.into_iter().filter(own).collect();
        each_text(&shown, &mut out);
        Some(out)
    }

    /// What the text at `at` is drawn with in its `paragraph`, of the property `name`; empty
    /// where nothing tells.
    pub(super) fn get(&self, at: &At, paragraph: usize, name: &str) -> String {
        if !matches!(name, "sz" | "b" | "i" | "u" | "strike" | "cap" | "latin") {
            return String::new();
        }
        let found = self.found.get_or_init(|| self.read().unwrap_or_default());
        let Some(Some(run)) = found.get(at).and_then(|p| p.get(paragraph)) else {
            return String::new();
        };
        let on = |on: bool, yes: &str, no: &str| if on { yes } else { no }.to_owned();
        match name {
            "sz" => run.font_size.map_or_else(String::new, |s| format!("{:.0}", s * 100.0)),
            "b" => on(run.bold, "1", "0"),
            "i" => on(run.italic, "1", "0"),
            "u" => on(run.underline, run.underline_style.as_deref().unwrap_or("sng"), "none"),
            "cap" => match run.capitals {
                Capitals::None => "none",
                Capitals::All => "all",
                Capitals::Small => "small",
            }
            .to_owned(),
            "strike" => on(run.strikethrough, "sngStrike", "noStrike"),
            _ => run.font_family.clone().unwrap_or_default(),
        }
    }
}
