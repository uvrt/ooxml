//! `word-ids <manifest.json>`: each document's block ids and id ledger as one JSON line.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::ids::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-ids: {message}");
            ExitCode::FAILURE
        }
    }
}
