//! Owns: `set_properties` on a deck (pptx-agent 0.1's): its title and author (the core
//! properties) and its default text language, in one step; each one already so changes
//! nothing; a subject refused (a deck has none here). The reply is the three after.
//!
//! `clear: true` (round 61: uploaded decks made neutral samples) first takes out every
//! property that names the deck's people or origin ([`without_properties`]: the core
//! properties, last modifier included; company, manager, hyperlink base, template; custom
//! properties, custom XML data, revision information, the thumbnail), in the same step, then
//! sets what the call gives; the reply lists what it cleared (`cleared`), a note where
//! nothing was there. A call, not a save option: the deck read and undone is the deck saved.
//!
//! Must not: write the parts (`ooxml_slides::properties`).

use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::properties::{core_text, with_core, with_language, without_properties};
use ooxml_tools::news::News;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_shared::SetProperties;
use serde_json::{json, Value};

const WHERE: &str = "tools-slides:set_properties";
/// What a deck's `set_properties` sets.
const SETS: [&str; 3] = ["title", "author", "language"];

/// `set_properties`.
#[must_use]
pub fn set_properties(args: &SetProperties, call: &DeckCall<'_>) -> ToolResult {
    match properties_set(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn properties_set(args: &SetProperties, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    if let Some(field) = args.workbook_only() {
        let message = format!("{field} is for workbooks; a deck's set_properties sets title, author or language");
        let way_out = WayOut::call(retry(call, field, None));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field));
    }
    if args.subject.is_some() {
        let message = "a deck has no subject property here; set title, author or language";
        let way_out = WayOut::names(SETS).unwrap_or_else(|| WayOut::call(retry(call, "subject", None)));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("subject"));
    }
    let language = args.language.as_deref().map(str::trim);
    if language == Some("") {
        let message = "a language is a tag like 'en-US'";
        let way_out = WayOut::call(retry(call, "language", Some("en-US")));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out));
    }
    let clear = args.clear == Some(true);
    let edit = PropertiesEdit {
        title: args.title.as_deref(),
        author: args.author.as_deref(),
        language,
        fallback: call.language,
        clear,
    };
    let out = call.editor()?.run(&edit)?.out;
    let mut done = Done::new("Set the deck's properties");
    done.changed.push(call.doc.to_owned());
    if clear && out.get("cleared").and_then(Value::as_array).is_some_and(Vec::is_empty) {
        done.warnings
            .push("clear: the deck had no properties naming people or origin; nothing was cleared".to_owned());
    }
    done.news = Some(News::default().of(&out, &["cleared"]).into());
    done.data = Some(out.into());
    Ok(done)
}

/// The call again with `field` given `value` (or taken out).
fn retry(call: &DeckCall<'_>, field: &str, value: Option<&str>) -> TryCall {
    let mut arguments = call.arguments.clone();
    arguments.remove(field);
    let mut fill = Vec::new();
    if let Some(value) = value {
        arguments.insert(field.to_owned(), Value::from(value));
        fill.push(field.to_owned());
    }
    TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill,
    }
}

/// The edit: each property given that differs.
struct PropertiesEdit<'a> {
    title: Option<&'a str>,
    author: Option<&'a str>,
    language: Option<&'a str>,
    /// The language where the deck states none (the call's locale's).
    fallback: &'a str,
    /// Whether every property naming people or origin goes first.
    clear: bool,
}

impl DeckEdit for PropertiesEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        let mut package = working.package_now()?;
        let presentation = working.deck().presentation().to_owned();
        let mut cleared = Vec::new();
        if self.clear {
            let gone = without_properties(&package, &presentation).map_err(|e| internal(&e))?;
            for part in &gone.read {
                working.depends_on(part);
            }
            for released in &gone.released {
                working.depends_on_references(&released.read, &released.unreferenced);
                working.depends_on_names(&released.extensions);
            }
            package = gone.package;
            cleared = gone.cleared;
        }
        for (tag, value) in [("dc:title", self.title), ("dc:creator", self.author)] {
            let Some(value) = value else {
                continue;
            };
            if core_text(&package, tag).map_err(|e| internal(&e))?.as_deref() != Some(value) {
                package = with_core(&package, &[(tag, Some(value))]).map_err(|e| internal(&e))?;
            }
        }
        if let Some(language) = self.language {
            package = with_language(&package, &presentation, language).map_err(|e| internal(&e))?;
        }
        working.adopt(&package)?;
        let text = |tag| core_text(&package, tag).map_err(|e| internal(&e));
        let mut out = json!({
            "title": text("dc:title")?,
            "author": text("dc:creator")?,
            "language": default_language(&package, &presentation, Some(self.fallback)),
        });
        if let (true, Some(map)) = (self.clear, out.as_object_mut()) {
            map.insert("cleared".into(), Value::from(cleared));
        }
        Ok(out)
    }
}
