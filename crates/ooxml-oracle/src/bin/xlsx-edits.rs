//! `xlsx-edits EDITS.jsonl OUT_DIR`: each workbook's edits made by the Rust writer, its
//! outcomes and saved package written for `python/xlsx_edits_diff.py compare`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match ooxml_oracle::xlsx_edits::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xlsx-edits: {message}");
            ExitCode::FAILURE
        }
    }
}
