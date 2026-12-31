//! Owns: `ppt_edit_master`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ArgEnum, IntOrStr, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMasterAction {
    SetPrompt,
    SetFooter,
    AddLayout,
    DuplicateLayout,
    RenameLayout,
    DeleteLayout,
    AddPlaceholder,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMasterType {
    Body,
    Content,
    Pic,
    Title,
}

/// `ppt_edit_master`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_edit_master",
    description = include_str!("edit_master.md"),
    group = "ppt_slides",
    mutates
)]
pub struct EditMaster {
    /// Document id.
    pub doc: String,
    /// What to do.
    pub action: EditMasterAction,
    /// set_prompt: the layout placeholder, L2.3. Layout actions: the layout, L2 or its name (add_layout: the one to follow; add_placeholder: or L2.7 to add to slides).
    #[arg(refs)]
    pub target: Option<String>,
    /// set_prompt: the prompt, \n for the next level. set_footer: the footer; empty: none. Other actions: the name.
    #[arg(facts)]
    pub text: Option<String>,
    /// add_placeholder.
    #[arg(rename = "type")]
    pub type_: Option<EditMasterType>,
    /// add_placeholder: points.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    /// delete_layout: the layout its slides move to.
    pub reassign_to: Option<String>,
    /// set_footer. Default true.
    pub slide_number: Option<bool>,
    /// set_footer: auto (updates), fixed text, or leave out for none.
    pub date: Option<String>,
    /// set_footer: only these slides (Apply), numbers or ids (s:256). Default all (Apply to All: masters and layouts too). add_placeholder: also add it to these.
    #[arg(refs)]
    pub slides: Option<Vec<IntOrStr<1>>>,
    /// set_footer. Default false.
    pub on_title_slide: Option<bool>,
}
