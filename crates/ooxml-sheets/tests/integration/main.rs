//! ooxml-sheets' integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod address;
mod addresses;
mod calculated;
mod cell_formats;
mod clock;
mod filter_excel;
mod names;
mod regions;
mod scan_streamed;
mod source;
mod stored;
mod structure;
mod subtotals;
mod tables;
mod widths;
mod workbook;
mod write;
mod write_formats;
mod write_held;
mod write_locks;
mod write_shape;
mod write_strings;
