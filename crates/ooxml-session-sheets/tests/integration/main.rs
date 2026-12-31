//! A workbook through a session end to end: every workbook xlsx-agent 0.1.43's frozen streams
//! opened, opened again here, summarised as 0.1 summarised it, saved byte for byte and closed;
//! the files 0.1 refused, refused in its words; every tool refused not supported with nothing
//! changed, undo of nothing; a workbook with declared tables, and a workbook's source, refused
//! not supported; a new workbook blank or from a template ([`new_book`]); and many writers at once equal to their serial order ([`writers`]).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod append;
mod book;

mod calculated;
mod carried;
mod clock;
mod common;
mod damaged;
mod dataset_numbers;
mod datasets;
mod declared_keys;
mod describe;
mod edits;
mod filters;
mod frozen;
mod held_writes;
mod made;
mod new_book;
mod nothing_found;
mod one_value;
mod outdated;
mod past_values;
mod r63;
mod reads;
mod rows_columns;
mod saved_values;
mod served;
mod sheet_marks;
mod sheet_ops;
mod table_ends;
mod typed_formulas;
mod writers;
