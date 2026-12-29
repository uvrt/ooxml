//! Owns: `ppt_edit_master`'s layout actions (0.1's `ppt_edit_master` and `edit/templates.py`,
//! measured there in PowerPoint 16's Slide Master view): `add_layout` (Insert Layout, after the
//! layout named, else last), `duplicate_layout` (named `1_<name>`, `2_<name>`... unless named),
//! `rename_layout` and `delete_layout` (refused for a layout in use, as PowerPoint refuses it,
//! unless its slides move to another, `reassign_to`), each in one step; names stay unique on
//! a master, since layouts are found by name. Each reply lists the deck's layouts after.
//!
//! Must not: write a layout or its master's list (`ooxml_slides::layout_list`).

use super::{internal, refused, Again};
use crate::args::EditMaster;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::layout_again;
use crate::slides::set_layout::chosen;
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::layout_list::{with_layout_added, with_layout_duplicated, with_layout_renamed, without_layout};
use ooxml_slides::{Deck, Sheet, SlideEntry, Template};
use ooxml_tools::news::News;
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};

/// The name Insert Layout gives where none is asked for.
const CUSTOM: &str = "Custom Layout";

/// `add_layout`: a custom layout named `text` after the layout `target` names, else last.
pub(super) fn add_layout(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let after = match args.target.as_deref().filter(|t| !t.is_empty()) {
        Some(target) => Some(layout_of(deck, Some(target), "target")?),
        None => None,
    };
    let master = match &after {
        Some(layout) => layout.master.clone().unwrap_or_default(),
        None => deck
            .masters()
            .map_err(|e| internal(&e))?
            .into_iter()
            .next()
            .map(|m| m.part)
            .ok_or_else(|| internal(&"the deck has no master"))?,
    };
    let wanted = args.text.as_deref().filter(|t| !t.is_empty()).unwrap_or(CUSTOM);
    let name = checked_name(call, &master, wanted, None)?;
    let edit = LayoutEdit::Add {
        master: &master,
        name: &name,
        after: after.as_ref().map(|a| a.part.as_str()),
    };
    let out = call.editor()?.run(&edit)?.out;
    let key = field(&out, "layout").as_str().unwrap_or_default().to_owned();
    let mut done = Done::new(format!("Added layout {key} {}", repr_str(&name)));
    done.created.push(key);
    let unnamed = args.text.as_deref().is_none_or(str::is_empty);
    let news = News::made(&done.created).with("name", unnamed.then(|| name.clone()));
    done.news = Some(news.of(&out, &["shapes"]).into());
    done.data = Some(out.into());
    Ok(done)
}

/// `duplicate_layout`: a copy of the layout `target` names, right after it.
pub(super) fn duplicate_layout(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let layout = layout_of(call.deck, args.target.as_deref(), "target")?;
    let master = layout.master.clone().unwrap_or_default();
    let name = match args.text.as_deref() {
        Some(given) => checked_name(call, &master, given, None)?,
        None => numbered(call.deck, &master, &layout.name)?,
    };
    let edit = LayoutEdit::Duplicate {
        master: &master,
        layout: &layout.part,
        name: &name,
    };
    let out = call.editor()?.run(&edit)?.out;
    let key = field(&out, "layout").as_str().unwrap_or_default().to_owned();
    let mut done = Done::new(format!("Duplicated {} as {key} {}", layout.key, repr_str(&name)));
    done.created.push(key);
    let numbered = args.text.is_none().then(|| name.clone());
    done.news = Some(News::made(&done.created).with("name", numbered).into());
    done.data = Some(out.into());
    Ok(done)
}

/// `rename_layout`: the layout `target` names called `text`.
pub(super) fn rename_layout(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let layout = layout_of(call.deck, args.target.as_deref(), "target")?;
    let Some(text) = args.text.as_deref().filter(|t| !t.is_empty()) else {
        let message = "rename_layout needs text, the new name".to_owned();
        return Err(refused(call, message, Some("text"), "text", Value::from("New name")));
    };
    let master = layout.master.clone().unwrap_or_default();
    let name = checked_name(call, &master, text, Some(&layout.part))?;
    let edit = LayoutEdit::Rename {
        layout: &layout.part,
        name: &name,
    };
    let out = call.editor()?.run(&edit)?.out;
    let mut done = Done::new(format!("Renamed {} to {}", layout.key, repr_str(&name)));
    done.changed.push(layout.key.to_string());
    done.news = Some(News::default().into());
    done.data = Some(json!({"layouts": field(&out, "layouts")}).into());
    Ok(done)
}

/// `delete_layout`: the layout `target` names deleted, its slides first moved to the one
/// `reassign_to` names.
pub(super) fn delete_layout(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let layout = layout_of(deck, args.target.as_deref(), "target")?;
    let onto = match args.reassign_to.as_deref().filter(|t| !t.is_empty()) {
        Some(to) => Some(layout_of(deck, Some(to), "reassign_to")?),
        None => None,
    };
    let onto = onto.as_ref().map(|o| o.part.as_str());
    let again = Again {
        tool: call.tool,
        arguments: call.arguments,
    };
    // refused here as 0.1 refuses it; each prepare checks again on the version it runs on
    deletable(deck, &layout, onto, again)?;
    let edit = LayoutEdit::Delete {
        layout: &layout.part,
        onto,
        again,
    };
    let out = call.editor()?.run(&edit)?.out;
    let mut done = Done::new(format!("Deleted layout {} {}", layout.key, repr_str(&layout.name)));
    done.removed.push(layout.key.to_string());
    let mut data = Map::new();
    data.insert("layouts".into(), field(&out, "layouts"));
    let moved: Vec<String> = field(&out, "moved")
        .as_array()
        .map(|m| m.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    if !moved.is_empty() {
        // 0.1's `call.touch` of each slide moved: its checks measure them
        done.checked.extend(moved.iter().cloned());
        data.insert("moved".into(), Value::from(moved));
    }
    let data = Value::Object(data);
    done.news = Some(News::default().of(&data, &["moved"]).into());
    done.data = Some(data.into());
    Ok(done)
}

/// The slides on `layout` in `deck`, which deleting it moves to the layout `onto`: refused as
/// 0.1 refuses the delete -- a layout in use with nowhere to move its slides, moved onto
/// itself, or its master's only layout.
///
/// # Errors
/// Those refusals, their way out the call made again (`again`).
fn deletable(
    deck: &Deck,
    layout: &Template,
    onto: Option<&str>,
    again: Again<'_>,
) -> Result<Vec<SlideEntry>, ToolError> {
    let master = layout.master.clone().unwrap_or_default();
    let siblings: Vec<Template> = layouts(deck)?
        .into_iter()
        .filter(|l| l.master.as_deref() == Some(master.as_str()))
        .collect();
    let other = siblings
        .iter()
        .find(|l| l.part != layout.part)
        .map(|l| l.key.to_string());
    let using: Vec<SlideEntry> = deck
        .slides()
        .iter()
        .filter(|s| s.layout.as_deref() == Some(layout.part.as_str()))
        .cloned()
        .collect();
    if !using.is_empty() && onto.is_none() {
        let ids: Vec<String> = using.iter().map(|s| format!("s:{}", s.id)).collect();
        let message = format!(
            "{} {} is in use by slide(s) {}; PowerPoint does not delete a layout in use either. Move them to \
             another layout (reassign_to) or delete them first",
            layout.key,
            repr_str(&layout.name),
            ids.join(", ")
        );
        return Err(again.refused(message, None, "reassign_to", Value::from(other.unwrap_or_default())));
    }
    if onto == Some(layout.part.as_str()) {
        let message = "reassign_to is the layout being deleted".to_owned();
        return Err(again.refused(message, None, "reassign_to", Value::from(other.unwrap_or_default())));
    }
    if siblings.len() == 1 {
        let message = format!("{} is its master's only layout", layout.key);
        let way_out = WayOut::one(Value::from("add_layout"));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out));
    }
    Ok(using)
}

/// What the edit returned under `name`.
fn field(out: &Value, name: &str) -> Value {
    out.get(name).cloned().unwrap_or(Value::Null)
}

/// The layout `address` names, as `chosen` finds it, at `field`.
fn layout_of(deck: &Deck, address: Option<&str>, field: &str) -> Result<Template, ToolError> {
    let (_, _, part) = chosen(deck, address, field)?;
    layouts(deck)?
        .into_iter()
        .find(|l| l.part == part)
        .ok_or_else(|| internal(&"the layout found is gone"))
}

fn layouts(deck: &Deck) -> Result<Vec<Template>, ToolError> {
    deck.layouts().map_err(|e| internal(&e))
}

/// `wanted` trimmed, refused where it is blank or another layout of `master` (not `skip`)
/// has it (0.1's `_check_name`).
fn checked_name(call: &DeckCall<'_>, master: &str, wanted: &str, skip: Option<&str>) -> Result<String, ToolError> {
    let name = wanted.trim();
    if name.is_empty() {
        let message = "a layout needs a name".to_owned();
        return Err(refused(call, message, None, "text", Value::from(CUSTOM)));
    }
    let taken = layouts(call.deck)?
        .into_iter()
        .find(|l| l.master.as_deref() == Some(master) && l.name == name && Some(l.part.as_str()) != skip);
    if let Some(layout) = taken {
        let message = format!(
            "the master already has a layout named {} ({}); layouts are found by name, so names stay unique",
            repr_str(name),
            layout.key
        );
        let free = numbered(call.deck, master, name)?;
        return Err(refused(call, message, None, "text", Value::from(free)));
    }
    Ok(name.to_owned())
}

/// `<k>_<name>` with the lowest `k` from 1 no layout of `master` has (Duplicate Layout's name).
fn numbered(deck: &Deck, master: &str, name: &str) -> Result<String, ToolError> {
    let names: Vec<String> = layouts(deck)?
        .into_iter()
        .filter(|l| l.master.as_deref() == Some(master))
        .map(|l| l.name)
        .collect();
    let free = (1u32..)
        .map(|k| format!("{k}_{name}"))
        .find(|n| !names.contains(n))
        .unwrap_or_default();
    Ok(free)
}

/// A change to a master's list of layouts.
enum LayoutEdit<'a> {
    Add {
        master: &'a str,
        name: &'a str,
        after: Option<&'a str>,
    },
    Duplicate {
        master: &'a str,
        layout: &'a str,
        name: &'a str,
    },
    Rename {
        layout: &'a str,
        name: &'a str,
    },
    /// The layout deleted, its slides moved to `onto`: which slides, and whether it may
    /// be deleted, found by each prepare on the version it runs on.
    Delete {
        layout: &'a str,
        onto: Option<&'a str>,
        again: Again<'a>,
    },
}

impl DeckEdit for LayoutEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let package = working.package_now()?;
        let deck = working.deck().clone();
        let presentation = deck.presentation().to_owned();
        let failed = |e: ooxml_slides::SlidesError| internal(&e);
        let mut out = Map::new();
        // the layouts and the master named found again on the version this prepare runs on
        // (another writer may have deleted one since the call read the deck)
        let after = match *self {
            LayoutEdit::Add { master, name, after } => {
                master_again(&deck, master)?;
                if let Some(after) = after {
                    layout_again(&deck, after, "target")?;
                }
                working.depends_on(master);
                let (listed, shapes) =
                    with_layout_added(&package, &presentation, master, name, after).map_err(failed)?;
                let key = Sheet::Layout(listed.id - ooxml_slides::ids::TEMPLATE_ID_BASE).to_string();
                let shapes: Vec<Value> = shapes
                    .iter()
                    .map(|(id, kind)| json!({"id": format!("{key}.{id}"), "placeholder": kind}))
                    .collect();
                out.insert("layout".into(), Value::from(key));
                out.insert("shapes".into(), Value::Array(shapes));
                listed.package
            }
            LayoutEdit::Duplicate { master, layout, name } => {
                layout_again(&deck, layout, "target")?;
                working.depends_on(master);
                working.depends_on(layout);
                let listed = with_layout_duplicated(&package, &presentation, master, layout, name).map_err(failed)?;
                for read in &listed.read {
                    working.depends_on(read);
                }
                let key = Sheet::Layout(listed.id - ooxml_slides::ids::TEMPLATE_ID_BASE).to_string();
                out.insert("layout".into(), Value::from(key));
                listed.package
            }
            LayoutEdit::Rename { layout, name } => {
                layout_again(&deck, layout, "target")?;
                working.depends_on(layout);
                with_layout_renamed(&package, layout, name).map_err(failed)?
            }
            LayoutEdit::Delete { layout, onto, again } => {
                let found = layout_again(&deck, layout, "target")?;
                if let Some(onto) = onto {
                    layout_again(&deck, onto, "reassign_to")?;
                }
                let using = deletable(&deck, &found, onto, again)?;
                let master = found.master.clone().unwrap_or_default();
                working.depends_on(&master);
                let moving: Vec<&str> = using.iter().map(|s| s.part.as_str()).collect();
                for slide in &moving {
                    working.depends_on(slide);
                }
                let moved: Vec<String> = using.iter().map(|s| format!("s:{}", s.id)).collect();
                out.insert("moved".into(), Value::from(moved));
                let released = without_layout(&package, &master, layout, &moving, onto).map_err(failed)?;
                // what only the layout used goes: decided from every relationship to each
                working.depends_on_references(&released.read, &released.unreferenced);
                working.depends_on_names(&released.extensions);
                released.package
            }
        };
        working.adopt(&after)?;
        let deck = working.deck_now()?;
        let listed: Vec<Value> = layouts(&deck)?
            .iter()
            .map(|l| {
                let slides = deck
                    .slides()
                    .iter()
                    .filter(|s| s.layout.as_deref() == Some(l.part.as_str()))
                    .count();
                json!({"id": l.key.to_string(), "name": l.name, "slides": slides})
            })
            .collect();
        out.insert("layouts".into(), Value::Array(listed));
        Ok(Value::Object(out))
    }
}

/// The master `part` a call chose, found again on `deck`, the version a prepare runs on.
///
/// # Errors
/// `not_found` where it is gone since the call read the deck.
fn master_again(deck: &Deck, part: &str) -> Result<(), ToolError> {
    if deck.masters().map_err(|e| internal(&e))?.iter().any(|m| m.part == part) {
        return Ok(());
    }
    let message = format!("the master {} was removed since the call read the deck", repr_str(part));
    Err(ToolError::refusal(Refusal::NotFound, message, WayOut::one(Value::from("describe"))).at("target"))
}
