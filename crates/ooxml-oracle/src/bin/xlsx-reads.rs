//! `xlsx-reads FILE...`: what the workbook read model reads of each workbook, one JSON line
//! each (`python/xlsx_reads_diff.py compare` holds it against xlsx-agent 0.1's).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match ooxml_oracle::xlsx_reads::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xlsx-reads: {message}");
            ExitCode::FAILURE
        }
    }
}
