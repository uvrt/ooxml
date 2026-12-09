//! Owns: the deck tools' registration ([`register`]), in the order pptx-agent offers them,
//! each with the handler it has today: the refusal of a tool not ported yet
//! ([`crate::not_supported`]). A port replaces a tool's handler here.
//!
//! Must not: hold a tool's logic.

use crate::args::{
    AddConnector, AddPicture, AddShape, AddSlide, AddTable, Arrange, Comments, CompareSlides, DesignFacts, DraftSlides,
    EditMaster, EditTable, FollowSample, FormatText, ManageSlides, ReadSlides, SetShape, SetText, SetTheme,
};
use crate::call::{not_supported, DeckCall, Slides};
use ooxml_base::Cancel;
use ooxml_tools::{Done, Registrar, ToolError, ToolResult};
use ooxml_tools_chart::EditChart;
use ooxml_tools_shared::{
    Check, Describe, EditSmartArt, FindText, Render, ReplaceText, SaveDocument, SetProperties, StyleByValue,
};
use serde_json::Value;

/// A reading tool not ported yet: refused, nothing read.
fn waiting_read<T>(_: &T, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    Err(not_supported(call))
}

/// An editing tool (or call) not ported yet: refused, nothing changed.
fn waiting_edit<T>(_: &T, call: &DeckCall<'_>) -> ToolResult<Value> {
    ToolResult::failed(not_supported(call))
}

/// Every deck tool, in the order pptx-agent offers them (the session's own -- `open_document`,
/// `undo`, `batch`, `read_batch`... -- are the host's).
pub fn register(r: &mut impl Registrar<Slides>) {
    r.read::<SaveDocument>(crate::save_document::save_document);
    r.read::<FindText>(crate::read::find_text::find_text);
    r.edit::<ReplaceText>(crate::text::replace_text::replace_text);
    r.read::<Render>(crate::render::render);
    r.read::<Check>(crate::check::check);
    r.edit::<SetProperties>(crate::set_properties::set_properties);
    r.read::<Describe>(crate::read::describe::describe);
    r.read::<ReadSlides>(crate::read::read_slides::read_slides);
    r.edit::<SetText>(crate::text::set_text);
    r.edit::<SetShape>(crate::shapes::set_shape);
    r.edit::<FormatText>(crate::text::format_text::format_text);
    r.reading_edit::<AddShape>(crate::shapes::measure, crate::shapes::add_shape);
    r.edit::<AddConnector>(crate::shapes::add_connector);
    r.edit::<Arrange>(crate::shapes::arrange);
    r.edit::<AddPicture>(crate::shapes::add_picture);
    r.reading_edit::<AddTable>(crate::tables::measure_table, crate::tables::add_table);
    r.edit::<EditTable>(crate::tables::edit_table);
    r.edit::<AddSlide>(crate::slides::add_slide);
    r.edit::<DraftSlides>(crate::slides::draft_slides);
    r.edit::<ManageSlides>(crate::slides::manage_slides);
    r.edit::<SetTheme>(crate::slides::set_theme);
    r.edit::<EditMaster>(crate::slides::edit_master);
    r.edit::<FollowSample>(crate::slides::follow_sample::follow_sample);
    r.reading_edit::<EditChart>(crate::charts::edit_chart_read, crate::charts::edit_chart);
    r.edit::<EditSmartArt>(crate::smartart::edit_smartart);
    r.read::<DesignFacts>(crate::read::design_facts::design_facts);
    r.read::<CompareSlides>(crate::compare_slides::compare_slides);
    r.reading_edit::<Comments>(crate::review::list, crate::review::comments);
    r.reading_edit::<StyleByValue>(waiting_read, waiting_edit);
}
