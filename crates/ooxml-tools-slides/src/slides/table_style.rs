//! Owns: `ppt_set_theme`'s `table_style`: the call's words read into a change
//! ([`Given::read`]: a border list goes by side, `all` first; a region or side given twice is
//! refused), the style it names found, and made, changed or made the default ([`Given::write`]; a
//! hex that is one theme colour's exactly becomes it), and the reply: which style, how many tables
//! follow it, how many of their cells keep a fill or border of their own, and the call that turns on
//! the parts a table does not show by itself.
//!
//! PowerPoint's own styles are never changed: people expect "Medium Style 2" to look as it does.
//!
//! Must not: write a style's XML (`ooxml_slides::table_style_change`), or find one by its name but
//! as the deck does (`ooxml_slides::table_styles`).

use super::edit_master::Again;
use crate::args::{SetThemeBorder, SetThemeRegion, SetThemeRegionLook, SetThemeSide, SetThemeTableStyle};
use crate::edit::Working;
use crate::shapes::emu;
use crate::text::spec::{colour_refusal, deck_colour};
use ooxml_base::pyfmt::repr_str;
use ooxml_colour::spec::{ColourSpec, SpecKind};
use ooxml_drawingml::read::table_style::table_style;
use ooxml_drawingml::shape_props::{fill_of, Fill};
use ooxml_drawingml::table_styles::Region;
use ooxml_slides::new_shapes::DEFAULT_TABLE_STYLE;
use ooxml_slides::table::{self as model, format::Side};
use ooxml_slides::table_style_change::{
    style_in, with_default_style, with_new_style, with_style_changed, with_table_styles, Edge, EdgeChange, RegionChange,
};
use ooxml_slides::table_styles::{is_guid, TableStyleEntry};
use ooxml_slides::Deck;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, WayOut};
use ooxml_xml::view::{child, elements, local};
use ooxml_xml::{Element, Tree};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const WHERE: &str = "tools-slides:table_style";
/// The reply's member.
pub(super) const KEY: &str = "table_style";
/// The theme colours a hex may be, as a slide names them.
const SLOTS: [&str; 12] = [
    "tx1", "bg1", "tx2", "bg2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];
/// The regions a new table does not show by itself, and the flag that shows each: PowerPoint
/// gives a new table a header row and banded rows (measured, `table-insert.json`).
const FLAGGED: [(&[Region], &str); 4] = [
    (&[Region::FirstCol], "first_column"),
    (&[Region::LastCol], "last_column"),
    (&[Region::LastRow], "last_row"),
    (&[Region::Band1V, Region::Band2V], "banded_columns"),
];

/// The call's `table_style`, read.
pub(super) struct Given<'a> {
    name: &'a str,
    default: bool,
    changes: Vec<RegionChange>,
    again: Again<'a>,
}

impl<'a> Given<'a> {
    /// `given` read; `again` the call, for a refusal's way out.
    ///
    /// # Errors
    /// A blank name, a colour that is none, a region or side given twice, or nothing to do.
    pub(super) fn read(given: &'a SetThemeTableStyle, again: Again<'a>) -> Result<Given<'a>, ToolError> {
        let name = given.name.trim();
        if name.is_empty() {
            return Err(refused(
                "a table style has a name, like 'House table'".to_owned(),
                "name",
            ));
        }
        let mut changes: Vec<RegionChange> = Vec::new();
        for look in given.regions.iter().flatten() {
            let change = region_change(look)?;
            if changes.iter().any(|c| c.region == change.region) {
                let message = format!("{} is given twice; give each region once", look.region.as_str());
                return Err(refused(message, "regions"));
            }
            changes.push(change);
        }
        changes.retain(|change| !change.is_empty());
        let default = given.default == Some(true);
        if changes.is_empty() && !default {
            let message = format!("say what {} looks like (regions), or default: true", repr_str(name));
            return Err(refused(message, "regions"));
        }
        Ok(Given {
            name,
            default,
            changes,
            again,
        })
    }

    /// The style made, changed or made the default in `working`; what the reply says of it.
    ///
    /// # Errors
    /// A name of several styles, of none with no look given, or of a style of PowerPoint's that is
    /// given one.
    pub(super) fn write(&self, working: &mut Working) -> Result<Value, ToolError> {
        let found = self.found(working.deck())?;
        let made = found.is_none();
        let deck = working.deck_now()?;
        let mut changes = self.changes.clone();
        themed(&deck, &mut changes)?;
        let (package, part) = with_table_styles(&deck).map_err(|e| internal(&e))?;
        working.depends_on(&part);
        let tree = package.tree(&part).map_err(|e| internal(&e))?;
        let tree = tree.ok_or_else(|| internal(&format!("{part} is not there")))?;
        let mut root: Element = (**tree.root()).clone();
        let bare = deck_colour("tx1").map_err(colour_refusal)?;
        let id = match &found {
            Some(entry) => {
                if !changes.is_empty() {
                    root = with_style_changed(&root, &entry.id, &changes, &bare);
                }
                entry.id.clone()
            }
            None => {
                let (with, id) = with_new_style(&root, self.name, &changes, &bare);
                root = with;
                id
            }
        };
        if self.default {
            root = with_default_style(&root, &id);
        }
        let changed = root.write() != tree.root().write();
        if changed {
            working.adopt(&package)?;
            working.put(&part, tree.with_root(Arc::new(root.clone())));
        }
        let default = ooxml_xml::view::attr(&root, "def").unwrap_or(DEFAULT_TABLE_STYLE);
        let default = default.eq_ignore_ascii_case(&id);
        let name = found.map_or_else(|| self.name.to_owned(), |entry| entry.name);
        let mut said = Map::new();
        said.insert(
            "name".to_owned(),
            Value::from(if name.is_empty() { &id } else { &name }.as_str()),
        );
        said.insert("id".to_owned(), Value::from(id.as_str()));
        said.insert("default".to_owned(), Value::from(default));
        said.insert(MADE.to_owned(), Value::from(made));
        said.insert(CHANGED.to_owned(), Value::from(changed));
        if !made && !changes.is_empty() {
            let use_ = Use::of(working.deck(), &id, default)?;
            said.insert("tables".to_owned(), Value::from(use_.tables));
            if use_.own > 0 {
                said.insert("cells_with_own_fill_or_border".to_owned(), Value::from(use_.own));
            }
            said.insert(SLIDES.to_owned(), Value::from(use_.slides));
        }
        if let Some(show) = style_in(&root, &id).and_then(shown_by) {
            said.insert("to_show".to_owned(), show);
        }
        Ok(Value::Object(said))
    }

    /// The style the call names; `None` for one to make.
    fn found(&self, deck: &Deck) -> Result<Option<TableStyleEntry>, ToolError> {
        let mut called = deck.table_styles_called(self.name).map_err(|e| internal(&e))?;
        let given = repr_str(self.name);
        if called.len() > 1 {
            let ids: Vec<String> = called.into_iter().map(|e| e.id).collect();
            let message = format!(
                "{} table styles are named {given}: {}; give an id",
                ids.len(),
                ids.join(", ")
            );
            let error = refused(message, "name");
            return Err(match WayOut::names(ids) {
                Some(ids) => error.with_way_out(ids),
                None => error,
            });
        }
        let Some(entry) = called.pop() else {
            if self.changes.is_empty() || is_guid(self.name) {
                let entries = deck.table_style_entries().map_err(|e| internal(&e))?;
                let own = entries.into_iter().filter(|e| !e.builtin).take(50);
                let own = own.map(|e| if e.name.is_empty() { e.id } else { e.name });
                let way_out =
                    WayOut::names(own).unwrap_or_else(|| WayOut::one(Value::from("Medium Style 2 - Accent 1")));
                let message = format!(
                    "no table style {given} in this deck or built into PowerPoint; a new name with regions makes one"
                );
                return Err(ToolError::refusal(Refusal::NotFound, message, way_out).at("table_style.name"));
            }
            return Ok(None);
        };
        if entry.builtin && !self.changes.is_empty() {
            let message = format!(
                "{} is PowerPoint's own style and stays as it is; under a new name you make one, which looks as regions \
                 says and takes nothing from it",
                repr_str(&entry.name)
            );
            let mut again = self.again.arguments.get(KEY).cloned().unwrap_or_else(|| json!({}));
            if let Some(again) = again.as_object_mut() {
                again.insert("name".to_owned(), Value::from("House table"));
            }
            return Err(self.again.refused(message, Some("table_style.name"), KEY, again));
        }
        Ok(Some(entry))
    }
}

/// What the edit says for [`said`] alone.
const MADE: &str = "made";
const CHANGED: &str = "changed";
const SLIDES: &str = "slides";

/// The reply `out`'s table style said in `done`'s lists and summary (beside the theme's, where
/// `of_theme`), what is for the summary alone taken out.
pub(super) fn said(out: &mut Value, done: &mut Done, of_theme: bool) {
    let Some(style) = out.get_mut(KEY).and_then(Value::as_object_mut) else {
        return;
    };
    let mut on = |key: &str| style.shift_remove(key) == Some(Value::Bool(true));
    let (made, changed) = (on(MADE), on(CHANGED));
    let slides = style.shift_remove(SLIDES);
    let name = repr_str(style.get("name").and_then(Value::as_str).unwrap_or_default());
    let default = style.get("default") == Some(&Value::Bool(true));
    let what = match (made, changed) {
        (true, _) => format!("made the table style {name}"),
        (false, true) if slides.is_some() => format!("changed the table style {name}"),
        (false, true) => format!("table style {name}"),
        (false, false) => format!("the table style {name} was so already"),
    };
    let what = if default && changed {
        format!("{what}, the default for new tables")
    } else {
        what
    };
    done.summary = match of_theme {
        true => format!("{}; {what}", done.summary),
        false => {
            let mut letters = what.chars();
            letters
                .next()
                .map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
        }
    };
    if changed {
        done.changed.push(KEY.to_owned());
        let slides = slides.as_ref().and_then(Value::as_array).into_iter().flatten();
        for slide in slides.filter_map(Value::as_str) {
            if !done.checked.iter().any(|s| s == slide) {
                done.checked.push(slide.to_owned());
            }
        }
    }
}

/// The tables that follow a style.
#[derive(Default)]
struct Use {
    tables: usize,
    /// Their cells that state a fill or a border.
    own: usize,
    slides: Vec<String>,
}

impl Use {
    /// Those on `deck`'s slides that name the style `id`, or none where it is the default.
    fn of(deck: &Deck, id: &str, default: bool) -> Result<Use, ToolError> {
        let mut found = Use::default();
        for slide in deck.slides() {
            let tree: Option<Tree> = deck.package().tree(&slide.part).map_err(|e| internal(&e))?;
            let before = found.tables;
            if let Some(tree) = &tree {
                found.count(tree.root(), id, default);
            }
            if found.tables > before {
                found.slides.push(format!("s:{}", slide.id));
            }
        }
        Ok(found)
    }

    fn count(&mut self, element: &Element, id: &str, default: bool) {
        if local(element) != "tbl" {
            elements(element).for_each(|e| self.count(e, id, default));
            return;
        }
        if model::style_id(element).map_or(default, |own| own.eq_ignore_ascii_case(id)) {
            self.tables += 1;
            let cells = model::rows(element).flat_map(|row| elements(row).filter(|c| local(c) == "tc"));
            let own = |p: &Element| fill_of(p).is_some() || Side::ALL.iter().any(|side| child(p, side.tag()).is_some());
            self.own += cells.filter_map(|cell| child(cell, "tcPr")).filter(|p| own(p)).count();
        }
    }
}

/// The call that shows the regions of `style` a new table does not show by itself, where it has a
/// look for one.
fn shown_by(style: &Element) -> Option<Value> {
    let style = table_style(style)?;
    let flags: Map<String, Value> = FLAGGED
        .iter()
        .filter(|(regions, _)| regions.iter().any(|r| style.region(*r).is_some()))
        .map(|(_, flag)| ((*flag).to_owned(), Value::from(true)))
        .collect();
    (!flags.is_empty()).then(|| json!({"tool": "ppt_edit_table", "action": "set_flags", "flags": flags}))
}

/// Each colour of `changes` that is a hex of one theme colour of `deck` made that theme colour.
fn themed(deck: &Deck, changes: &mut [RegionChange]) -> Result<(), ToolError> {
    let plain = |c: &ColourSpec| c.kind() == SpecKind::Rgb && c.modifiers().is_empty();
    let mut hexes = changes
        .iter_mut()
        .flat_map(RegionChange::colours_mut)
        .filter(|c| plain(c))
        .peekable();
    if hexes.peek().is_none() {
        return Ok(());
    }
    let colours = deck.design().map_err(|e| internal(&e))?.colours;
    for colour in hexes {
        let is = |hex: &str| hex.trim_start_matches('#').eq_ignore_ascii_case(colour.value());
        let mut same = colours.iter().filter(|(slot, hex)| SLOTS.contains(slot) && is(hex));
        if let (Some((slot, _)), None) = (same.next(), same.next()) {
            *colour = deck_colour(slot).map_err(colour_refusal)?;
        }
    }
    Ok(())
}

fn region_change(look: &SetThemeRegionLook) -> Result<RegionChange, ToolError> {
    let colour = |given: &str, field: &str| deck_colour(given).map_err(|e| colour_refusal(e).at(at(field)));
    let region = match look.region {
        SetThemeRegion::Whole => Region::WholeTable,
        SetThemeRegion::Header => Region::FirstRow,
        SetThemeRegion::Total => Region::LastRow,
        SetThemeRegion::FirstColumn => Region::FirstCol,
        SetThemeRegion::LastColumn => Region::LastCol,
        SetThemeRegion::Band => Region::Band1H,
        SetThemeRegion::BandColumns => Region::Band1V,
    };
    let word = |given: &str| given.trim().to_ascii_lowercase();
    let fill = |given: &str| match word(given).as_str() {
        "none" => Ok(Fill::None),
        "inherit" => Ok(Fill::Inherit),
        _ => colour(given, "fill").map(Fill::Solid),
    };
    let text = |given: &str| match word(given).as_str() {
        "inherit" => Ok(None),
        _ => colour(given, "text").map(Some),
    };
    Ok(RegionChange {
        region,
        fill: look.fill.as_deref().map(fill).transpose()?,
        text: look.text.as_deref().map(text).transpose()?,
        bold: look.bold,
        italic: look.italic,
        edges: edges(look.region, look.borders.as_deref().unwrap_or_default(), colour)?,
    })
}

/// Each edge `borders` gives, once: those of `all`, but where a side is named too that side's.
fn edges(
    region: SetThemeRegion,
    borders: &[SetThemeBorder],
    colour: impl Fn(&str, &str) -> Result<ColourSpec, ToolError>,
) -> Result<Vec<(Edge, EdgeChange)>, ToolError> {
    let (mut every, mut named) = (None, Vec::new());
    for border in borders {
        let line = match emu(border.width) {
            0 => EdgeChange::None,
            width => EdgeChange::Line {
                width,
                colour: border
                    .color
                    .as_deref()
                    .filter(|c| !c.trim().is_empty())
                    .map(|c| colour(c, "borders"))
                    .transpose()?,
            },
        };
        let edge = match border.side {
            SetThemeSide::Top => Some(Edge::Top),
            SetThemeSide::Bottom => Some(Edge::Bottom),
            SetThemeSide::Left => Some(Edge::Left),
            SetThemeSide::Right => Some(Edge::Right),
            SetThemeSide::InsideH => Some(Edge::InsideH),
            SetThemeSide::InsideV => Some(Edge::InsideV),
            SetThemeSide::All => None,
        };
        let twice = match edge {
            Some(edge) => named.iter().any(|(e, _)| *e == edge),
            None => every.is_some(),
        };
        if twice {
            let (side, region) = (border.side.as_str(), region.as_str());
            let message =
                format!("{region} has the border {side} twice; give each side once (all, then the sides that differ)");
            return Err(refused(message, "regions"));
        }
        match edge {
            Some(edge) => named.push((edge, line)),
            None => every = Some(line),
        }
    }
    let of = |edge: Edge| {
        let own = named.iter().find(|(e, _)| *e == edge).map(|(_, line)| line);
        own.or(every.as_ref()).map(|line| (edge, line.clone()))
    };
    Ok(Edge::ALL.into_iter().filter_map(of).collect())
}

fn at(field: &str) -> String {
    format!("table_style.regions.{field}")
}

/// A refusal at `field` with a table style that would do.
fn refused(message: String, field: &str) -> ToolError {
    let example = json!({"name": "House table", "regions": [{"region": "header", "fill": "accent1", "text": "bg1", "bold": true}]});
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(example)).at(format!("{KEY}.{field}"))
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}
