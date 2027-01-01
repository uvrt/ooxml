//! Owns: `ppt_set_theme` (0.1's `ppt_set_theme`, `Theme.set_colors` and `Theme.set_fonts`):
//! the deck's theme (its first master's) given new colours -- a slot, or the colour map's name
//! for one (`tx2`, `bg1`...), to `#RRGGBB` -- and new major and minor fonts, in one step; the
//! reply is the theme after, with its colour roles; and the default size and font of new
//! text boxes and shapes (`default_text`), in every master's theme, with how many masters
//! have it now; a table style made, changed or made the default (`table_style`); and named looks for shapes
//! made or changed, with the shapes that have them (`looks`), and which of them new shapes get (`default_shape`).
//!
//! Must not: write the theme's XML (`ooxml_slides::theme_change`, `default_text`), or read the
//! roles but as `Deck::design` reads them, or know a table style (`super::table_style`) or a look (`super::looks`, `super::default_shape`).

use super::edit_master::{refused, Again};
use super::{default_shape, looks, table_style};
use crate::args::{SetTheme, SetThemeColors, SetThemeDefaultText};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::looks::defined::beneath;
use crate::read::compact::number;
use ooxml_base::pyfmt::repr_str;
use ooxml_colour::effective_colour_map;
use ooxml_drawingml::text_format::py_round;
use ooxml_slides::default_text::{with_default_text, DefaultTextChange, THEME_BODY};
use ooxml_slides::theme_change::{with_colours, with_fonts};
use ooxml_slides::Deck;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, WayOut};
use ooxml_tools_pictures::PictureInputs;
use serde_json::{json, Map, Value};
use std::sync::Arc;

const WHERE: &str = "tools-slides:set_theme";
/// The colour map's names a slide usually spells for a slot.
const MAPPED: [&str; 4] = ["bg1", "tx1", "bg2", "tx2"];

/// `ppt_set_theme`.
#[must_use]
pub fn set_theme(args: &SetTheme, call: &DeckCall<'_>) -> ToolResult {
    match theme_set(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn theme_set(args: &SetTheme, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let colours = args.colors.as_deref().unwrap_or_default();
    let (major, minor) = args
        .fonts
        .as_ref()
        .map_or((None, None), |f| (f.major.as_deref(), f.minor.as_deref()));
    let default_text = args
        .default_text
        .as_ref()
        .map(|given| default_change(given, call))
        .transpose()?
        .flatten();
    let themed = !colours.is_empty() || major.is_some() || minor.is_some();
    let again = Again {
        tool: call.tool,
        arguments: call.arguments,
    };
    let style = args.table_style.as_ref();
    let style = style.map(|given| table_style::Given::read(given, again)).transpose()?;
    let named = args.looks.as_deref().filter(|looks| !looks.is_empty());
    let named = named.map(|given| looks::Given::read(given, again)).transpose()?;
    let shape = args.default_shape.as_deref();
    if !themed && default_text.is_none() && style.is_none() && named.is_none() && shape.is_none() {
        let example = json!([{"slot": "accent1", "hex": "#1F4E79"}]);
        return Err(refused(
            call,
            "give colors, fonts, default_text, table_style, looks or default_shape".to_owned(),
            Some("colors"),
            "colors",
            example,
        ));
    }
    let slots = slots(colours, call)?;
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
        default_text: default_text.as_ref(),
        style: style.as_ref(),
        looks: named.as_ref(),
        pictures: call.pictures,
        shape,
    };
    let mut out = call.editor()?.run(&edit)?.out;
    if let (Some(given), Some(reply)) = (&args.default_text, out.as_object_mut()) {
        if let Some(masters) = reply.remove(MASTERS) {
            reply.insert("default_text".to_owned(), default_said(given, masters));
        }
    }
    let of_theme = themed || default_text.is_some();
    let mut done = Done::new("Set the theme");
    if of_theme {
        done.changed.push("theme".to_owned());
    }
    if themed {
        // 0.1's `call.touch` of every slide: its checks measure them all (a default for new
        // text changes nothing on them)
        done.checked = deck.slides().iter().map(|s| format!("s:{}", s.id)).collect();
    }
    if style.is_some() {
        table_style::said(&mut out, &mut done, of_theme);
    }
    if named.is_some() {
        looks::said(&mut out, &mut done, of_theme || style.is_some());
    }
    default_shape::said(&mut out, &mut done, of_theme || style.is_some() || named.is_some());
    done.data = Some(out.into());
    Ok(done)
}

/// Each colour given: its slot, or the colour map's name for one, and its `RRGGBB`.
///
/// # Errors
/// A colour that is not RGB.
fn slots(colours: &[SetThemeColors], call: &DeckCall<'_>) -> Result<Vec<(String, String)>, ToolError> {
    let read = |entry: &SetThemeColors| {
        let name = entry.slot.as_str();
        let Some(rgb) = rgb(&entry.hex) else {
            let message = format!("{name}: a theme colour is RGB, '#RRGGBB', not {}", repr_str(&entry.hex));
            let example = json!([{"slot": name, "hex": "#1F4E79"}]);
            return Err(refused(call, message, None, "colors", example));
        };
        Ok((name.to_owned(), rgb))
    };
    colours.iter().map(read).collect()
}

/// What `given` changes of the default; `None` where it says nothing.
///
/// # Errors
/// A size between 0 and 1 pt.
fn default_change(given: &SetThemeDefaultText, call: &DeckCall<'_>) -> Result<Option<DefaultTextChange>, ToolError> {
    if let Some(size) = given.size.filter(|s| *s != 0.0 && *s < 1.0) {
        let message = format!("size {size} is below 1 pt; give points from 1 to 400, or 0 to remove the default size");
        let example = match &given.font {
            Some(font) => json!({"font": font, "size": 12}),
            None => json!({"size": 12}),
        };
        return Err(refused(call, message, None, "default_text", example));
    }
    let font = given.font.as_deref().map(str::trim).filter(|f| !f.is_empty());
    let change = DefaultTextChange {
        // (at most 400 pt)
        size: given
            .size
            .map(|size| i32::try_from(py_round(size * 100.0)).ok().filter(|sz| *sz != 0)),
        face: font.map(|font| match font.to_ascii_lowercase().as_str() {
            "none" => None,
            "theme" => Some(THEME_BODY.to_owned()),
            _ => Some(font.to_owned()),
        }),
    };
    Ok((change != DefaultTextChange::default()).then_some(change))
}

/// The reply's `default_text`: what was given, and how many masters have it.
fn default_said(given: &SetThemeDefaultText, masters: Value) -> Value {
    let mut said = Map::new();
    if let Some(font) = given.font.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        said.insert("font".to_owned(), Value::from(font));
    }
    if let Some(size) = given.size {
        said.insert("size".to_owned(), number(size));
    }
    said.insert("masters".to_owned(), masters);
    Value::Object(said)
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

/// Where the edit says how many masters its default text is in.
const MASTERS: &str = "default_text_masters";

/// The edit: the theme part's colours and fonts, every master's default text, a table style, and
/// the looks.
struct ThemeEdit<'a> {
    /// Each colour as the call names it -- a slot, or the colour map's name for one --
    /// with its hex: the theme, and the slot a name maps to, found by each prepare on the
    /// version it runs on.
    colours: &'a [(String, String)],
    major: Option<&'a str>,
    minor: Option<&'a str>,
    default_text: Option<&'a DefaultTextChange>,
    style: Option<&'a table_style::Given<'a>>,
    looks: Option<&'a looks::Given<'a>>,
    /// What an icon that follows its look is drawn with.
    pictures: PictureInputs<'a>,
    /// The name of the look new shapes get, or none.
    shape: Option<&'a str>,
}

impl DeckEdit for ThemeEdit<'_> {
    /// A look reads which shapes each slide, layout and master holds, and those that have it; the rest
    /// of the edit reads the theme, the master (whole) and the table styles.
    fn reads_shapes_only(&self) -> bool {
        self.looks.is_some()
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // a table style or a look alone leaves the theme's colours, fonts and defaults
        let of_theme = !self.colours.is_empty() || self.major.is_some() || self.minor.is_some();
        let mut reply = match of_theme || self.default_text.is_some() {
            true => self.theme(working)?,
            false => json!({}),
        };
        if let (Some(style), Some(reply)) = (self.style, reply.as_object_mut()) {
            reply.insert(table_style::KEY.to_owned(), style.write(working)?);
        }
        // (last: a hex becomes the theme colour it is once the colours are set)
        let (looks, default) = match self.looks {
            Some(looks) => {
                let (looks, default) = looks.write(working, self.shape, self.pictures)?;
                (Some(looks), default)
            }
            None if self.shape.is_some() => (None, default_shape::alone(working, self.shape)?),
            None => (None, None),
        };
        for (key, said) in [(looks::KEY, looks), (default_shape::KEY, default)] {
            if let (Some(said), Some(reply)) = (said, reply.as_object_mut()) {
                reply.insert(key.to_owned(), said);
            }
        }
        Ok(reply)
    }
}

impl ThemeEdit<'_> {
    /// The colours, fonts and default text set; the theme after.
    fn theme(&self, working: &mut Working) -> Result<Value, ToolError> {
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
        let masters = self
            .default_text
            .map(|change| default_text_set(working, change))
            .transpose()?;
        let mut reply = theme_reply(&working.deck_now()?)?;
        if let (Some(masters), Some(reply)) = (masters, reply.as_object_mut()) {
            reply.insert(MASTERS.to_owned(), Value::from(masters));
        }
        Ok(reply)
    }
}

/// `change` made once in each theme the deck's masters are drawn with; how many masters
/// follow one (two may share it).
fn default_text_set(working: &mut Working, change: &DefaultTextChange) -> Result<usize, ToolError> {
    let deck = working.deck();
    let themes: Vec<String> = deck
        .masters()
        .map_err(|e| internal(&e))?
        .iter()
        .filter_map(|master| deck.theme_of(&master.part).map(str::to_owned))
        .collect();
    let mut written: Vec<&str> = Vec::new();
    for theme in &themes {
        if written.contains(&theme.as_str()) {
            continue;
        }
        written.push(theme);
        let tree = working.tree(theme)?;
        let root = beneath(tree.root(), |theme| with_default_text(theme, change))?;
        working.put(theme, tree.with_root(Arc::new(root)));
    }
    Ok(themes.len())
}

fn invalid(message: String) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("describe")))
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}
