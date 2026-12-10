//! Owns: `ppt_set_theme` (0.1's `ppt_set_theme`, `Theme.set_colors` and `Theme.set_fonts`):
//! the deck's theme (its first master's) given new colours -- a slot, or the colour map's name
//! for one (`tx2`, `bg1`...), to `#RRGGBB` -- and new major and minor fonts, in one step; the
//! reply is the theme after, with its colour roles.
//!
//! Must not: write the theme's XML (`ooxml_slides::theme_change`), or read the roles but as
//! `Deck::design` reads them.

use super::edit_master::refused;
use crate::args::SetTheme;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use ooxml_base::pyfmt::repr_str;
use ooxml_colour::effective_colour_map;
use ooxml_slides::theme_change::{with_colours, with_fonts};
use ooxml_slides::Deck;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const WHERE: &str = "tools-slides:set_theme";
/// The colour map's names a slide usually spells for a slot.
const MAPPED: [&str; 4] = ["bg1", "tx1", "bg2", "tx2"];

/// `ppt_set_theme`.
#[must_use]
pub fn set_theme(args: &SetTheme, call: &DeckCall<'_>) -> ToolResult<Value> {
    match theme_set(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn theme_set(args: &SetTheme, call: &DeckCall<'_>) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    let colours = args.colors.as_deref().unwrap_or_default();
    let (major, minor) = args
        .fonts
        .as_ref()
        .map_or((None, None), |f| (f.major.as_deref(), f.minor.as_deref()));
    if colours.is_empty() && major.is_none() && minor.is_none() {
        let example = json!([{"slot": "accent1", "hex": "#1F4E79"}]);
        return Err(refused(
            call,
            "give colors or fonts".to_owned(),
            Some("colors"),
            "colors",
            example,
        ));
    }
    let mut slots = Vec::new();
    for entry in colours {
        let name = entry.slot.as_str();
        let Some(rgb) = rgb(&entry.hex) else {
            let message = format!("{name}: a theme colour is RGB, '#RRGGBB', not {}", repr_str(&entry.hex));
            let example = json!([{"slot": name, "hex": "#1F4E79"}]);
            return Err(refused(call, message, None, "colors", example));
        };
        slots.push((name.to_owned(), rgb));
    }
    let face = |f: Option<&str>| -> Result<Option<String>, ToolError> {
        match f.map(str::trim) {
            Some("") => Err(refused(
                call,
                "a typeface is a name, like 'Arial'".to_owned(),
                None,
                "fonts",
                json!({"major": "Arial"}),
            )),
            other => Ok(other.map(str::to_owned)),
        }
    };
    let (major, minor) = (face(major)?, face(minor)?);
    let edit = ThemeEdit {
        colours: &slots,
        major: major.as_deref(),
        minor: minor.as_deref(),
    };
    let out = call.editor()?.run(&edit)?.out;
    let mut done = Done::new("Set the theme");
    done.changed.push("theme".to_owned());
    // 0.1's `call.touch` of every slide: its checks measure them all
    done.checked = deck.slides().iter().map(|s| format!("s:{}", s.id)).collect();
    done.data = Some(out);
    Ok(done)
}

/// `RRGGBB` upper-cased, of `#RRGGBB` or `RRGGBB` (spaces around it allowed).
fn rgb(given: &str) -> Option<String> {
    let hex = given.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_ascii_uppercase())
}

/// The theme after: its colours, fonts and roles, as 0.1's reply gives them.
fn theme_reply(deck: &Deck) -> Result<Value, ToolError> {
    let design = deck.design().map_err(|e| internal(&e))?;
    let colours: Map<String, Value> = design
        .colours
        .iter()
        .map(|(name, hex)| ((*name).to_owned(), Value::from(hex.as_str())))
        .collect();
    let roles: Map<String, Value> = design
        .roles
        .iter()
        .map(|(role, slot)| ((*role).to_owned(), Value::from(*slot)))
        .collect();
    Ok(json!({"colors": colours, "fonts": {"major": design.fonts.0, "minor": design.fonts.1}, "roles": roles}))
}

/// The edit: the theme part's colours and fonts.
struct ThemeEdit<'a> {
    /// Each colour as the call names it -- a slot, or the colour map's name for one --
    /// with its hex: the theme, and the slot a name maps to, found by each prepare on the
    /// version it runs on.
    colours: &'a [(String, String)],
    major: Option<&'a str>,
    minor: Option<&'a str>,
}

impl DeckEdit for ThemeEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let deck = working.deck();
        let master = deck.masters().map_err(|e| internal(&e))?.into_iter().next();
        let theme = master
            .as_ref()
            .and_then(|m| deck.theme_of(&m.part))
            .ok_or_else(|| internal(&"the deck has no theme"))?
            .to_owned();
        let colour_map = match &master {
            Some(m) => deck.master(&m.part).map_err(|e| internal(&e))?,
            None => None,
        };
        let map = effective_colour_map(&[colour_map.as_ref().and_then(|m| m.colour_map.as_ref())]);
        if let Some(master) = &master {
            // (the slots the names map to are the master's colour map's)
            working.depends_on(&master.part);
        }
        let tree = working.tree(&theme)?;
        let mut root = (**tree.root()).clone();
        if !self.colours.is_empty() {
            let colours: Vec<(&str, String)> = self
                .colours
                .iter()
                .map(|(name, hex)| {
                    let slot = if MAPPED.contains(&name.as_str()) {
                        map.get(name.as_str()).map_or(name.as_str(), String::as_str)
                    } else {
                        name.as_str()
                    };
                    (slot, hex.clone())
                })
                .collect();
            root = with_colours(&root, &colours).map_err(invalid)?;
        }
        if self.major.is_some() || self.minor.is_some() {
            root = with_fonts(&root, self.major, self.minor).map_err(invalid)?;
        }
        working.put(&theme, tree.with_root(Arc::new(root)));
        theme_reply(&working.deck_now()?)
    }
}

fn invalid(message: String) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("describe")))
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}
