//! The differential harness of the streamed reading (`markdown::stream`): a document read as
//! Markdown where the package lies against the whole reading's plain Markdown of every story
//! in the final view (`project` with `View::Final`, `Stories::All`, ids off), compared after
//! the normalisers of the known differences (tests/stream-known-differences.toml). A
//! difference no entry admits fails; an entry whose made-up input does not show it fails as
//! stale. The one home of the comparison: the stream tests, the generated big document
//! (`big_doc`) and the oracle inputs are compared here.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::stream_doc::{long_code, run, tbl, tc, Doc};
use super::support::Unlimited;
use ooxml_base::supply::{Ahead, Asks, Piece, Request};
use ooxml_base::Limits;
use ooxml_opc::{Package, StreamedPackage};
use ooxml_word_model::docx::Docx;
use ooxml_word_model::markdown::read::project;
use ooxml_word_model::markdown::render::render;
use ooxml_word_model::markdown::stream::{Pass, WordStream, WordStreamError};
use ooxml_word_model::markdown::Stories;
use ooxml_word_model::view::View;
use ooxml_word_model::WordPackage;
use ooxml_zip::InMemory;
use std::sync::{Arc, OnceLock};

/// The known differences, as checked in.
const KNOWN: &str = include_str!("../stream-known-differences.toml");

/// The normalisers this harness has, by the id of the entry that admits each.
const NORMALISERS: [&str; 7] = [
    "header-footer-labels",
    "note-labels",
    "picture-destinations",
    "embedded-object-links",
    "code-fence-split",
    "table-window-split",
    "id-comments",
];

/// How a known difference shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    /// The label mapping: applied to every comparison.
    Mapping,
    /// In the Markdown, past the entry's threshold.
    Markdown,
    /// In id comments only: the input reads alike.
    Ids,
}

/// An entry of the known differences.
#[derive(Debug, Clone)]
struct Difference {
    id: String,
    rule: String,
    threshold: usize,
    input: String,
    shows: Shows,
    release_only: bool,
}

/// The entries, read once.
fn known() -> &'static [Difference] {
    static KNOWN_DIFFERENCES: OnceLock<Vec<Difference>> = OnceLock::new();
    KNOWN_DIFFERENCES.get_or_init(|| parse(KNOWN))
}

/// The file's TOML subset: `[[difference]]` tables of one-line strings and integers.
fn parse(text: &str) -> Vec<Difference> {
    let mut tables: Vec<Vec<(String, String)>> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[difference]]" {
            tables.push(Vec::new());
            continue;
        }
        let (key, value) = line
            .split_once(" = ")
            .unwrap_or_else(|| panic!("line {}: not `key = value`: {line}", n + 1));
        let value = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(quoted) => quoted.replace("\\\"", "\"").replace("\\\\", "\\"),
            None => {
                assert!(
                    value.parse::<usize>().is_ok(),
                    "line {}: not a string or an integer",
                    n + 1
                );
                value.to_owned()
            }
        };
        let table = tables
            .last_mut()
            .unwrap_or_else(|| panic!("line {}: before the first [[difference]]", n + 1));
        table.push((key.to_owned(), value));
    }
    tables.into_iter().map(|table| difference(&table)).collect()
}

fn difference(table: &[(String, String)]) -> Difference {
    let get = |key: &str| table.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    for (key, _) in table {
        assert!(
            ["id", "rule", "threshold", "input", "shows", "profile"].contains(&key.as_str()),
            "unknown key {key} in {table:?}"
        );
    }
    let id = get("id").expect("an entry without an id");
    let shows = match get("shows").as_deref() {
        Some("mapping") => Shows::Mapping,
        Some("markdown") => Shows::Markdown,
        Some("ids") => Shows::Ids,
        other => panic!("{id}: shows {other:?}"),
    };
    let release_only = match get("profile").as_deref() {
        None => false,
        Some("release") => true,
        Some(other) => panic!("{id}: profile {other}"),
    };
    Difference {
        rule: get("rule").unwrap_or_else(|| panic!("{id}: no rule")),
        threshold: get("threshold").map_or(0, |t| t.parse().unwrap()),
        input: get("input").unwrap_or_else(|| panic!("{id}: no input")),
        shows,
        release_only,
        id,
    }
}

/// The whole reading's plain Markdown of every story, final view.
pub(super) fn whole(bytes: &[u8]) -> String {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    let docx = Docx::open(&WordPackage::open(package).0, Arc::new(Unlimited)).unwrap();
    let blocks = project(&docx, None, View::Final, Stories::All, false).unwrap();
    render(&blocks)
}

pub(super) fn stream(bytes: &[u8]) -> Result<WordStream<InMemory<Vec<u8>>>, WordStreamError> {
    let package = StreamedPackage::open(InMemory(bytes.to_vec()), &Limits::default())?;
    WordStream::open(package)
}

/// The streamed Markdown, written to a sink and in chunks of 7 characters (the two agree),
/// and what the reading met.
pub(super) fn streamed(bytes: &[u8]) -> (String, Pass) {
    let reading = stream(bytes).unwrap();
    let mut sink = Vec::new();
    let pass = reading.write_markdown(&mut sink).unwrap();
    let text = String::from_utf8(sink).unwrap();
    let mut chunks = reading.markdown(7).unwrap();
    let mut joined = String::new();
    for chunk in chunks.by_ref() {
        let chunk = chunk.unwrap();
        assert!(chunk.chars().count() <= 7, "{chunk:?}");
        joined.push_str(&chunk);
    }
    assert_eq!(joined, text);
    assert_eq!(chunks.pass(), pass);
    // every description asked for and answered with none: the same text, the same records
    let (none, met) = described(
        &reading,
        7,
        Ahead {
            requests: 2,
            held_bytes: 64,
        },
        |_| None,
    );
    assert_eq!(none, text);
    assert_eq!(
        (met.pictures, met.embedded),
        (pass.pictures.clone(), pass.embedded.clone())
    );
    (text, pass)
}

/// The streamed Markdown in chunks of `chunk_chars`, every picture's and embedded object's
/// description asked for within `ahead` and answered by `answer`: the requests held until
/// the reading waits, then answered last first; what the reading met.
pub(super) fn described(
    reading: &WordStream<InMemory<Vec<u8>>>,
    chunk_chars: usize,
    ahead: Ahead,
    answer: impl Fn(Request) -> Option<String>,
) -> (String, Pass) {
    let asks = Asks {
        pictures: true,
        embedded: true,
    };
    let mut chunks = reading.described(chunk_chars, asks, ahead).unwrap();
    let mut text = String::new();
    let mut pending: Vec<Request> = Vec::new();
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(chunk) => {
                assert!(chunk.chars().count() <= chunk_chars, "{chunk:?}");
                text.push_str(&chunk);
            }
            Piece::Request(request) => {
                assert!(
                    pending.len() < ahead.requests,
                    "more than {} outstanding",
                    ahead.requests
                );
                pending.push(request);
            }
            Piece::Wait(oldest) => {
                assert_eq!(pending.first(), Some(&oldest));
                for request in pending.drain(..).rev() {
                    let given = answer(request);
                    chunks.supply(request.kind, request.ordinal, given.as_deref()).unwrap();
                }
            }
        }
    }
    assert!(pending.is_empty(), "{pending:?}");
    (text, chunks.pass())
}

/// The stream writes what the whole reading writes of `doc`, every known difference
/// normalised; its Markdown and what it met.
pub(super) fn agrees(doc: &Doc) -> (String, Pass) {
    let bytes = doc.bytes();
    let (text, pass) = streamed(&bytes);
    if let Some(left) = left_over(&text, &bytes, |_| true) {
        panic!("{left}");
    }
    (text, pass)
}

/// Where the stream's Markdown (`ours`) and the whole reading's of `bytes` differ after the
/// normalisers `applied` names: the first line that differs on both sides; `None` where they
/// agree.
fn left_over(ours: &str, bytes: &[u8], applied: impl Fn(&str) -> bool) -> Option<String> {
    differs(ours, &whole(bytes), bytes, applied)
}

/// As [`left_over`], with the whole reading's Markdown (`theirs`) given.
fn differs(ours: &str, theirs: &str, bytes: &[u8], applied: impl Fn(&str) -> bool) -> Option<String> {
    let (ours, theirs) = normalised(ours, theirs, bytes, applied);
    if ours == theirs {
        return None;
    }
    let line = ours.lines().zip(theirs.lines()).position(|(a, b)| a != b);
    let at = |m: &str| -> String {
        line.and_then(|l| m.lines().nth(l))
            .unwrap_or("(length)")
            .chars()
            .take(160)
            .collect()
    };
    Some(format!("  ours:   {}\n  theirs: {}", at(&ours), at(&theirs)))
}

/// Both readings' Markdown with the normalisers `applied` names, each where its threshold
/// holds for `bytes`.
fn normalised(ours: &str, theirs: &str, bytes: &[u8], applied: impl Fn(&str) -> bool) -> (String, String) {
    let (mut ours, mut theirs) = (ours.to_owned(), theirs.to_owned());
    for entry in known() {
        if !applied(&entry.id) {
            continue;
        }
        match entry.id.as_str() {
            "header-footer-labels" => ours = labels_dropped(&ours),
            "note-labels" => theirs = notes_numbered(&theirs),
            "picture-destinations" => {
                ours = images_named_alike(&ours);
                theirs = images_named_alike(&theirs);
            }
            "embedded-object-links" => ours = embedded_dropped(&ours),
            "code-fence-split" => {
                ours = fences_joined(&ours, entry.threshold, true);
                theirs = fences_joined(&theirs, entry.threshold, false);
            }
            "table-window-split" => {
                if largest_table(bytes) > entry.threshold {
                    ours = gfm_tables_joined(&ours);
                    theirs = gfm_tables_joined(&theirs);
                }
            }
            // nothing in the Markdown to normalise
            "id-comments" => {}
            id => panic!("no normaliser for the known difference {id}"),
        }
    }
    (ours, theirs)
}

/// A whole reading's note labels (`fn:2`) as the stream numbers them: by the order of their
/// definitions.
fn notes_numbered(markdown: &str) -> String {
    let mut labels: Vec<String> = Vec::new();
    for line in markdown.lines() {
        if let Some(rest) = line.strip_prefix("[^") {
            if let Some((label, _)) = rest.split_once("]:") {
                labels.push(label.to_owned());
            }
        }
    }
    let mut out = markdown.to_owned();
    for (n, label) in labels.iter().enumerate() {
        out = out.replace(&format!("[^{label}]"), &format!("[^#{}]", n + 1));
    }
    out.replace("[^#", "[^")
}

/// The stream's Markdown without the header and footer label lines.
fn labels_dropped(markdown: &str) -> String {
    let label = |line: &str| {
        let rest = line.strip_prefix("Header").or_else(|| line.strip_prefix("Footer"));
        rest.is_some_and(|r| r.is_empty() || (r.starts_with(" (") && r.contains("section ") && r.ends_with(')')))
    };
    let mut out = String::new();
    let mut skip_blank = false;
    for line in markdown.split_inclusive('\n') {
        if label(line.trim_end_matches('\n')) {
            skip_blank = true;
            continue;
        }
        if skip_blank && line == "\n" {
            skip_blank = false;
            continue;
        }
        skip_blank = false;
        out.push_str(line);
    }
    out
}

/// Every image destination as `IMG` (a whole reading names a picture by its id, the stream
/// by its media part).
fn images_named_alike(markdown: &str) -> String {
    let mut out = String::new();
    let mut rest = markdown;
    loop {
        let markdown_image = rest.find("![").map(|at| (at, "](", ' '));
        let html_image = rest.find("<img src=\"").map(|at| (at, "src=\"", '"'));
        let next = match (markdown_image, html_image) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((at, opening, stop)) = next else { break };
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        let Some(open) = after.find(opening) else {
            out.push_str(after);
            return out;
        };
        out.push_str(after.get(..open + opening.len()).unwrap());
        let tail = after.get(open + opening.len()..).unwrap();
        let end = tail.find([stop, ')']).unwrap_or(tail.len());
        out.push_str("IMG");
        rest = tail.get(end..).unwrap();
    }
    out.push_str(rest);
    out
}

/// The stream's embedded-object links dropped (a whole reading shows no embedded object).
fn embedded_dropped(markdown: &str) -> String {
    const MARKER: &str = "[Embedded object: ";
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(at) = rest.find(MARKER) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail
            .find("](")
            .and_then(|open| tail[open..].find(')').map(|close| open + close + 1))
            .unwrap_or(tail.len());
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// The length of the fence `line` is (backticks only, up to three spaces before them and
/// spaces after), if it is one.
fn fence(line: &str) -> Option<usize> {
    let line = line.trim_end_matches('\n');
    let inner = line.trim_start_matches(' ');
    if line.len() - inner.len() > 3 {
        return None;
    }
    let ticks = inner.trim_end_matches(' ');
    (ticks.len() >= 3 && ticks.bytes().all(|b| b == b'`')).then_some(ticks.len())
}

/// Every fenced code block holding at least `threshold` bytes of text with a three-backtick
/// fence; where `join`, the code blocks after such a one, each a blank line after the one
/// before, joined to it (the stream's split past its hold).
fn fences_joined(markdown: &str, threshold: usize, join: bool) -> String {
    let mut lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    // the code blocks: their opening and closing lines and the bytes between
    let mut blocks: Vec<(usize, usize, usize)> = Vec::new();
    let mut k = 0;
    while k < lines.len() {
        let Some(open) = lines[k].starts_with('`').then(|| fence(lines[k])).flatten() else {
            k += 1;
            continue;
        };
        let close = (k + 1..lines.len()).find(|&j| fence(lines[j]).is_some_and(|n| n >= open));
        let Some(close) = close else { break };
        let bytes = lines[k + 1..close].iter().map(|l| l.len()).sum();
        blocks.push((k, close, bytes));
        k = close + 1;
    }
    let mut dropped = vec![false; lines.len()];
    let mut fences: Vec<usize> = Vec::new();
    let mut b = 0;
    while b < blocks.len() {
        let (open, mut close, bytes) = blocks[b];
        b += 1;
        if bytes < threshold {
            continue;
        }
        while join && b < blocks.len() && blocks[b].0 == close + 2 && lines[close + 1] == "\n" {
            dropped[close] = true;
            dropped[close + 1] = true;
            dropped[blocks[b].0] = true;
            close = blocks[b].1;
            b += 1;
        }
        fences.extend([open, close]);
    }
    for at in fences {
        lines[at] = "```\n";
    }
    lines
        .iter()
        .zip(dropped)
        .filter(|(_, dropped)| !dropped)
        .map(|(line, _)| *line)
        .collect()
}

/// The most XML of one table of the main part, in bytes (its outermost tables).
fn largest_table(bytes: &[u8]) -> usize {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    let Ok(Some(main)) = package.read("word/document.xml") else {
        return 0;
    };
    let main = String::from_utf8_lossy(&main);
    let opens = main
        .match_indices("<w:tbl")
        .filter(|(at, _)| matches!(main.as_bytes().get(at + 6), Some(b'>' | b' ')))
        .map(|(at, _)| (at, true));
    let mut tags: Vec<(usize, bool)> = opens
        .chain(main.match_indices("</w:tbl>").map(|(at, _)| (at, false)))
        .collect();
    tags.sort_unstable();
    let (mut depth, mut start, mut largest) = (0usize, 0usize, 0usize);
    for (at, open) in tags {
        if open {
            if depth == 0 {
                start = at;
            }
            depth += 1;
        } else {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                largest = largest.max(at - start);
            }
        }
    }
    largest
}

/// Whether `line` is a GFM table's delimiter row (`| --- | ---: |`).
fn delimiter_row(line: &str) -> bool {
    let line = line.trim_end_matches('\n');
    line.starts_with('|')
        && line.ends_with('|')
        && line.contains('-')
        && line.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '))
}

/// The columns of a GFM table row (its unescaped pipes, less one).
fn columns(line: &str) -> usize {
    (line.matches('|').count() - line.matches("\\|").count()).saturating_sub(1)
}

/// Every GFM table's delimiter rows dropped, and two GFM tables of as many columns with one
/// blank line between them joined, the later one's empty header row dropped (the stream's
/// row windows of one table past its hold: a later window has no header row of its own).
fn gfm_tables_joined(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    let mut out = String::with_capacity(markdown.len());
    let mut after_seam = false;
    for (k, line) in lines.iter().enumerate() {
        let empty_header = after_seam && line.trim_end().bytes().all(|b| matches!(b, b'|' | b' '));
        after_seam = false;
        if delimiter_row(line) || empty_header {
            continue;
        }
        let seam = *line == "\n"
            && k > 0
            && lines[k - 1].starts_with('|')
            && lines
                .get(k + 1)
                .is_some_and(|next| next.starts_with('|') && columns(next) == columns(lines[k - 1]));
        if seam {
            after_seam = true;
        } else {
            out.push_str(line);
        }
    }
    out
}

/// The made-up input an entry names.
fn input(name: &str) -> Doc {
    match name {
        "headers_and_notes" => super::stream_doc::headers_and_notes(),
        "pictures" => super::stream_doc::pictures(),
        "embedded_object" => super::stream_doc::embedded_object(),
        "long_code_fence_closed" => long_code(&["   ```  ", "tail line"]).0,
        "table_alignment_changes" => {
            // the second column right-aligned in the first window (rows up to the 1 MiB hold,
            // a little past it), mixed after it
            let header = format!("<w:tr>{}{}</w:tr>", tc("", &run("Item")), tc("", &run("Amount")));
            let mut rows = vec![header];
            let (mut size, mut k) = (0, 0);
            while size < (3 << 20) / 2 {
                let jc = if size < (1 << 20) + 4096 || k % 2 == 0 {
                    r#"<w:pPr><w:jc w:val="right"/></w:pPr>"#
                } else {
                    ""
                };
                let row = format!(
                    "<w:tr>{}{}</w:tr>",
                    tc("", &run(&format!("row {k}"))),
                    tc("", &format!("{jc}{}", run(&(k * 7).to_string())))
                );
                size += row.len();
                rows.push(row);
                k += 1;
            }
            Doc::body(tbl("", 2, &rows))
        }
        "bookmarks_controls_and_revisions" => {
            let author = r#"w:author="Ann Example" w:date="2026-01-02T00:00:00Z""#;
            Doc::body(format!(
                r#"<w:p><w:hyperlink w:anchor="_Toc9"><w:r><w:t>to the target</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> and </w:t></w:r><w:hyperlink w:anchor="nowhere"><w:r><w:t>to nothing</w:t></w:r></w:hyperlink></w:p><w:p><w:bookmarkStart w:id="0" w:name="_Toc9"/><w:r><w:t>Target</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p><w:sdt><w:sdtPr><w:id w:val="42"/><w:tag w:val="t"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>controlled</w:t></w:r></w:p></w:sdtContent></w:sdt><w:p><w:ins w:id="7" {author}><w:r><w:t>inserted</w:t></w:r></w:ins></w:p>"#
            ))
        }
        other => panic!("no input named {other}"),
    }
}

#[test]
fn every_known_difference_has_a_normaliser_and_shows_on_its_input() {
    let ids: Vec<&str> = known().iter().map(|d| d.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "an id listed twice: {ids:?}");
    let mut handled = NORMALISERS.to_vec();
    handled.sort_unstable();
    assert_eq!(sorted, handled, "the file's entries and the harness's normalisers");
    let mapping = |id: &str| known().iter().any(|d| d.id == id && d.shows == Shows::Mapping);
    for entry in known() {
        assert!(!entry.rule.is_empty(), "{}", entry.id);
        if entry.release_only && cfg!(debug_assertions) {
            eprintln!("{}: its input is read in release builds", entry.id);
            continue;
        }
        let bytes = input(&entry.input).bytes();
        let (text, _) = streamed(&bytes);
        let theirs = whole(&bytes);
        let without = |id: &str| id != entry.id && mapping(id);
        let with = |id: &str| id == entry.id || mapping(id);
        match entry.shows {
            Shows::Mapping | Shows::Markdown => {
                assert!(
                    differs(&text, &theirs, &bytes, without).is_some(),
                    "{} is stale: its input {} reads alike without it",
                    entry.id,
                    entry.input
                );
                if let Some(left) = differs(&text, &theirs, &bytes, with) {
                    panic!("{}: its input {} still differs:\n{left}", entry.id, entry.input);
                }
            }
            Shows::Ids => {
                if let Some(left) = differs(&text, &theirs, &bytes, mapping) {
                    panic!("{}: its input {} differs:\n{left}", entry.id, entry.input);
                }
            }
        }
        if entry.id == "id-comments" {
            assert!(text.contains("[to the target](#_Toc9)"), "{text}");
        }
    }
}

#[test]
fn a_difference_no_entry_admits_fails() {
    let bytes = Doc::body(r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p>"#).bytes();
    assert!(left_over("Body\n", &bytes, |_| true).is_none());
    // a label line the mapping does not know; a code block under the threshold, split
    assert!(left_over("Body\n\nHeader (somewhere)\n", &bytes, |_| true).is_some());
    let split = "```\na\n```\n\n````\nb\n````\n";
    assert_eq!(fences_joined(split, 1 << 20, true), split);
    assert_eq!(fences_joined(split, 1, true), "```\na\nb\n```\n");
}

/// Every oracle input reads as the whole reading reads every story of it, the known
/// differences normalised (`limit`: the first so many, in name order).
fn fixtures(limit: usize) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ooxml-oracle");
    let mut paths: Vec<_> = ["cases/inputs", "host/inputs"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "docx"))
        .collect();
    paths.sort();
    let mut read = 0;
    let mut differ: Vec<String> = Vec::new();
    for path in paths.into_iter().take(limit) {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(package) = Package::open(Arc::from(bytes.clone()), &Limits::default()) else {
            continue;
        };
        if !matches!(package.read("word/document.xml"), Ok(Some(_))) {
            continue;
        }
        let reading = stream(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut sink = Vec::new();
        reading.write_markdown(&mut sink).unwrap();
        let ahead = Ahead {
            requests: 3,
            held_bytes: 1 << 10,
        };
        assert_eq!(
            described(&reading, 4096, ahead, |_| None).0.as_bytes(),
            sink,
            "{}",
            path.display()
        );
        if let Some(left) = left_over(&String::from_utf8(sink).unwrap(), &bytes, |_| true) {
            differ.push(format!("{}\n{left}", path.display()));
        }
        read += 1;
    }
    eprintln!("compared {read} oracle inputs");
    assert!(read > 0);
    assert!(differ.is_empty(), "{} differ:\n{}", differ.len(), differ.join("\n"));
}

#[test]
fn oracle_inputs_read_alike() {
    fixtures(40);
}

#[test]
#[ignore = "every oracle input: run with --ignored"]
fn every_oracle_input_reads_alike() {
    fixtures(usize::MAX);
}
