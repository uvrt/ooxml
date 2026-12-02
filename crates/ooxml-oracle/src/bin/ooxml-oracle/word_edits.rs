//! `word-edits <manifest.json>`: each case's Word edit by the Rust core as one JSON line.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::edits::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-edits: {message}");
            ExitCode::FAILURE
        }
    }
}
