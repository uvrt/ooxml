//! The workspace's tasks (`cargo xtask <command>`, design section 3).
//!
//! - `codegen [--check]`: regenerate the typed views from their schema descriptions
//!   ([`codegen`]) and the child orders from the XML schemas ([`orders`]); `--check` fails
//!   when a checked-in file differs.
//! - `check-layers`: fail on a dependency that goes sideways or upward against the layer
//!   map, or a crate the map does not place ([`layers`]).
//! - `check-helpers`: fail on a private copy of a Python-behaviour helper, the CRC-32 or an
//!   XML escape table, each kept in one home ([`helpers`]).
//! - `check-file-length [--write]`: fail on a source file over the line limit, or a listed
//!   one that grew ([`lengths`]); `--write` lowers the list's rows of files that shrank.
//!
//! Must not: depend on a crate it generates code for (it builds before them).

mod codegen;
mod helpers;
mod layers;
mod lengths;
mod orders;

use std::path::PathBuf;
use std::process::ExitCode;

fn root() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.parent().map(PathBuf::from).unwrap_or(here)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    let result = match args.first().map(String::as_str) {
        Some("codegen") => codegen::run(&root(), check).and_then(|differ| {
            if differ.is_empty() {
                Ok(())
            } else if check {
                Err(format!(
                    "generated files differ from their descriptions: {}",
                    differ.join(", ")
                ))
            } else {
                eprintln!("regenerated: {}", differ.join(", "));
                Ok(())
            }
        }),
        Some("check-layers") => layers::run(&root()).and_then(|problems| {
            if problems.is_empty() {
                Ok(())
            } else {
                Err(format!("the layers do not hold:\n  {}", problems.join("\n  ")))
            }
        }),
        Some("check-helpers") => helpers::run(&root()).and_then(|copies| {
            if copies.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "helpers copied outside their homes:\n  {}",
                    copies.join("\n  ")
                ))
            }
        }),
        Some("check-file-length") => lengths::run(&root(), args.iter().any(|a| a == "--write")).and_then(|problems| {
            if problems.is_empty() {
                Ok(())
            } else {
                Err(format!("source files too long:\n  {}", problems.join("\n  ")))
            }
        }),
        _ => Err(
            "usage: cargo xtask codegen [--check] | cargo xtask check-layers | cargo xtask check-helpers | \
             cargo xtask check-file-length [--write]"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    /// The checked-in generated files are what their descriptions give (`cargo test`
    /// runs this in CI, as `cargo xtask codegen --check` would).
    #[test]
    fn generated_views_match_their_descriptions() {
        let differ = super::codegen::run(&super::root(), true).unwrap();
        assert!(differ.is_empty(), "run `cargo xtask codegen`: {differ:?} differ");
    }

    /// The crate graph holds to the layer map (`cargo test` runs this in CI, as `cargo xtask
    /// check-layers` would).
    #[test]
    fn the_layers_hold() {
        let problems = super::layers::run(&super::root()).unwrap();
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// No crate keeps its own copy of a helper with a home (`cargo test` runs this in CI, as
    /// `cargo xtask check-helpers` would).
    #[test]
    fn copied_helpers_live_in_their_homes() {
        let copies = super::helpers::run(&super::root()).unwrap();
        assert!(copies.is_empty(), "{copies:#?}");
    }

    #[test]
    fn a_planted_copy_is_found() {
        use super::helpers::copies;
        let planted = "use x::y;\n\n/// Python's casefold.\nfn casefold(t: &str) -> String {\n    t.to_lowercase()\n}\n\
            pub(crate) fn py_space(c: char) -> bool {\n    c.is_whitespace()\n}\n    pub fn py_max(a: f64, b: f64) -> f64 { a }\n";
        let found: Vec<_> = copies(planted)
            .into_iter()
            .map(|(line, name, _)| (line, name))
            .collect();
        assert_eq!(found, [(4, "casefold"), (7, "py_space"), (10, "py_max")]);
        // a call, a longer name, a name in a comment or string: no copy
        let fine = "let a = casefold(x);\nfn casefold_all() {}\n// fn py_space(c)\nlet s = \"fn py_min\";\nfn py_strip_end() {}\n";
        assert!(copies(fine).is_empty());
        // part 2's names: the prefixed forms, %g, lists, the CRC-32, quoteattr, difflib
        let planted =
            "fn python_int(t: &str) {}\nfn py_g(v: f64) {}\npub(crate) fn py_list() {}\nfn crc32(d: &[u8]) {}\n\
            fn quoteattr(t: &str) {}\nfn get_close_matches() {}\nfn py_mod(x: f64, y: f64) {}\n";
        let names: Vec<_> = copies(planted).into_iter().map(|(_, name, _)| name).collect();
        assert_eq!(
            names,
            [
                "python_int",
                "py_g",
                "py_list",
                "crc32",
                "quoteattr",
                "get_close_matches",
                "py_mod"
            ]
        );
    }

    #[test]
    fn a_planted_table_is_found() {
        use super::helpers::tables;
        let planted = "fn escape(t: &str) -> String {\n    t.replace('&', \"&amp;\").replace('<', \"&lt;\")\n}\n\
            match c { '&' => out.push_str(\"&amp;\"), _ => {} }\nlet back = v.replace(\"&amp;\", \"&\");\n\
            let crc = (crc >> 1) ^ 0xEDB8_8320;\n";
        let found: Vec<_> = tables(planted)
            .into_iter()
            .map(|(line, what, _, _)| (line, what))
            .collect();
        assert_eq!(
            found,
            [
                (2, "an XML escape table"),
                (4, "an XML escape table"),
                (5, "an XML escape table"),
                (6, "the CRC-32 polynomial")
            ]
        );
        // markup a test expects, a comment: no table
        let fine =
            "assert_eq!(out, \"<t>a&amp;b</t>\");\n// '&' => \"&amp;\"\nlet f = r#\"<f>\"a\"&amp;\"b\"</f>\"#;\n";
        assert!(tables(fine).is_empty(), "{:?}", tables(fine));
    }

    #[test]
    fn sideways_upward_and_unplaced_crates_are_problems() {
        use super::layers::{problems, Edge, Place};
        let map = [
            ("base", Place::Layer(0, 0)),
            ("xml", Place::Layer(0, 1)),
            ("zip", Place::Layer(0, 1)),
            ("opc", Place::Layer(1, 0)),
            ("oracle", Place::TestSupport),
        ];
        let edge = |from: &str, to: &str, dev| Edge {
            from: from.into(),
            to: to.into(),
            dev,
        };
        let crates: Vec<String> = ["base", "xml", "zip", "opc", "oracle", "new"]
            .map(String::from)
            .to_vec();
        let edges = [
            edge("xml", "base", false),   // down: fine
            edge("opc", "xml", false),    // down: fine
            edge("oracle", "opc", false), // test support may use anything
            edge("opc", "oracle", true),  // tests may use test support
            edge("xml", "zip", false),    // sideways
            edge("base", "opc", false),   // upward
            edge("opc", "oracle", false), // test support outside tests
        ];
        let found = problems(&crates, &edges, &map, &[]);
        assert_eq!(found.len(), 4, "{found:#?}");
        assert!(found[0].starts_with("new is not in the layer map"));
        assert!(found[1].starts_with("xml -> zip: sideways"));
        assert!(found[2].starts_with("base -> opc: upward"));
        assert!(found[3].starts_with("opc -> oracle: into test support"));
        assert!(problems(&crates, &edges[4..5], &map, &[("xml", "zip")]).len() == 1);
        // only "new"
    }
}
