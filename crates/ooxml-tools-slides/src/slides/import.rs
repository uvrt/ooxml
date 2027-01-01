//! Owns: `ppt_manage_slides import` (0.1's `_import` and `Document.import_slide`): a slide of
//! another open deck (`source_doc`) copied in at `to` (default last), on this deck's layout of
//! the same name on the master of the same name (else the first layout of the name) --
//! where it has none, `layout: "source"` brings the source's in (with its master and theme
//! where this deck has no master of that name) -- through `ooxml_slides::importing`; its slide numbers by reference dropped (they name the
//! source's slides; the text stays); `notes` replacing the copy's speaker notes as for a
//! duplicate. The reply names the new slide, its layout and the slide order, what was
//! brought, whether the slide now draws with another theme (`theme_differs`) and which theme
//! colours it uses change (`theme_changes`), says which shapes lost a link to another slide
//! of the source deck, which style its tables took where that is not the one they named
//! (`ooxml_slides::table_style_import`), how many of its shapes took a look of this deck's
//! (`crate::looks::arrive`), and maps every source shape's
//! address to its copy's (`renamed`).
//!
//! Must not: change the source deck, or change this one but through the call's editor.

use super::restyled::{tell_looks, tell_styles, LOOKS, OWN_FORMAT_CELLS, TABLE_STYLES};
use super::{order, place_again, position, WHERE};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::looks::arrive::{has_looks, Arrival};
use crate::text::write_notes;
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::importing::{layout_by_name, with_import_listed, with_imported, ByName, Imported, SlideImport};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::table_style_import::{holds_table, Look, Restyled, StyleImport};
use ooxml_slides::{Deck, ShapeIndex, SlideEntry};
use ooxml_tools::news::News;
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use ooxml_tools_pictures::PictureInputs;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// At most this many layouts a refusal lists (0.1's `[:50]`).
const LAYOUTS: usize = 50;

/// `ppt_manage_slides import` of the slide `slide` (as the call gives it) of `source_doc`.
pub(super) fn import(
    call: &DeckCall<'_>,
    slide: &str,
    to: Option<i64>,
    source_doc: Option<&str>,
    layout: Option<&str>,
    notes: Option<&str>,
    ref_: Option<&str>,
) -> Result<Done, ToolError> {
    let (bring, source_doc, source) = source_of(call, source_doc, layout)?;
    let entry = crate::place::slide_at(source, slide, "slide")?.clone();
    let deck = call.deck;
    let index = position(call, to, "to")?;
    // (refused here as 0.1 refuses it, before anything is drawn; each prepare finds it again)
    let (master, _) = place_for(deck, source, &entry, bring)?;
    let edit = ImportEdit {
        source,
        slide: &entry,
        bring,
        index,
        notes,
        language: &default_language(deck.package(), deck.presentation(), Some(call.language)),
        pictures: call.pictures,
    };
    let edited = call.editor()?.run(&edit)?;
    let out = &edited.out;
    let id = out.get("slide").and_then(Value::as_u64).unwrap_or_default();
    let address = format!("s:{id}");
    let name = out.get("layout").and_then(Value::as_str).unwrap_or_default().to_owned();
    let mut done = Done::new(format!("Imported {source_doc} s:{} as {address} ({name})", entry.id));
    if let Some(name) = ref_.filter(|r| !r.is_empty()) {
        done.refs.push((name.to_owned(), address.clone()));
    }
    done.created.push(address.clone());
    let locals = shape_locals(source, &entry);
    done.renamed = locals
        .into_iter()
        .map(|local| (format!("{source_doc}/{}.{local}", entry.id), format!("{id}.{local}")))
        .collect();
    let before = source.slide_theme(&entry).map_err(|e| internal(&e))?;
    let before = json!({"colours": before.colours, "fonts": [before.fonts.0, before.fonts.1]});
    let data = Value::Object(reply(out, address, &name, &master, &before));
    let told = [
        "layout",
        "brought",
        "theme_differs",
        "theme_changes",
        "dropped_links",
        TABLE_STYLES,
        OWN_FORMAT_CELLS,
        LOOKS,
        "note",
    ];
    done.news = Some(News::made(&done.created).of(&data, &told).into());
    done.data = Some(data.into());
    Ok(done)
}

/// An internal error from a failed read of a deck.
fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}

/// The import's reply data from the edit's `out`: the slide, its layout and the order; what
/// was `brought`; `theme_differs` and `theme_changes` against the source's theme `before`;
/// the dropped links; one `note` saying why.
fn reply(out: &Value, address: String, name: &str, master: &str, before: &Value) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("slide".into(), Value::from(address));
    data.insert("layout".into(), Value::from(name));
    data.insert("order".into(), out.get("order").cloned().unwrap_or_default());
    let mut said: Vec<&str> = Vec::new();
    if let Some(brought) = out.get("brought").and_then(Value::as_array).filter(|b| !b.is_empty()) {
        let key = out.get("key").and_then(Value::as_str).unwrap_or_default();
        let mut listed = vec![Value::from(format!("{key} ({name})"))];
        if brought.iter().any(|b| b == "master") {
            listed.push(Value::from(format!("master {}", repr_str(master))));
            said.push(
                "this deck had no master of that name, so the source's came with the layout: a layout draws from \
                 its master",
            );
        }
        data.insert("brought".into(), Value::from(listed));
    }
    let now = out.get("theme").cloned().unwrap_or_default();
    if *before != now {
        data.insert("theme_differs".into(), Value::Bool(true));
        let changes = theme_changes(out.get("schemes"), before, &now);
        if !changes.is_empty() {
            data.insert("theme_changes".into(), Value::from(changes));
        }
        said.push(
            "the slide now takes this deck's theme colours and fonts: theme references are kept, nothing is converted",
        );
    }
    let dropped = out
        .get("dropped_links")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !dropped.is_empty() {
        data.insert("dropped_links".into(), Value::from(dropped));
        said.push("links to other slides of the source deck were taken off");
    }
    for key in [TABLE_STYLES, OWN_FORMAT_CELLS, LOOKS] {
        if let Some(value) = out.get(key) {
            data.insert(key.into(), value.clone());
        }
    }
    if !said.is_empty() {
        data.insert("note".into(), Value::from(said.join("; ")));
    }
    data
}

/// Whether `layout` asks to bring the source's layout (`"source"`), refused for any other
/// value; and the deck `source_doc` names, refused as 0.1 refuses it (no deck, this deck,
/// not an open deck).
fn source_of<'c, 's>(
    call: &DeckCall<'c>,
    source_doc: Option<&'s str>,
    layout: Option<&str>,
) -> Result<(bool, &'s str, &'c Deck), ToolError> {
    let bring = match layout {
        None => false,
        Some("source") => true,
        Some(_) => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "import maps the layout by name; layout takes only \"source\": copy the source's layout in when \
                 this deck has none of its name (set_layout after the import moves it to another)",
                WayOut::names(["source".to_owned()]).unwrap_or_else(|| WayOut::one(Value::from("source"))),
            )
            .at("layout"))
        }
    };
    let open_way_out = || WayOut::one(Value::from("open_document"));
    let Some(source_doc) = source_doc.filter(|s| !s.is_empty()) else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "import needs source_doc, the open deck to copy from",
            open_way_out(),
        )
        .at("source_doc"));
    };
    if source_doc == call.doc {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "import copies from another open deck; within this one, duplicate the slide",
            WayOut::one(Value::from("duplicate")),
        )
        .at("source_doc"));
    }
    let Some(source) = call.others.get(source_doc) else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{source_doc} is not an open deck"),
            open_way_out(),
        )
        .at("source_doc"));
    };
    Ok((bring, source_doc, source))
}

/// The source master's name and where the slide goes: this deck's layout of the source
/// layout's name (on the master of the same name), else, when `bring`, the source's layout
/// brought in (onto this deck's master of the name, or with the source's master); refused
/// with this deck's layouts otherwise.
fn place_for(deck: &Deck, source: &Deck, entry: &SlideEntry, bring: bool) -> Result<(String, ByName), ToolError> {
    let found = layout_by_name(deck, source, entry).map_err(|e| internal(&e))?;
    if found.layout.is_none() && !bring {
        let layouts = deck.layouts().map_err(|e| internal(&e))?;
        let names: Vec<String> = layouts.iter().take(LAYOUTS).map(|l| l.name.clone()).collect();
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!(
                "this deck has no layout {} (master {}): pass layout: \"source\" to copy it in, or pick one of \
                 these with set_layout in the source deck first",
                repr_str(&found.layout_name),
                repr_str(&found.master_name)
            ),
            WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
        )
        .at("slide"));
    }
    Ok((found.master_name.clone(), found))
}

/// The theme colours the new slide uses (`schemes`, its `a:schemeClr` names) that this deck
/// draws otherwise than the source did (0.1's `_theme_changes`): `{"color", "was", "now"}`.
fn theme_changes(schemes: Option<&Value>, before: &Value, now: &Value) -> Vec<Value> {
    let colour = |theme: &Value, name: &str| -> Option<String> {
        theme
            .get("colours")?
            .as_array()?
            .iter()
            .filter_map(Value::as_array)
            .find(|pair| pair.first().is_some_and(|n| n == name))
            .and_then(|pair| pair.get(1)?.as_str())
            .map(str::to_owned)
    };
    let names = schemes.and_then(Value::as_array).cloned().unwrap_or_default();
    names
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|name| {
            let (was, now) = (colour(before, name)?, colour(now, name)?);
            (was.to_uppercase() != now.to_uppercase()).then(|| json!({"color": name, "was": was, "now": now}))
        })
        .collect()
}

/// The local ids of `entry`'s shapes (groups' members included), in document order.
fn shape_locals(deck: &Deck, entry: &SlideEntry) -> Vec<String> {
    let Ok(Some(tree)) = deck.package().tree(&entry.part) else {
        return Vec::new();
    };
    ShapeIndex::of_part(tree.root())
        .shapes()
        .iter()
        .map(|s| s.local.clone())
        .collect()
}

/// One import's edit of the deck.
struct ImportEdit<'a> {
    source: &'a Deck,
    slide: &'a SlideEntry,
    /// Whether the source's layout comes in where this deck has none of its name: where it
    /// goes is found by each prepare, on the version it runs on.
    bring: bool,
    /// Its place, from 0, checked again by each prepare; `None`: last.
    index: Option<usize>,
    notes: Option<&'a str>,
    language: &'a str,
    /// What an icon that takes a look here is drawn with.
    pictures: PictureInputs<'a>,
}

impl DeckEdit for ImportEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // where it goes and its place found again on the version this prepare runs on, and
        // the slide copied in, before its id is drawn (0.1's order: a slide that cannot be
        // copied is refused with nothing drawn)
        let (_, place) = place_for(working.deck(), self.source, self.slide, self.bring)?;
        let index = place_again(working, self.index, "to")?;
        let package = working.package_now()?;
        let deck = working.deck();
        let presentation = deck.presentation().to_owned();
        let import = SlideImport {
            presentation: &presentation,
            source: self.source.package(),
            slide: &self.slide.part,
            onto: place.onto(self.slide),
            language: self.language,
            size: deck.size(),
        };
        let refused = |e: ooxml_slides::SlidesError| {
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!("s:{} cannot be imported: {e}", self.slide.id),
                WayOut::one(Value::from("duplicate")),
            )
            .at("slide")
        };
        let (package, made) = with_imported(&package, &import).map_err(refused)?;
        let id = working
            .new_slide_id()?
            .ok_or_else(|| internal(&"every slide id from 256 to 2147483647 is taken"))?;
        let package = with_import_listed(&package, &presentation, &made.part, id, index).map_err(|e| internal(&e))?;
        let has_notes = ooxml_slides::new_parts::notes::notes_part(&package, &made.part).is_some();
        working.adopt(&package)?;
        let came = Came {
            look: self.look(&working.deck_now()?, &made)?,
            made: &made,
        };
        let restyled = self.tables(working, &came)?;
        let dressed = self.shapes(working, &came)?;
        crate::slide_refs::drop_slide_facts(working, &made.part)?;
        super::keep_sample(working, (id, &made.part), (self.source, self.slide), true)?;
        if let Some(notes) = self.notes.filter(|n| !n.is_empty() || has_notes) {
            write_notes(working, id, notes, self.language)?;
        }
        let dropped: Vec<String> = made.dropped_links.iter().map(|local| format!("{id}.{local}")).collect();
        let deck = working.deck_now()?;
        let layout = deck
            .layouts()
            .map_err(|e| internal(&e))?
            .into_iter()
            .find(|l| l.part == made.layout)
            .ok_or_else(|| internal(&"the imported slide's layout is not listed"))?;
        let entry = deck
            .slides()
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| internal(&"the imported slide is not listed"))?;
        let theme = deck.slide_theme(entry).map_err(|e| internal(&e))?;
        let tree = deck.package().tree(&made.part).map_err(|e| internal(&e))?;
        let mut schemes = std::collections::BTreeSet::new();
        if let Some(tree) = &tree {
            scheme_names(tree.root(), &mut schemes);
        }
        let mut out = json!({"slide": id, "order": order(&deck), "dropped_links": dropped, "layout": layout.name,
                  "key": layout.key.to_string(), "brought": made.brought,
                  "theme": {"colours": theme.colours, "fonts": [theme.fonts.0, theme.fonts.1]},
                  "schemes": schemes});
        if let Some(out) = out.as_object_mut() {
            tell_styles(out, &restyled);
            tell_looks(out, &dressed);
        }
        Ok(out)
    }
}

/// What an import brought, and whose look the slide has.
struct Came<'m> {
    look: Look,
    made: &'m Imported,
}

impl Came<'_> {
    /// The parts that came into `deck`: the slide first, then its layout and master, where they did.
    fn parts(&self, deck: &Deck) -> Vec<String> {
        let came = |what: &str| self.made.brought.contains(&what);
        let layout = came("layout").then_some(self.made.layout.as_str());
        let master = deck.master_of(&self.made.layout).filter(|_| came("master"));
        let parts = [Some(self.made.part.as_str()), layout, master].into_iter().flatten();
        parts.map(str::to_owned).collect()
    }
}

impl ImportEdit<'_> {
    /// Whose look the slide `made` has in `deck`: the source's where its master came, with this
    /// slide or with one before it (not the deck's first master, and the source's theme still).
    fn look(&self, deck: &Deck, made: &Imported) -> Result<Look, ToolError> {
        if made.brought.contains(&"master") {
            return Ok(Look::Source);
        }
        let masters = deck.masters().map_err(|e| internal(&e))?;
        let first = masters.first().map(|m| m.part.as_str());
        let entry = deck.slides().iter().find(|s| s.part == made.part);
        let Some(entry) = entry.filter(|_| deck.master_of(&made.layout) != first) else {
            return Ok(Look::Target);
        };
        let here = deck.slide_theme(entry).map_err(|e| internal(&e))?;
        let there = self.source.slide_theme(self.slide).map_err(|e| internal(&e))?;
        let same = here.colours == there.colours && here.fonts == there.fonts;
        Ok(if same { Look::Source } else { Look::Target })
    }

    /// The tables that came in put in the styles they have here, with the definitions that takes;
    /// those of the slide told.
    fn tables(&self, working: &mut Working, came: &Came<'_>) -> Result<Vec<Restyled>, ToolError> {
        let deck = working.deck_now()?;
        let mut parts = Vec::new();
        for part in came.parts(&deck) {
            let tree = working.tree(&part)?;
            if holds_table(tree.root()) {
                parts.push((part, tree));
            }
        }
        if parts.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(part) = deck.table_styles_part().map_err(|e| internal(&e))? {
            working.depends_on(&part);
        }
        let mut styles = StyleImport::new(&deck, self.source, came.look).map_err(|e| internal(&e))?;
        let (mut told, mut elsewhere) = (Vec::new(), Vec::new());
        for (part, tree) in parts {
            let told = if part == came.made.part {
                &mut told
            } else {
                &mut elsewhere
            };
            if let Some(root) = styles.restyled(tree.root(), told) {
                working.put(&part, tree.with_root(Arc::new(root)));
            }
        }
        let deck = working.deck_now()?;
        if let Some((package, part)) = styles.with_definitions(&deck).map_err(|e| internal(&e))? {
            working.depends_on(&part);
            working.adopt(&package)?;
        }
        Ok(told)
    }

    /// The shapes that came in put in the looks they have here; of those of the slide whose formatting
    /// changed each one's look.
    fn shapes(&self, working: &mut Working, came: &Came<'_>) -> Result<Vec<String>, ToolError> {
        let deck = working.deck_now()?;
        let mut arrival = None;
        let (mut told, mut elsewhere) = (Vec::new(), Vec::new());
        for part in came.parts(&deck) {
            let tree = working.tree(&part)?;
            if !has_looks(tree.root()) {
                continue;
            }
            let arrival = match &mut arrival {
                Some(arrival) => arrival,
                none => {
                    // (one theme: what came is drawn with the slide's)
                    let here = deck
                        .master_of(&came.made.layout)
                        .and_then(|master| deck.theme_of(master));
                    let from = self.slide.master.as_deref();
                    let from = from.and_then(|master| self.source.theme_of(master));
                    none.insert(Arrival::new(working, here, (self.source, from), came.look)?)
                }
            };
            let told = if part == came.made.part {
                &mut told
            } else {
                &mut elsewhere
            };
            if let Some(root) = arrival.dressed(tree.root(), told) {
                working.put(&part, tree.with_root(Arc::new(root)));
            }
            arrival.icons(working, &part, (self.pictures, true), told)?;
        }
        Ok(told)
    }
}

/// Every `a:schemeClr@val` under `element`.
fn scheme_names(element: &ooxml_xml::Element, out: &mut std::collections::BTreeSet<String>) {
    if ooxml_xml::view::local(element) == "schemeClr" {
        if let Some(value) = ooxml_xml::view::attr(element, "val").filter(|v| !v.is_empty()) {
            out.insert(value.to_owned());
        }
    }
    for inner in element.child_elements() {
        scheme_names(inner, out);
    }
}
