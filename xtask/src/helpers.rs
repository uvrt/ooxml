//! `cargo xtask check-helpers`: the Python-behaviour helpers, the CRC-32 and the XML escape
//! rules have one home each.
//!
//! Owns: the list of helpers kept for every crate and their homes ([`HOMED`]: ooxml-base's
//! `str.casefold`, `str.isspace` and what reads by it, `float()`, `int()`, `repr()`, `%g`, a
//! list's and an optional's `str`, float `%`, `min` and `max`, `difflib`; ooxml-tools' `str`
//! of a JSON value; ooxml-zip's CRC-32; ooxml-xml's `quoteattr`), the tables that give a copy
//! away whatever it is named ([`TABLES`]: an XML escape or unescape table, the CRC-32
//! polynomial), and the check: no Rust file under `crates/` or `fuzz/` outside the home
//! defines a function of one of these names or holds one of these tables. A private copy is
//! how the copies came to disagree (casefold had three behaviours in ten copies; `%g` four).
//!
//! Must not: judge what a function does; a name or a table line is enough. A crate that
//! truly needs another rule gives it a name of its own that says how it differs, documented
//! in its home.

use std::path::{Path, PathBuf};

const BASE: &str = "crates/ooxml-base";

/// Each helper's name, the folder its home is in, and the home to use.
pub const HOMED: &[(&str, &str, &str)] = &[
    ("casefold", BASE, "ooxml_base::pystr::casefold"),
    ("python_casefold", BASE, "ooxml_base::pystr::casefold"),
    ("py_space", BASE, "ooxml_base::pystr::py_space"),
    ("is_py_space", BASE, "ooxml_base::pystr::py_space"),
    ("python_space", BASE, "ooxml_base::pystr::py_space"),
    ("py_strip", BASE, "ooxml_base::pystr::py_strip"),
    ("python_strip", BASE, "ooxml_base::pystr::py_strip"),
    ("py_split", BASE, "ooxml_base::pystr::py_split"),
    ("py_words", BASE, "ooxml_base::pystr::py_split"),
    ("python_split", BASE, "ooxml_base::pystr::py_split"),
    ("py_flat", BASE, "ooxml_base::pystr::py_flat"),
    ("py_float", BASE, "ooxml_base::pystr::py_float"),
    ("python_float", BASE, "ooxml_base::pystr::py_float"),
    ("py_int", BASE, "ooxml_base::pystr::py_int"),
    ("python_int", BASE, "ooxml_base::pystr::py_int"),
    ("py_repr", BASE, "ooxml_base::pyfmt::repr_str"),
    ("python_repr", BASE, "ooxml_base::pyfmt::repr_str"),
    ("py_g", BASE, "ooxml_base::pyfmt::general"),
    ("python_g", BASE, "ooxml_base::pyfmt::general"),
    ("py_list", BASE, "ooxml_base::pyfmt::list"),
    ("python_list", BASE, "ooxml_base::pyfmt::list"),
    ("py_number", BASE, "ooxml_base::pyfmt::{number_text, optional}"),
    ("python_number", BASE, "ooxml_base::pyfmt::{number_text, optional}"),
    (
        "py_str",
        BASE,
        "ooxml_tools::pyfmt::str_of, or ooxml_base::pyfmt::optional",
    ),
    (
        "python_str",
        BASE,
        "ooxml_tools::pyfmt::str_of, or ooxml_base::pyfmt::optional",
    ),
    ("py_mod", BASE, "ooxml_base::pynum::py_mod"),
    ("python_mod", BASE, "ooxml_base::pynum::py_mod"),
    ("py_min", BASE, "ooxml_base::pynum::py_min"),
    ("py_max", BASE, "ooxml_base::pynum::py_max"),
    ("sequence_matcher", BASE, "ooxml_base::difflib"),
    ("matching_blocks", BASE, "ooxml_base::difflib"),
    ("find_longest_match", BASE, "ooxml_base::difflib"),
    ("longest_match", BASE, "ooxml_base::difflib"),
    ("quick_ratio", BASE, "ooxml_base::difflib::close"),
    ("get_close_matches", BASE, "ooxml_base::difflib::close::close_matches"),
    ("close_matches", BASE, "ooxml_base::difflib::close::close_matches"),
    ("crc32", "crates/ooxml-zip", "ooxml_zip::crc32"),
    ("quoteattr", "crates/ooxml-xml", "ooxml_xml::escape::quoteattr"),
];

/// What a line of a table gives away, the folder its home is in, and the home to use.
pub const TABLES: &[(&str, &str, &str)] = &[
    ("an XML escape table", "crates/ooxml-xml", "ooxml_xml::escape"),
    ("the CRC-32 polynomial", "crates/ooxml-zip", "ooxml_zip::crc32"),
];

/// The copies found under `root`: `path:line: fn name -- use home`.
///
/// # Errors
/// A directory or file that cannot be read.
pub fn run(root: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for top in ["crates", "fuzz"] {
        collect(&root.join(top), &mut files)?;
    }
    let mut problems = Vec::new();
    for file in &files {
        let at_home = |home: &str| file.starts_with(root.join(home));
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let shown = file.strip_prefix(root).unwrap_or(file).display().to_string();
        for (line, name, home) in copies(&text) {
            let folder = HOMED.iter().find(|(n, _, _)| *n == name).map_or(BASE, |(_, f, _)| *f);
            if !at_home(folder) {
                problems.push(format!("{shown}:{line}: fn {name} -- use {home}"));
            }
        }
        for (line, what, folder, home) in tables(&text) {
            if !at_home(folder) {
                problems.push(format!("{shown}:{line}: {what} -- use {home}"));
            }
        }
    }
    Ok(problems)
}

/// Every `.rs` file under `dir` (none where it does not exist), `target` folders skipped.
///
/// # Errors
/// A directory that cannot be read.
pub fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                collect(&path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The functions of `text` named as a homed helper: line (from 1), name, home.
pub fn copies(text: &str) -> Vec<(usize, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (k, line) in text.lines().enumerate() {
        let Some(at) = line.find("fn ") else { continue };
        let before = line.get(..at).unwrap_or_default().trim();
        let item = before.is_empty()
            || before
                .split_whitespace()
                .all(|w| w.starts_with("pub") || matches!(w, "const" | "async"));
        if !item {
            continue;
        }
        let rest = line.get(at + 3..).unwrap_or_default();
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if let Some(&(name, _, home)) = HOMED.iter().find(|(n, _, _)| *n == name) {
            out.push((k + 1, name, home));
        }
    }
    out
}

/// The lines of `text` that hold a homed table: line (from 1), what, its folder, its home.
/// An escape table maps `&` to `&amp;` or back (`'&' => "&amp;"`, `.replace("&amp;", "&")`);
/// a whole string that holds `&amp;` (markup a test expects) is none. Comments are skipped.
pub fn tables(text: &str) -> Vec<(usize, &'static str, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (k, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let entity = line.contains("\"&amp;\"");
        let escape = entity && (line.contains("'&'") || line.contains("\"&\""));
        let upper = line.to_ascii_uppercase();
        let crc = upper.contains("0XEDB8_8320") || upper.contains("0XEDB88320");
        for (found, k_table) in [(escape, 0), (crc, 1)] {
            if let (true, Some(&(what, folder, home))) = (found, TABLES.get(k_table)) {
                out.push((k + 1, what, folder, home));
            }
        }
    }
    out
}
