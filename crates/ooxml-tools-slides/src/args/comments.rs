//! Owns: `ppt_comments`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, IntOrStr, ReadsWhen, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentsAction {
    List,
    Add,
    Reply,
    Resolve,
    Reopen,
    Edit,
    Delete,
}

/// Part of `ppt_comments`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct CommentsItem {
    /// add: the slide (s:256) or shape (256.5) it is on.
    #[arg(refs)]
    pub target: Option<String>,
    /// The comment (c:...), except for add.
    #[arg(refs)]
    pub comment: Option<String>,
    /// add, reply, edit: the text; \n between paragraphs.
    #[arg(facts)]
    pub text: Option<String>,
    /// reply: also resolve the thread.
    pub resolve: Option<bool>,
    /// add, reply: ref name for the new comment.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
}

/// `ppt_comments`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_comments",
    description = include_str!("comments.md"),
    group = "ppt_review",
    mutates
)]
pub struct Comments {
    /// Document id.
    pub doc: String,
    /// What to do.
    pub action: CommentsAction,
    /// The comments to act on (not list).
    pub items: Option<Vec<CommentsItem>>,
    /// add, reply: the author's name.
    pub author: Option<String>,
    /// list: only these slides, numbers or ids (s:256). Default all.
    #[arg(refs)]
    pub slides: Option<Vec<IntOrStr<1>>>,
    /// list: only unresolved threads.
    pub open_only: Option<bool>,
    /// next_cursor of the previous page.
    pub cursor: Option<String>,
}

/// Its `list` calls only read.
impl ReadsWhen for Comments {
    fn reads(&self) -> bool {
        self.action == CommentsAction::List
    }
}
