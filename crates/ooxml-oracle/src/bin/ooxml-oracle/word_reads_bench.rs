//! `word-reads-bench <file.docx> [rounds]`: the Word reads' timings, as JSON.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::reads_bench::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("word-reads-bench: {message}");
            ExitCode::FAILURE
        }
    }
}
