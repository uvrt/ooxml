//! `cargo xtask check-file-length [--write]`: a source file stays short enough to read.
//!
//! Owns: the check that a Rust file under `crates/`, `fuzz/` or `xtask/` has at most
//! [`LIMIT`] lines, and the list of the files that were over it when the check came
//! ([`LIST`], one sorted `path lines` row each). A listed file may be up to [`MARGIN`] lines
//! over its row, so that a small fix needs no split; its row never goes up, so that is all it
//! can ever grow. The row is lowered when the file is more than [`MARGIN`] lines under it, and
//! goes when the file is within the limit: `--write` does both.
//!
//! Counted is what a reader has to read ([`counted`], [`exempt`]): not test code (an inline
//! test module, a file in a `tests` or `benches` folder or named `tests.rs` or `*_tests.rs`),
//! not a file whose first line says it is `@generated`. `third_party/` is not read.
//!
//! Must not: add or raise a row.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The most lines a source file may have.
pub const LIMIT: usize = 800;
/// How far a listed file may be from its row, over or under.
pub const MARGIN: usize = 20;
/// The list of the files over the limit.
pub const LIST: &str = "xtask/long-files.txt";

const HEADER: &str = "\
# The source files over the limit when `cargo xtask check-file-length` came: path, lines.
# Sorted. No row is added or raised; `cargo xtask check-file-length --write` lowers and
# removes them. A file that moves takes its row along (edit the path by hand).
";

/// Files and their numbers of lines: as counted, or as listed.
pub type Lengths = BTreeMap<String, usize>;

/// Whether the file at `path` (from the root, with `/`) is test code or, by its first line,
/// generated.
pub fn exempt(path: &str, text: &str) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    folders.split('/').any(|f| f == "tests" || f == "benches")
        || name == "tests.rs"
        || name.ends_with("_tests.rs")
        || text.starts_with("// @generated")
}

/// The lines of `text` outside its inline test modules: each `#[cfg(test)]` that starts a
/// line and is followed by a `mod x {`, to the first line that is `}` alone, which is where
/// rustfmt puts a module's end. (Such a line inside a string of the module ends it early: then
/// too much is counted, never too little.)
pub fn counted(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    let mut count = 0;
    let mut at = 0;
    while let Some(rest) = lines.get(at..).filter(|rest| !rest.is_empty()) {
        let skipped = test_module(rest);
        count += usize::from(skipped == 0);
        at += skipped.max(1);
    }
    count
}

/// How many lines the inline test module at the start of `lines` has; 0 when none is there.
fn test_module(lines: &[&str]) -> usize {
    if lines.first() != Some(&"#[cfg(test)]") {
        return 0;
    }
    let item = lines.iter().find(|l| !l.starts_with("#["));
    let module = item.is_some_and(|l| l.ends_with('{') && (l.starts_with("mod ") || l.contains(") mod ")));
    let end = lines.iter().position(|l| *l == "}");
    end.filter(|_| module).map_or(0, |end| end + 1)
}

/// Every way `files` break the limit and the list, each with what to do about it.
pub fn problems(files: &Lengths, list: &Lengths) -> Vec<String> {
    let mut out = Vec::new();
    for (path, &lines) in files {
        match list.get(path) {
            None if lines > LIMIT => out.push(format!(
                "{path}: {lines} lines, over the limit of {LIMIT}. Move something into a module of its own; \
                 do not squeeze lines. (A file that only moved takes its row in {LIST} along.)"
            )),
            Some(&row) if lines > LIMIT && lines > row + MARGIN => out.push(format!(
                "{path}: {lines} lines; it is over the limit of {LIMIT} already, and may have {} ({row} in {LIST} \
                 and {MARGIN} for small fixes). Move something into a module of its own; do not squeeze lines, \
                 and do not raise the row.",
                row + MARGIN
            )),
            _ => {}
        }
    }
    for (path, &row) in list {
        match (files.get(path), lowered(files, path, row)) {
            (None, _) => out.push(format!(
                "{LIST}: {path} is gone or no longer counted. If it moved, change the path in its row; else remove \
                 the row `{path} {row}` ({WRITE})."
            )),
            (Some(lines), None) => out.push(format!(
                "{LIST}: {path} has {lines} lines, within the limit: remove the row `{path} {row}` ({WRITE})."
            )),
            (Some(_), Some(new)) if new != row => out.push(format!(
                "{LIST}: {path} is shorter than its row says: the row is now `{path} {new}` ({WRITE})."
            )),
            _ => {}
        }
    }
    out
}

const WRITE: &str = "`cargo xtask check-file-length --write` does it";

/// The row `path` should have for its `row` of today: none when the file is gone or within
/// the limit, the file's length when it is more than the margin under the row, else `row`.
fn lowered(files: &Lengths, path: &str, row: usize) -> Option<usize> {
    let lines = *files.get(path).filter(|lines| **lines > LIMIT)?;
    Some(if lines + MARGIN < row { lines } else { row })
}

/// `list` with its rows lowered and removed as the files allow; never one added or raised.
pub fn rewritten(files: &Lengths, list: &Lengths) -> Lengths {
    let row = |(path, &row): (&String, &usize)| Some((path.clone(), lowered(files, path, row)?));
    list.iter().filter_map(row).collect()
}

/// The rows of the list's text: sorted, each path once, each number over the limit.
///
/// # Errors
/// A row that is not so.
pub fn parse(text: &str) -> Result<Lengths, String> {
    let mut list = Lengths::new();
    for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let row = line.split_once(' ').and_then(|(p, n)| Some((p, n.parse().ok()?)));
        let Some((path, lines)) = row.filter(|(_, lines)| *lines > LIMIT) else {
            return Err(format!(
                "{LIST}: `{line}` is no row: a path, a space and a number over {LIMIT}"
            ));
        };
        if list.last_key_value().is_some_and(|(last, _)| last.as_str() >= path) {
            return Err(format!("{LIST}: `{line}` is out of order: the rows are sorted by path"));
        }
        list.insert(path.to_owned(), lines);
    }
    Ok(list)
}

fn listed(root: &Path) -> Result<Lengths, String> {
    parse(&std::fs::read_to_string(root.join(LIST)).map_err(|e| format!("{LIST}: {e}"))?)
}

/// Every file the check reads under `root` that is not exempt, with its counted lines.
fn measure(root: &Path) -> Result<Lengths, String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for top in ["crates", "fuzz", "xtask"] {
        crate::helpers::collect(&root.join(top), &mut paths)?;
    }
    let mut files = Lengths::new();
    for file in paths {
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let path = file.strip_prefix(root).unwrap_or(&file).display().to_string();
        if !exempt(&path, &text) {
            files.insert(path, counted(&text));
        }
    }
    Ok(files)
}

/// Check the files under `root`: the problems, empty when the limit and the list hold. With
/// `write`, first lower and remove the list's rows as the files allow.
///
/// # Errors
/// A file that cannot be read or written, or a row of the list that is none.
pub fn run(root: &Path, write: bool) -> Result<Vec<String>, String> {
    let files = measure(root)?;
    let mut list = listed(root)?;
    if write {
        list = rewritten(&files, &list);
        let rows: String = list.iter().map(|(path, lines)| format!("{path} {lines}\n")).collect();
        std::fs::write(root.join(LIST), format!("{HEADER}{rows}")).map_err(|e| format!("{LIST}: {e}"))?;
    }
    Ok(problems(&files, &list))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths(rows: &[(&str, usize)]) -> Lengths {
        rows.iter().map(|(path, lines)| ((*path).to_owned(), *lines)).collect()
    }

    /// The problems of one file `a.rs` with `lines` lines and the list's `row`.
    fn one(lines: usize, row: Option<usize>) -> Vec<String> {
        let list = row.map_or_else(Lengths::new, |row| lengths(&[("a.rs", row)]));
        problems(&lengths(&[("a.rs", lines)]), &list)
    }

    /// Every source file is within the limit or its row (`cargo test` runs this in CI, as
    /// `cargo xtask check-file-length` would).
    #[test]
    fn the_files_are_short() {
        let found = run(&crate::root(), false).unwrap();
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn a_file_off_the_list_has_at_most_the_limit() {
        assert!(one(800, None).is_empty());
        let found = one(801, None);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("a.rs: 801 lines, over the limit of 800. Move something into a module"));
    }

    #[test]
    fn a_listed_file_may_grow_by_the_margin() {
        assert!(one(1000, Some(1000)).is_empty());
        assert!(one(1020, Some(1000)).is_empty());
        let found = one(1021, Some(1000));
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("may have 1020"), "{found:?}");
        assert!(found[0].contains("Move something into a module of its own; do not squeeze lines"));
    }

    #[test]
    fn a_row_is_lowered_past_the_margin_and_goes_at_the_limit() {
        assert!(one(980, Some(1000)).is_empty());
        let found = one(979, Some(1000));
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("the row is now `a.rs 979`"), "{found:?}");
        // within the margin of its row, but within the limit too: the row goes
        assert!(one(801, Some(810)).is_empty());
        let found = one(800, Some(810));
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("remove the row `a.rs 810`"), "{found:?}");
    }

    #[test]
    fn the_row_of_a_file_that_is_gone_goes() {
        let found = problems(&Lengths::new(), &lengths(&[("a.rs", 900)]));
        assert_eq!(found.len(), 1);
        assert!(
            found[0].contains("a.rs is gone") && found[0].contains("If it moved"),
            "{found:?}"
        );
    }

    #[test]
    fn writing_lowers_and_removes_and_never_adds_or_raises() {
        let files = lengths(&[
            ("grown.rs", 1100),
            ("new.rs", 900),
            ("near.rs", 990),
            ("shorter.rs", 950),
            ("within.rs", 700),
        ]);
        let list = lengths(&[
            ("gone.rs", 1000),
            ("grown.rs", 1000),
            ("near.rs", 1000),
            ("shorter.rs", 1000),
            ("within.rs", 1000),
        ]);
        let new = rewritten(&files, &list);
        assert_eq!(
            new,
            lengths(&[("grown.rs", 1000), ("near.rs", 1000), ("shorter.rs", 950)])
        );
        // what writing cannot mend is still said
        let left = problems(&files, &new);
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(left[0].starts_with("grown.rs: 1100") && left[1].starts_with("new.rs: 900"));
    }

    #[test]
    fn inline_test_modules_are_not_counted() {
        let middle = "fn a() {\n}\n\n#[cfg(test)]\nmod tests {\n    fn t() {\n    }\n}\n\nfn b() {\n}\n";
        assert_eq!(counted(middle), 6);
        let with_attribute = "fn a() {}\n#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod held {\n    fn t() {}\n}\n";
        assert_eq!(counted(with_attribute), 1);
        // a module elsewhere, a function, a module that is not a test's: each counted
        assert_eq!(counted("#[cfg(test)]\nmod tests;\nfn a() {\n}\n"), 4);
        assert_eq!(counted("#[cfg(test)]\nfn a() {\n}\n"), 3);
        assert_eq!(counted("mod a {\n}\n"), 2);
        assert_eq!(counted(""), 0);
    }

    #[test]
    fn test_files_and_generated_files_are_exempt() {
        for path in [
            "crates/a/tests/b.rs",
            "crates/a/src/tests/b.rs",
            "crates/a/benches/b.rs",
            "crates/a/src/tests.rs",
            "crates/a/src/b_tests.rs",
        ] {
            assert!(exempt(path, ""), "{path}");
        }
        assert!(exempt("crates/a/src/b.rs", "// @generated by x; do not edit\n"));
        assert!(!exempt("crates/a/src/b.rs", "//! Reads `@generated` files.\n"));
        assert!(!exempt("crates/a/src/latests.rs", ""));
        assert!(!exempt("crates/tests-of/src/b.rs", ""));
    }

    #[test]
    fn a_row_that_is_none_is_an_error() {
        let list = parse("# about\na.rs 900\nb.rs 801\n").unwrap();
        assert_eq!(list, lengths(&[("a.rs", 900), ("b.rs", 801)]));
        for wrong in [
            "a.rs\n",
            "a.rs many\n",
            "a.rs 800\n",
            "b.rs 900\na.rs 900\n",
            "a.rs 900\na.rs 950\n",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
