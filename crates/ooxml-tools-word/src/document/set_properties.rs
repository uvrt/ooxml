//! Owns: `set_properties` (docx-agent's handler of the shared tool): the title, author,
//! language and subject core properties set through the edit core's
//! [`SetCoreProperties`], and the four read back.
//!
//! `clear` is a deck's: refused here, with the call that sets each property instead.
//!
//! Must not: set the dates or the revision (the tool takes none).

use crate::review::{edit_refusal, stopped, Editing};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
pub use ooxml_tools_shared::SetProperties;
use ooxml_word_edit::{core_properties, CoreProperty, SetCoreProperties};
use serde_json::{Map, Value};

/// The tool's properties, by the names it gives them, in its order.
const NAMES: [(&str, CoreProperty); 4] = [
    ("title", CoreProperty::Title),
    ("author", CoreProperty::Author),
    ("language", CoreProperty::Language),
    ("subject", CoreProperty::Subject),
];

/// The properties `args` sets, by name, in the tool's order.
fn given(args: &SetProperties) -> Vec<(&'static str, CoreProperty, String)> {
    let values = [&args.title, &args.author, &args.language, &args.subject];
    NAMES
        .into_iter()
        .zip(values)
        .filter_map(|((name, property), value)| value.as_ref().map(|v| (name, property, v.clone())))
        .collect()
}

/// The call as given.
fn try_call(args: &SetProperties) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(args.doc.as_str()));
    for (name, _, value) in given(args) {
        arguments.insert(name.into(), Value::from(value));
    }
    TryCall {
        tool: "set_properties".to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// `set_properties`: the properties given set as one step (none when each already is),
/// the four read back (`null` for one the document does not set).
#[must_use]
pub fn set_properties(args: &SetProperties, editing: &Editing<'_>) -> ToolResult<Value> {
    match set(args, editing) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn set(args: &SetProperties, editing: &Editing<'_>) -> Result<Done<Value>, ToolError> {
    stopped(editing.cancel)?;
    if args.clear == Some(true) {
        // (a deck's: a document's properties are set one by one)
        let mut without = try_call(args);
        for name in ["title", "author", "subject"] {
            without.arguments.insert(name.into(), Value::from(""));
        }
        without.fill = vec!["title".into(), "author".into(), "subject".into()];
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "clear is for decks; set a document's title, author or subject to \"\" instead",
            WayOut::call(without),
        )
        .at("clear"));
    }
    if let Some(field) = args.workbook_only() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{field} is for workbooks; a document's set_properties sets title, author, subject or language"),
            WayOut::call(try_call(args)),
        )
        .at(field));
    }
    let given = given(args);
    if given.is_empty() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "give a property to set",
            WayOut::names(NAMES.iter().map(|(name, _)| *name)).unwrap_or_else(|| WayOut::call(try_call(args))),
        ));
    }
    let command = SetCoreProperties {
        values: given.iter().map(|(_, p, v)| (*p, v.clone())).collect(),
    };
    let done = editing
        .editor
        .run(editing.caller, &command)
        .map_err(|e| edit_refusal(e, "", try_call(args)))?;
    let now = core_properties(done.version.doc()).map_err(|e| ToolError::internal(e.to_string(), "word:model"))?;
    let mut data = Map::new();
    for (name, property) in NAMES {
        let value = now.iter().find(|(p, _)| *p == property).map(|(_, v)| v.as_str());
        data.insert(name.into(), value.map_or(Value::Null, Value::from));
    }
    let names: Vec<&str> = given.iter().map(|(name, _, _)| *name).collect();
    let mut reply = Done::new(format!("Set {}", names.join(", ")));
    if done.out.changed {
        // docx-agent's `EditResult("properties")`
        reply.changed.push("properties".to_owned());
    }
    reply.data = Some(Value::Object(data));
    Ok(reply)
}

/// Registers `set_properties` (the group's [`super::register`]).
pub(crate) fn register(r: &mut impl ooxml_tools::Registrar<crate::Word>) {
    r.edit::<SetProperties>(set_properties);
}
