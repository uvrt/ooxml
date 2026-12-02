//! `markdown-tokens <cases.json>`: each text read by the Rust Markdown parser, one JSON line.

use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    match ooxml_oracle::markdown::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("markdown-tokens: {message}");
            ExitCode::FAILURE
        }
    }
}
