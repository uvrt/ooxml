//! Owns: `ppt_manage_slides import` (0.1's `_import` and `Document.import_slide`): a slide of
//! another open deck (`source_doc`) copied in at `to` (default last), on this deck's layout of
//! the same name on the master of the same name (else the first layout of the name) --
//! where it has none, `layout: "source"` brings the source's in (with its master and theme
//! where this deck has no master of that name) -- through `ooxml_slides::importing`; its slide numbers by reference dropped (they name the
//! source's slides; the text stays); `notes` replacing the copy's speaker notes as for a
//! duplicate. The reply names the new slide, its layout and the slide order, what was
//! brought, whether the slide now draws with another theme (`theme_differs`) and which theme
//! colours it uses change (`theme_changes`), says which shapes lost a link to another slide
//! of the source deck, and maps every source shape's
//! address to its copy's (`renamed`).
//!
//! Must not: change the source deck, or change this one but through the call's editor.

use super::{order, place_again, position, WHERE};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::text::write_notes;
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::importing::{with_import_listed, with_imported, Onto, SlideImport};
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
    done.data = Some(Value::Object(reply(out, address, &name, &master, &before)));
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

/// Where the imported slide goes (the parts an [`Onto`] names, owned).
enum Place {
    /// This deck's layout (its part).
    Layout(String),
    /// The source's layout brought in, onto this deck's master of its master's name (its
    /// part) or, `None`, with the source's master.
    Brought(Option<String>),
}

impl Place {
    /// The importer's [`Onto`] for the source slide `entry`.
    fn onto<'a>(&'a self, entry: &'a SlideEntry) -> Onto<'a> {
        match self {
            Self::Layout(part) => Onto::Layout(part),
            Self::Brought(master) => Onto::Brought {
                layout: entry.layout.as_deref().unwrap_or_default(),
                master: master.as_deref(),
                source_master: entry.master.as_deref().unwrap_or_default(),
            },
        }
    }
}

/// The source master's name and where the slide goes: this deck's layout of the source
/// layout's name (on the master of the same name), else, when `bring`, the source's layout
/// brought in (onto this deck's master of the name, or with the source's master); refused
/// with this deck's layouts otherwise.
fn place_for(deck: &Deck, source: &Deck, entry: &SlideEntry, bring: bool) -> Result<(String, Place), ToolError> {
    let (wanted, master) = source_layout(source, entry).map_err(|e| internal(&e))?;
    let layouts = deck.layouts().map_err(|e| internal(&e))?;
    let found = found_layout(deck, &layouts, &wanted, &master).map_err(|e| internal(&e))?;
    let masters = deck.masters().map_err(|e| internal(&e))?;
    let place = match (found, bring) {
        (Some(layout), _) => Place::Layout(layout.part.clone()),
        (None, true) => Place::Brought(masters.iter().find(|m| m.name == master).map(|m| m.part.clone())),
        (None, false) => {
            let names: Vec<String> = layouts.iter().take(LAYOUTS).map(|l| l.name.clone()).collect();
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!(
                    "this deck has no layout {} (master {}): pass layout: \"source\" to copy it in, or pick one of \
                     these with set_layout in the source deck first",
                    repr_str(&wanted),
                    repr_str(&master)
                ),
                WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
            )
            .at("slide"));
        }
    };
    Ok((master, place))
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
    /// Whether the source's layout comes in where this deck has none of its name: where it
    /// goes is found by each prepare, on the version it runs on.
    bring: bool,
    /// Its place, from 0, checked again by each prepare; `None`: last.
    index: Option<usize>,
    notes: Option<&'a str>,
    language: &'a str,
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
        crate::slide_refs::drop_slide_facts(working, &made.part)?;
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
        Ok(
            json!({"slide": id, "order": order(&deck), "dropped_links": dropped, "layout": layout.name,
                  "key": layout.key.to_string(), "brought": made.brought,
                  "theme": {"colours": theme.colours, "fonts": [theme.fonts.0, theme.fonts.1]},
                  "schemes": schemes}),
        )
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
