//! Owns: what a host holds of the deck tools beside their specs (pptx-agent 0.1.27's `Tool`
//! fields that are not the definition, as data): the roles of their actions, the role a
//! comment reply that resolves its thread needs, the calls of a changing tool that only read,
//! a reviewer's main tools, the fields only some actions take ([`host_facts`]); the names a
//! model writes that the host's reading of names does not settle ([`TOOL_HINTS`]); and
//! `ppt_add_picture` and `ppt_add_svg` with and without the application's asset catalogue
//! ([`picture_with_assets`], [`svg_with_assets`]).
//!
//! Must not: change a definition but those two's for the catalogue, or run a tool.

use ooxml_tools::roles::{HostFacts, Needs, Role};
use ooxml_tools::schema::{Kind, ObjectNode};
use ooxml_tools::ToolSpec;
use serde_json::{Map, Value};

/// The catalogue's search tool for decks, where the application configured one.
pub const FIND_ASSET: &str = "ppt_find_asset";

/// Names a model writes, each with the tool (and action) it means.
pub const TOOL_HINTS: [(&str, &str); 31] = [
    ("ppt_delete_shape", "ppt_arrange delete"),
    ("ppt_delete_picture", "ppt_arrange delete"),
    ("ppt_delete_chart", "ppt_arrange delete"),
    ("ppt_delete_table", "ppt_arrange delete"),
    ("ppt_delete_connector", "ppt_arrange delete"),
    ("ppt_move_shape", "ppt_set_shape"),
    ("ppt_resize_shape", "ppt_set_shape"),
    ("ppt_rotate_shape", "ppt_set_shape"),
    ("ppt_format_shape", "ppt_set_shape"),
    ("ppt_set_fill", "ppt_set_shape"),
    ("ppt_move_picture", "ppt_set_shape"),
    ("ppt_resize_picture", "ppt_set_shape"),
    ("ppt_add_text_box", "ppt_add_shape"),
    ("ppt_add_textbox", "ppt_add_shape"),
    ("ppt_add_text", "ppt_add_shape"),
    ("ppt_add_image", "ppt_add_picture"),
    ("ppt_replace_image", "ppt_add_picture"),
    ("ppt_replace_picture", "ppt_add_picture"),
    ("ppt_add_line", "ppt_add_connector"),
    ("ppt_add_arrow", "ppt_add_connector"),
    ("ppt_set_title", "ppt_set_text"),
    ("ppt_set_slide_title", "ppt_set_text"),
    ("ppt_set_notes", "ppt_set_text"),
    ("ppt_set_speaker_notes", "ppt_set_text"),
    ("ppt_set_font", "ppt_format_text"),
    ("ppt_set_bullets", "ppt_format_text"),
    ("ppt_add_slide_number", "ppt_edit_master set_footer"),
    ("ppt_new_deck", "new_document"),
    ("ppt_new_presentation", "new_document"),
    ("ppt_save", "save_document"),
    ("ppt_save_deck", "save_document"),
];

const REVIEW: Needs = Needs::Role(Role::Review);
const RESOLVE: Needs = Needs::Role(Role::Resolve);

fn action(arguments: &Map<String, Value>) -> Option<&str> {
    arguments.get("action").and_then(Value::as_str)
}

/// A value as Python's `bool` reads it.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `ppt_add_shape`'s and `ppt_add_table`'s calls that only measure: `measure`.
fn measuring(arguments: &Map<String, Value>) -> bool {
    arguments.get("measure").is_some_and(truthy)
}

/// `style_by_value`'s and `ppt_tiles`' calls that only read: a `preview`.
fn previewing(arguments: &Map<String, Value>) -> bool {
    arguments.get("preview").is_some_and(truthy)
}

/// `edit_chart`'s calls that only read: `read`.
fn reading_chart(arguments: &Map<String, Value>) -> bool {
    action(arguments) == Some("read")
}

/// `ppt_comments`' calls that only read: `list`.
fn listing_comments(arguments: &Map<String, Value>) -> bool {
    action(arguments) == Some("list")
}

/// A comment reply that also resolves its thread (an item's `resolve: true`) needs `resolve`.
fn comment_role(arguments: &Map<String, Value>) -> Option<Needs> {
    let resolves = |items: &Vec<Value>| {
        items
            .iter()
            .any(|item| item.as_object().and_then(|i| i.get("resolve")).is_some_and(truthy))
    };
    match (action(arguments), arguments.get("items")) {
        (Some("reply"), Some(Value::Array(items))) if resolves(items) => Some(RESOLVE),
        _ => None,
    }
}

fn roles(pairs: &[(&str, Needs)]) -> Vec<(String, Needs)> {
    pairs.iter().map(|(a, n)| ((*a).to_owned(), *n)).collect()
}

fn fields(pairs: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    pairs
        .iter()
        .map(|(f, actions)| ((*f).to_owned(), actions.iter().map(|a| (*a).to_owned()).collect()))
        .collect()
}

/// What a host holds of each deck tool beside its spec, by tool name.
#[must_use]
pub fn host_facts() -> Vec<(String, HostFacts)> {
    let reads = |reads: fn(&Map<String, Value>) -> bool| HostFacts {
        reads: Some(reads),
        ..HostFacts::default()
    };
    vec![
        ("ppt_add_shape".to_owned(), reads(measuring)),
        ("ppt_add_table".to_owned(), reads(measuring)),
        (
            "ppt_manage_slides".to_owned(),
            HostFacts {
                action_roles: roles(&[("find_by_title", REVIEW)]),
                action_fields: fields(&[
                    (
                        "slide",
                        &[
                            "duplicate",
                            "move",
                            "delete",
                            "delete_empty_placeholders",
                            "set_layout",
                            "import",
                        ],
                    ),
                    ("notes", &["duplicate", "import"]),
                    ("ref", &["duplicate", "import"]),
                    ("to", &["move", "duplicate", "import"]),
                    ("title", &["find_by_title"]),
                    ("layout", &["set_layout", "import"]),
                    ("source_doc", &["import"]),
                ]),
                ..HostFacts::default()
            },
        ),
        (
            "edit_chart".to_owned(),
            HostFacts {
                action_roles: roles(&[("read", REVIEW)]),
                action_fields: fields(&[("orientation", &["add"]), ("connector", &["add"])]),
                reads: Some(reading_chart),
                ..HostFacts::default()
            },
        ),
        (
            "ppt_compare_slides".to_owned(),
            HostFacts {
                review_core: true,
                ..HostFacts::default()
            },
        ),
        (
            "ppt_comments".to_owned(),
            HostFacts {
                action_roles: roles(&[
                    ("list", REVIEW),
                    ("add", REVIEW),
                    ("reply", REVIEW),
                    ("resolve", RESOLVE),
                    ("reopen", RESOLVE),
                    ("delete", RESOLVE),
                    ("edit", Needs::Any),
                ]),
                call_role: Some(comment_role),
                reads: Some(listing_comments),
                review_core: true,
                ..HostFacts::default()
            },
        ),
        ("ppt_tiles".to_owned(), reads(previewing)),
        ("style_by_value".to_owned(), reads(previewing)),
    ]
}

/// `ppt_add_picture`'s definition as the application's catalogue leaves it: with one, the
/// pictures from an image blob or a catalogue asset (`image` or `asset`, one of them); without,
/// from an image blob alone (an item's `image` required, no `asset`).
pub fn picture_with_assets(spec: &mut ToolSpec, assets: bool) {
    if assets {
        spec.description = spec
            .description
            .replacen("from an image blob", "from an image blob or catalogue asset", 1);
        return;
    }
    spec.arguments.remove("asset");
    let items = spec.arguments.property_mut("items").map(|items| &mut items.schema.kind);
    let Some(Kind::Array(items)) = items else { return };
    if let Kind::Object(item) = &mut items.items.kind {
        item.remove("asset");
        let mut properties = item.properties().to_vec();
        for property in &mut properties {
            property.required |= property.name == "image";
        }
        *item = ObjectNode::new(properties);
    }
}

/// `ppt_add_svg`'s definition as the application's catalogue leaves it: with one, its `image` names an
/// asset too.
pub fn svg_with_assets(spec: &mut ToolSpec, assets: bool) {
    if assets {
        let said = &spec.description;
        let said = said.replacen("<image href=\"b1\"", "<image href=\"asset:ID\"", 1);
        spec.description = said.replacen("an image blob,", "an asset of ppt_find_asset or an image blob (b1),", 1);
    }
}

#[cfg(test)]
mod tests;
