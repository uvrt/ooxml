//! Owns: `ppt_manage_slides import` (0.1's `_import` and `Document.import_slide`): a slide of
//! another open deck (`source_doc`) copied in at `to` (default last), on this deck's layout of
//! the same name on the master of the same name (else the first layout of the name),
//! through `ooxml_slides::importing`; its slide numbers by reference dropped (they name the
//! source's slides; the text stays); `notes` replacing the copy's speaker notes as for a
//! duplicate. The reply names the new slide, its layout and the slide order, says which
//! shapes lost a link to another slide of the source deck, and maps every source shape's
//! address to its copy's (`renamed`).
//!
//! Must not: change the source deck, or change this one but through the call's editor.

use super::{order, position, WHERE};
use crate::call::{not_supported, DeckCall};
use crate::edit::{DeckEdit, Working};
use crate::text::write_notes;
use ooxml_slides::importing::{with_imported, SlideImport};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{Deck, ShapeIndex, SlideEntry, Template};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};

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
) -> Result<Done<Value>, ToolError> {
    let (source_doc, source) = source_of(call, source_doc, layout)?;
    let entry = crate::place::slide_at(source, slide, "slide")?.clone();
    let deck = call.deck;
    let index = position(call, to, "to")?;
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let (wanted, master) = source_layout(source, &entry).map_err(|e| internal(&e))?;
    let layouts = deck.layouts().map_err(|e| internal(&e))?;
    let Some(layout) = found_layout(deck, &layouts, &wanted, &master).map_err(|e| internal(&e))? else {
        let names: Vec<String> = layouts.iter().take(LAYOUTS).map(|l| l.name.clone()).collect();
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!(
                "this deck has no layout {} (master {}): pass layout: \"source\" to copy it in, or pick one of these \
                 with set_layout in the source deck first",
                ooxml_base::pyfmt::repr_str(&wanted),
                ooxml_base::pyfmt::repr_str(&master)
            ),
            WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
        )
        .at("slide"));
    };
    let edit = ImportEdit {
        source,
        slide: &entry,
        layout: &layout.part,
        index,
        notes,
        language: &default_language(deck.package(), deck.presentation(), Some(call.language)),
    };
    let edited = call.editor()?.run(&edit)?;
    let id = edited.out.get("slide").and_then(Value::as_u64).unwrap_or_default();
    let address = format!("s:{id}");
    let mut done = Done::new(format!(
        "Imported {source_doc} s:{} as {address} ({})",
        entry.id, layout.name
    ));
    if let Some(name) = ref_.filter(|r| !r.is_empty()) {
        done.refs.push((name.to_owned(), address.clone()));
    }
    done.created.push(address.clone());
    let locals = shape_locals(source, &entry);
    done.renamed = locals
        .into_iter()
        .map(|local| (format!("{source_doc}/{}.{local}", entry.id), format!("{id}.{local}")))
        .collect();
    let mut data = Map::new();
    data.insert("slide".into(), Value::from(address));
    data.insert("layout".into(), Value::from(layout.name.clone()));
    data.insert("order".into(), edited.out.get("order").cloned().unwrap_or_default());
    let dropped = edited
        .out
        .get("dropped_links")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !dropped.is_empty() {
        data.insert("dropped_links".into(), Value::from(dropped));
        data.insert(
            "note".into(),
            Value::from("links to other slides of the source deck were taken off"),
        );
    }
    done.data = Some(Value::Object(data));
    Ok(done)
}

/// The deck `source_doc` names, refused as 0.1 refuses it (no deck, this deck, not an open
/// deck), and `layout` refused unless it is `source` or none.
fn source_of<'c, 's>(
    call: &DeckCall<'c>,
    source_doc: Option<&'s str>,
    layout: Option<&str>,
) -> Result<(&'s str, &'c Deck), ToolError> {
    match layout {
        None => {}
        Some("source") => return Err(not_supported(call)),
        Some(_) => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "import maps the layout by name; layout takes only \"source\": copy the source's layout in when \
                 this deck has none of its name (set_layout after the import moves it to another)",
                WayOut::names(["source".to_owned()]).unwrap_or_else(|| WayOut::one(Value::from("source"))),
            )
            .at("layout"))
        }
    }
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
    Ok((source_doc, source))
}

/// The name of `entry`'s layout and of its master (0.1's `source.layout.name`,
/// `layout.master.name`).
fn source_layout(source: &Deck, entry: &SlideEntry) -> Result<(String, String), ooxml_slides::SlidesError> {
    let name_of = |templates: &[Template], part: Option<&str>| {
        templates
            .iter()
            .find(|t| Some(t.part.as_str()) == part)
            .map(|t| t.name.clone())
            .unwrap_or_default()
    };
    let layouts = source.layouts()?;
    let masters = source.masters()?;
    Ok((
        name_of(&layouts, entry.layout.as_deref()),
        name_of(&masters, entry.master.as_deref()),
    ))
}

/// This deck's layout named `name` on its master named `master`; when no master has that
/// name, the first layout named `name` (0.1's `find_layout`).
fn found_layout<'l>(
    deck: &Deck,
    layouts: &'l [Template],
    name: &str,
    master: &str,
) -> Result<Option<&'l Template>, ooxml_slides::SlidesError> {
    let masters = deck.masters()?;
    let on: Option<&str> = masters.iter().find(|m| m.name == master).map(|m| m.part.as_str());
    Ok(match on {
        Some(_) => layouts.iter().find(|l| {
            l.name == name
                && masters
                    .iter()
                    .any(|m| m.name == master && l.master.as_deref() == Some(m.part.as_str()))
        }),
        None => layouts.iter().find(|l| l.name == name),
    })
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
    layout: &'a str,
    index: Option<usize>,
    notes: Option<&'a str>,
    language: &'a str,
}

impl DeckEdit for ImportEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let id = working
            .new_slide_id()?
            .ok_or_else(|| internal(&"every slide id from 256 to 2147483647 is taken"))?;
        let package = working.package_now()?;
        let deck = working.deck();
        let import = SlideImport {
            presentation: deck.presentation(),
            source: self.source.package(),
            slide: &self.slide.part,
            layout: self.layout,
            slide_id: id,
            index: self.index,
            language: self.language,
            size: deck.size(),
        };
        let (package, made) = with_imported(&package, &import).map_err(|e| {
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!("s:{} cannot be imported: {e}", self.slide.id),
                WayOut::one(Value::from("duplicate")),
            )
            .at("slide")
        })?;
        let has_notes = ooxml_slides::new_parts::notes::notes_part(&package, &made.part).is_some();
        working.adopt(&package)?;
        crate::slide_refs::drop_slide_facts(working, &made.part)?;
        if let Some(notes) = self.notes.filter(|n| !n.is_empty() || has_notes) {
            write_notes(working, id, notes, self.language)?;
        }
        let dropped: Vec<String> = made.dropped_links.iter().map(|local| format!("{id}.{local}")).collect();
        let deck = working.deck_now()?;
        Ok(json!({"slide": id, "order": order(&deck), "dropped_links": dropped}))
    }
}
