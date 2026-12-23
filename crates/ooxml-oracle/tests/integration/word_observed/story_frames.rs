//! The frames (`w:framePr`) of headers and footers and the text around them laid out where Word
//! puts them (lane fid-pr1: probe `crates/ooxml-oracle/word/probes/story_frames_probe.py`,
//! `word/observations/story-frames-word.json`): what makes a paragraph a frame, where one goes and
//! how large it is, the text beside it in mode 15, the space before of the paragraph after it,
//! and the sides of odd and even pages.
//!
//! Each document is the probe's own (`--freeze`), in
//! `tests/data/word-probes/story_frames_probe/`, a page a case. Every line of the page is held
//! to Word's baseline to the pixel (300 dpi), to its characters and to the first and last
//! character's x within [`SAME`] ([`SAME_AT_THE_END`] of a long line).

use super::{engine, lay_out, observations_at, probe};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Within this, in points, a character is where Word put it: Word's PDF rounds each to a
/// hundredth and the page to whole pixels.
const SAME: f64 = 0.1;

/// The same for the last character of a line of over [`LONG`]: Word's PDF sets a full line's
/// characters up to 0.17 pt tighter than the layout by its end, in a header of no frame too
/// (87 characters, the same in modes 15 and 14), so it is none of the frames' doing.
const SAME_AT_THE_END: f64 = 0.2;
const LONG: usize = 60;

/// A line: its first and last characters' x (pt) and its characters without spaces.
type Line = (f64, f64, String);

/// A page's lines by baseline, px: a frame's beside the story's own text is one with it, as
/// the PDF's characters are.
fn lines(paint: &ooxml_word_layout::paint::PagePaint) -> BTreeMap<i64, Line> {
    let points = |q: ooxml_base::Q| *q.numer() as f64 / *q.denom() as f64 * 72.0 / 300.0;
    let mut rows: BTreeMap<i64, Vec<(f64, char)>> = BTreeMap::new();
    for line in &paint.lines {
        let drawn = line.spans.iter().flat_map(|s| s.chars.iter().zip(s.pens()));
        let shown = drawn.filter(|(c, _)| !c.is_whitespace());
        rows.entry(line.baseline)
            .or_default()
            .extend(shown.map(|(c, x)| (points(x.value()), *c)));
    }
    rows.retain(|_, row| !row.is_empty());
    rows.into_iter()
        .map(|(baseline, mut row)| {
            row.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let text = row.iter().map(|(_, c)| c).collect();
            (baseline, (row[0].0, row[row.len() - 1].0, text))
        })
        .collect()
}

#[test]
fn frames_of_headers_and_footers_lay_out_where_word_puts_them() {
    let observed = observations_at("story-frames-word.json");
    let documents = observed["documents"]
        .as_object()
        .unwrap_or_else(|| panic!("no documents recorded"));
    assert_eq!(documents.len(), 12);
    let mut problems = Vec::new();
    for (name, recorded) in documents {
        if name.starts_with("refused-") {
            continue;
        }
        let laid = lay_out(name, probe("story_frames_probe", name));
        // As the probe wrote them: each page's body names its case.
        let pages = recorded["pages"]
            .as_object()
            .unwrap_or_else(|| panic!("{name}: no pages recorded"));
        assert_eq!(laid.pages.len(), pages.len(), "{name}: pages");
        for paint in &laid.pages {
            let ours = lines(paint);
            let case = ours
                .values()
                .find_map(|(_, _, text)| text.split_once("Case").map(|(_, case)| case))
                .unwrap_or_else(|| panic!("{name}: a page of no case"));
            let at = format!("{name} {case}");
            let word: BTreeMap<i64, Line> = pages[case]
                .as_array()
                .unwrap_or_else(|| panic!("{at}: not recorded"))
                .iter()
                .map(|l| {
                    let x = |k: usize| l[k].as_f64().unwrap_or(f64::NAN);
                    let text = l[3].as_str().unwrap_or_default().to_owned();
                    (l[0].as_i64().unwrap_or(0), (x(1), x(2), text))
                })
                .collect();
            let same = |a: &Line, b: &Line| {
                let end = if b.2.len() > LONG { SAME_AT_THE_END } else { SAME };
                (a.0 - b.0).abs() < SAME && (a.1 - b.1).abs() < end && a.2 == b.2
            };
            let agree = ours.len() == word.len() && ours.iter().zip(&word).all(|((y, a), (v, b))| y == v && same(a, b));
            if !agree || !paint.unpainted.is_empty() {
                problems.push(format!(
                    "{at}:\n   ours {ours:.2?}\n   Word {word:.2?}\n   {:?}",
                    paint.unpainted
                ));
            }
        }
        assert!(laid.warnings.is_empty(), "{name}: {:?}", laid.warnings);
    }
    assert!(problems.is_empty(), "{} pages\n{}", problems.len(), problems.join("\n"));
}

/// In mode 15 a frame of a width, an x or a wrap alone is at the top margin, where Word lays the
/// body's text out around it: refused, with the paragraph and the reason, until it is laid out.
#[test]
fn a_frame_that_moves_the_body_is_refused_with_its_reason() {
    let observed = observations_at("story-frames-word.json");
    for case in ["only_x1", "only_w", "only_around"] {
        let name = format!("refused-{case}");
        let page = &observed["documents"][&name]["pages"][case];
        // Word's own page: the frame is on the body's first line, whose text is beside it.
        let beside = |l: &serde_json::Value| l[3].as_str().is_some_and(|t| t.starts_with("F1Case"));
        assert!(page.as_array().is_some_and(|p| p.iter().any(beside)), "{name}: {page}");
        let bytes = Arc::from(probe("story_frames_probe", &name));
        let Ok(Err(fallback)) = engine().lay_out_bytes(bytes) else {
            panic!("{name}: laid out");
        };
        assert_eq!(fallback.reason, ooxml_word_pages::support::FRAME, "{name}");
        let said = fallback.to_string();
        let why = "w:hdr/w:p[1]: it reaches the body's text, which Word lays out around it";
        assert!(said.contains(why), "{name}: {said}");
    }
}
