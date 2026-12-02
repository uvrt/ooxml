//! `word-objects-bench <document.docx> [table]`: what the object tools cost on a long
//! document, as JSON.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::object_bench::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-objects-bench: {message}");
            ExitCode::FAILURE
        }
    }
}
