//! `xlsx-declare REF.jsonl`: the regions each of xlsx-agent 0.1's declarations gives here,
//! one JSON line each (`python/xlsx_declare_diff.py compare` holds them against 0.1's).

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::xlsx_declare::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xlsx-declare: {message}");
            ExitCode::FAILURE
        }
    }
}
