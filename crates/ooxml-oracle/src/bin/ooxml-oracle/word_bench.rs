//! `word-bench <file.docx> [--rounds N]`: the model's open and reopen times.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::bench::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-bench: {message}");
            ExitCode::FAILURE
        }
    }
}
