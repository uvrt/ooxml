//! `word-reads <manifest.json>`: the Rust Word reading tools' replies, one JSON line each.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::reads::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-reads: {message}");
            ExitCode::FAILURE
        }
    }
}
