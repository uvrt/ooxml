//! Owns: `ppt_follow_sample`'s definition (pptx-agent 0.1.27's, with `take` and `was` added).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, IntOrStr, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowSampleRemove {
    Auto,
    All,
    None,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowSampleReport {
    All,
    Actionable,
}

/// `ppt_follow_sample`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_follow_sample",
    description = include_str!("follow_sample.md"),
    group = "ppt_slides",
    mutates,
    documents("doc", "sample_doc")
)]
pub struct FollowSample {
    /// Document id: the copies' deck.
    pub doc: String,
    /// The sample slide, s:300 or $ref.
    #[arg(refs)]
    pub sample: IntOrStr<1>,
    /// Default every slide made from it (its layout, its shapes' ids and names).
    #[arg(refs)]
    pub copies: Option<Vec<IntOrStr<1>>>,
    /// The sample's deck when another, d2.
    pub sample_doc: Option<String>,
    /// The slide of the sample's deck the copies were made from, s:256, if sample is a revision
    /// not made by ppt_manage_slides duplicate.
    #[arg(refs)]
    pub was: Option<IntOrStr<1>>,
    /// Report only, change nothing.
    pub preview: Option<bool>,
    /// Copy shapes the sample lacks: auto (those most copies have) deleted, all, or none.
    #[arg(value_alias("", "auto"))]
    pub remove: Option<FollowSampleRemove>,
    /// Sample shapes, 258.4, whose box, colours and text format all copies take, their own too.
    #[arg(refs)]
    pub take: Option<Vec<String>>,
    /// actionable: not_followed without kind own.
    #[arg(value_alias("", "all"))]
    pub report: Option<FollowSampleReport>,
}
