//! `xlsx-sources REF.jsonl`: the rows each of xlsx-agent 0.1's source reads gives here, one
//! JSON line each (`python/xlsx_sources_diff.py compare` holds them against 0.1's);
//! `xlsx-sources --bench FILE ADDRESS...`: open and read timings.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::xlsx_sources::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xlsx-sources: {message}");
            ExitCode::FAILURE
        }
    }
}
