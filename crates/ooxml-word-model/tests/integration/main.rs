//! ooxml-word-model's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).

mod support;

mod accepted;
mod big_doc;
mod block_index;
mod block_keys;
mod changes;
mod identity;
mod list_levels;
mod markdown_blocks;
mod marks;
mod model;
mod origins;
mod relationships;
mod stamped_ids;
mod stamped_open;
mod story_paths;
mod stream;
mod stream_bench;
mod stream_diff;
mod stream_doc;
mod stream_supply;
