//! `word-review-bench <document.docx> [changes]`: what the review tools cost on a long
//! document, as JSON.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::review_bench::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-review-bench: {message}");
            ExitCode::FAILURE
        }
    }
}
