//! `cargo xtask check-helpers`: the Python-behaviour helpers have one home.
//!
//! Owns: the list of helpers ooxml-base keeps for every crate ([`HOMED`]: `str.casefold`,
//! `str.isspace` and what reads by it, `float()`, `int()`, `repr()` of a string, `min` and
//! `max` of floats) and the check: no Rust file under `crates/` (ooxml-base aside) or
//! `fuzz/` defines a function of one of these names. A private copy is how the copies came
//! to disagree (casefold had three behaviours in ten copies).
//!
//! Must not: judge what a function does; a name is enough. A crate that truly needs another
//! rule gives it a name of its own that says how it differs, documented in ooxml-base.

use std::path::{Path, PathBuf};

/// Each helper's name and its home in ooxml-base.
pub const HOMED: &[(&str, &str)] = &[
    ("casefold", "ooxml_base::pystr::casefold"),
    ("py_space", "ooxml_base::pystr::py_space"),
    ("is_py_space", "ooxml_base::pystr::py_space"),
    ("py_strip", "ooxml_base::pystr::py_strip"),
    ("py_split", "ooxml_base::pystr::py_split"),
    ("py_flat", "ooxml_base::pystr::py_flat"),
    ("py_float", "ooxml_base::pystr::py_float"),
    ("py_int", "ooxml_base::pystr::py_int"),
    ("py_repr", "ooxml_base::pyfmt::repr_str"),
    ("py_min", "ooxml_base::pynum::py_min"),
    ("py_max", "ooxml_base::pynum::py_max"),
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
    let base = root.join("crates").join("ooxml-base");
    let mut problems = Vec::new();
    for file in files.iter().filter(|f| !f.starts_with(&base)) {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let shown = file.strip_prefix(root).unwrap_or(file).display().to_string();
        problems.extend(
            copies(&text)
                .into_iter()
                .map(|(line, name, home)| format!("{shown}:{line}: fn {name} -- use {home}")),
        );
    }
    Ok(problems)
}

/// Every `.rs` file under `dir` (none where it does not exist), `target` folders skipped.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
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
        if let Some(&(name, home)) = HOMED.iter().find(|(n, _)| *n == name) {
            out.push((k + 1, name, home));
        }
    }
    out
}
