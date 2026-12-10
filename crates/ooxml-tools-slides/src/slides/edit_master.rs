//! Owns: `ppt_edit_master` (pptx-agent 0.1.27's, its `tools/slides.py`): a layout
//! placeholder's prompt (`set_prompt`, [`prompt`]), Insert > Header & Footer (`set_footer`,
//! [`footer`]) and a layout's new placeholder or its copies on slides (`add_placeholder`,
//! [`placeholder`]) and the layouts themselves (`add_layout`, `duplicate_layout`,
//! `rename_layout`, `delete_layout`, [`layouts`]), each with 0.1's reply and refusals.
//!
//! Must not: write a new placeholder's XML (`ooxml_slides::new_shapes::placeholder`), or change
//! the deck but through the call's editor.

use crate::args::{EditMaster, EditMasterAction};
use crate::call::DeckCall;
use ooxml_tools::{Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::view::{child, elements, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};

mod footer;
mod layouts;
mod placeholder;
mod prompt;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:edit_master";

/// `ppt_edit_master`.
#[must_use]
pub fn edit_master(args: &EditMaster, call: &DeckCall<'_>) -> ToolResult<Value> {
    let result = match args.action {
        EditMasterAction::SetPrompt => prompt::set_prompt(args, call),
        EditMasterAction::SetFooter => footer::set_footer(args, call),
        EditMasterAction::AddPlaceholder => placeholder::add_placeholder(args, call),
        EditMasterAction::AddLayout => layouts::add_layout(args, call),
        EditMasterAction::DuplicateLayout => layouts::duplicate_layout(args, call),
        EditMasterAction::RenameLayout => layouts::rename_layout(args, call),
        EditMasterAction::DeleteLayout => layouts::delete_layout(args, call),
    };
    match result {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

/// A shape's `p:ph` (0.1's `_ph_node`, `inherit.placeholder_of`).
fn placeholder_of(shape: &Element) -> Option<&Element> {
    let non_visual = elements(shape).find(|e| local(e).starts_with("nv"))?;
    child(non_visual, "nvPr").and_then(|n| child(n, "ph"))
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}

/// 0.1's `invalid_arguments` refusal `message` (at `field`, where 0.1 names one), its way out
/// the call made again with `fill` set to `example` for the caller to replace (rule 2).
pub(super) fn refused(
    call: &DeckCall<'_>,
    message: String,
    field: Option<&str>,
    fill: &str,
    example: Value,
) -> ToolError {
    Again {
        tool: call.tool,
        arguments: call.arguments,
    }
    .refused(message, field, fill, example)
}

/// The call, as a refusal's way out makes it again: what an edit keeps of it to refuse in
/// its prepare as the call refuses.
#[derive(Clone, Copy)]
pub(super) struct Again<'a> {
    pub tool: &'a str,
    pub arguments: &'a Map<String, Value>,
}

impl Again<'_> {
    /// As [`refused`].
    pub(super) fn refused(self, message: String, field: Option<&str>, fill: &str, example: Value) -> ToolError {
        let mut arguments = self.arguments.clone();
        arguments.insert(fill.to_owned(), example);
        let retry = TryCall {
            tool: self.tool.to_owned(),
            arguments,
            fill: vec![fill.to_owned()],
        };
        let error = ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(retry));
        match field {
            Some(field) => error.at(field),
            None => error,
        }
    }
}
