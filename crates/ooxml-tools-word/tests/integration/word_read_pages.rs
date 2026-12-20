//! `word_read`'s pages on the oracle's fixtures and corpus, in every view and both story
//! choices: each page (its text and next cursor, and the length on the last page) is the page
//! of the whole read that `word_read` paged before it read a page at a time, and a read the
//! whole read refuses is refused alike.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{version, Never, Unlimited};
use ooxml_base::Limits as OpenLimits;
use ooxml_opc::Package;
use ooxml_tools::paging::page_text;
use ooxml_tools::{Limits, TryCall};
use ooxml_tools_word::{word_read, Story, View, WordRead};
use ooxml_word_model::markdown::{to_markdown, Stories};
use ooxml_word_model::view;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The reply's characters the pages are cut to: pages of 6,500 characters.
const RESULT_CHARS: usize = 8_000;

fn documents(folder: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            documents(&path, out);
        } else if path.extension().is_some_and(|e| e == "docx") {
            out.push(path);
        }
    }
}

fn first_page() -> TryCall {
    TryCall {
        tool: "word_read".to_owned(),
        arguments: serde_json::json!({"doc": "d1"}).as_object().unwrap().clone(),
        fill: Vec::new(),
    }
}

#[test]
fn every_page_of_the_fixtures_is_the_whole_reads() {
    let oracle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ooxml-oracle");
    let mut paths = Vec::new();
    documents(&oracle.join("fixtures"), &mut paths);
    documents(&oracle.join("corpus"), &mut paths);
    assert!(paths.len() > 100, "{} documents", paths.len());
    let limits = Limits {
        result_chars: RESULT_CHARS,
        ..Limits::default()
    };
    let (mut pages, mut documents_read) = (0, 0);
    for path in &paths {
        let Ok(package) = Package::open(Arc::from(std::fs::read(path).unwrap()), &OpenLimits::default()) else {
            continue;
        };
        let open = || ooxml_word_edit::WordDoc::open(package.clone(), Arc::new(Unlimited)).ok();
        let (Some(word), Some(apart)) = (open(), open()) else {
            continue;
        };
        // the whole read of a copy of its own (it keeps nothing the page reads could use)
        let Ok(apart) = apart.docx() else { continue };
        documents_read += 1;
        for (shown, model) in [
            (View::Final, view::View::Final),
            (View::Markup, view::View::Markup),
            (View::Original, view::View::Original),
        ] {
            for (story, stories) in [(Story::Body, Stories::Body), (Story::All, Stories::All)] {
                let at = format!("{} {shown:?} {story:?}", path.display());
                let mut args = WordRead {
                    doc: "d1".into(),
                    range: None,
                    view: Some(shown),
                    stories: Some(story),
                    cursor: None,
                };
                let whole = to_markdown(&apart, None, model, stories).unwrap();
                let total = whole.chars().count();
                loop {
                    let reply = word_read(&args, &version("a.docx", &word).with_limits(limits), &Never);
                    let Ok(done) = reply else {
                        // a refusal (the final view of Accept All's cell ends) on every page
                        assert!(args.cursor.is_none(), "{at}: refused past the first page");
                        break;
                    };
                    let (text, next) =
                        page_text(&whole, args.cursor.as_deref(), RESULT_CHARS - 1_500, first_page()).unwrap();
                    pages += 1;
                    assert_eq!(
                        done.data.unwrap().into_value().as_str().unwrap(),
                        text,
                        "{at} {:?}",
                        args.cursor
                    );
                    assert_eq!(done.next_cursor, next, "{at} {:?}", args.cursor);
                    let Some(next) = next else {
                        assert_eq!(done.total, Some(total as u64), "{at}");
                        break;
                    };
                    assert_eq!(done.total, None, "{at}");
                    args.cursor = Some(next);
                }
            }
        }
    }
    assert!(
        documents_read > 100 && pages > documents_read,
        "{documents_read} documents, {pages} pages"
    );
}
