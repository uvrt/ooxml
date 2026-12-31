//! Owns: `edit_smartart`'s definition (ooxml-edit's shared `edit_smartart`, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

/// What `edit_smartart` does.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartArtAction {
    /// A node's text.
    SetText,
    /// A node after another.
    AddNode,
    /// Remove a node.
    RemoveNode,
    /// A node under another.
    AddChild,
}

/// `edit_smartart`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(
    name = "edit_smartart",
    description = include_str!("edit_smartart.md"),
    group = "shared_misc",
    mutates
)]
pub struct EditSmartArt {
    /// Document id.
    pub doc: String,
    /// Address as a read tool printed it, or $ref.
    #[arg(refs)]
    pub target: String,
    /// What to do.
    pub action: SmartArtAction,
    /// Node number from 0 (add_child: the parent).
    #[arg(minimum = 0)]
    pub node: Option<i64>,
    /// The node's text.
    #[arg(facts)]
    pub text: Option<String>,
}
