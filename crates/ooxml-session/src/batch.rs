//! Owns: `read_batch`'s definition (today's, ooxml-edit's `read_batch`), which the registry
//! serves beside the formats' tools, and its reply budget's default
//! (`Limits.max_read_batch_chars`).
//!
//! Must not: run a batch. `read_batch` has one implementation, the host's (`ooxml-host`'s
//! `read_batch`): each op through the host's pipeline, a changing op refused with the way
//! out to `batch`.

use ooxml_tools::ToolArgs;
use serde_json::{Map, Value};

/// One reading call of a batch.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct ReadOp {
    // No description: today's definition gives the op's tool none.
    pub(crate) tool: String,
    /// That tool's arguments.
    pub(crate) arguments: Map<String, Value>,
}

/// `read_batch`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "read_batch",
    description = include_str!("read_batch.md"),
    documents(),
    strict = false,
    batchable = false
)]
pub struct ReadBatch {
    /// The reading calls, at most {max_batch_ops}.
    #[arg(min_items = 1)]
    pub ops: Vec<ReadOp>,
}

/// The tool's name.
pub const READ_BATCH: &str = "read_batch";

/// The batch's reply budget, as `Limits.max_read_batch_chars`.
pub const MAX_READ_BATCH_CHARS: usize = 96_000;
