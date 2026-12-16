//! ooxml-store's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).
//! tests/loom.rs stays its own program: it builds only with RUSTFLAGS="--cfg loom".

mod common;
mod items;

mod carry;
mod changes;
mod created;
mod foreign;
mod held;
mod history;
mod kept;
mod merges;
mod numbers;
mod op_txn;
mod pinned;
mod predicate;
mod rebase;
mod refusals;
mod serial_replay;
mod undo_writes;
