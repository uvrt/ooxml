//! The supply protocol of the streamed reading (round 71): descriptions asked for as the
//! markers are read, answered in any order, framed where each belongs (after its block,
//! indented in a list item; inline in a table cell), the offsets those of the text written;
//! the bounds on what is read ahead; a cell's after its table, as a note it points to
//! (round 72). Made-up documents only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::stream::captioned;
use super::stream_diff::{described, stream, streamed};
use super::stream_doc::{embedded_object, picture, run, tbl, tc, Doc};
use ooxml_base::supply::{Ahead, Asks, Before, CellDescriptions, Context, Described, Piece, Request, SupplyError};
use ooxml_word_model::markdown::stream::Picture;
use ooxml_word_model::markdown::stream::{Pass, WordStream};

fn description(request: Request) -> Option<String> {
    Some(format!("Desc {} {}|x\n\nline2", request.kind.name(), request.ordinal))
}

/// The requests a reading gives, answering each as it comes (`ahead` 1: in order, once).
fn requests(bytes: &[u8]) -> Vec<Request> {
    let reading = stream(bytes).unwrap();
    let asks = Asks {
        pictures: true,
        embedded: true,
    };
    let ahead = Ahead {
        requests: 1,
        held_bytes: 1,
    };
    let mut chunks = reading.described(64, asks, ahead).unwrap();
    let mut asked = Vec::new();
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Request(r, _) => {
                asked.push(r);
                chunks.supply(r.kind, r.ordinal, None).unwrap();
            }
            Piece::Wait(r) => panic!("waits on {r:?} answered already"),
            Piece::Text(_) => {}
        }
    }
    asked
}

#[test]
fn every_marker_shown_asks_once_in_order_and_a_code_block_never() {
    let bytes = captioned().bytes();
    let (_, pass) = streamed(&bytes);
    let asked = requests(&bytes);
    let shown: Vec<usize> = pass
        .pictures
        .iter()
        .filter(|p| p.offset.is_some())
        .map(|p| p.ordinal)
        .collect();
    assert_eq!(asked.iter().map(|r| r.ordinal).collect::<Vec<_>>(), shown);
    let coded = pass.pictures.iter().find(|p| p.alt == "coded").unwrap();
    assert!(!shown.contains(&coded.ordinal));
    let in_cell = |alt: &str| pass.pictures.iter().find(|p| p.alt == alt).unwrap().ordinal;
    for request in &asked {
        let cell = [in_cell("in a cell"), in_cell("merged")].contains(&request.ordinal);
        let context = if cell { Context::Cell } else { Context::Block };
        assert_eq!(
            (request.kind, request.context),
            (Described::Picture, context),
            "{request:?}"
        );
    }
}

#[test]
fn descriptions_are_framed_where_they_belong_and_offsets_follow() {
    let bytes = captioned().bytes();
    let reading = stream(&bytes).unwrap();
    let (text, pass) = described(&reading, 50, Ahead::default(), description);
    let ordinal = |alt: &str| pass.pictures.iter().find(|p| p.alt == alt).unwrap().ordinal;
    // after a paragraph: a block of its own, line for line
    assert!(
        text.contains(&format!("\n\nDesc picture {}|x\n\nline2\n", ordinal("picture 1"))),
        "{text}"
    );
    // a list item's: indented into the item
    assert!(
        text.contains(&format!("\n\n  Desc picture {}|x\n\n  line2\n", ordinal("listed"))),
        "{text}"
    );
    // an HTML cell's (a cell of two paragraphs; a merged one): after the `<img>`, escaped
    for (alt, id) in [("in a cell", 20), ("merged", 21)] {
        let html = format!(
            r#"alt="{alt}" title="Picture {id}"> Desc picture {}|x<br>line2"#,
            ordinal(alt)
        );
        assert!(text.contains(&html), "{text}");
    }
    // a header's picture
    assert!(
        text.contains(&format!("\n\nDesc picture {}|x\n", ordinal("picture 30"))),
        "{text}"
    );
    // every marker's offset is where it is in the text written
    for picture in pass.pictures.iter().filter(|p| p.offset.is_some()) {
        let marker: String = text.chars().skip(picture.offset.unwrap()).take(4).collect();
        assert!(
            marker.starts_with("![") || marker == "<img",
            "{picture:?} at {marker:?}"
        );
    }
    // answered in document order instead of last first: the same text
    let asks = Asks {
        pictures: true,
        embedded: false,
    };
    let mut chunks = reading.described(50, asks, Ahead::default()).unwrap();
    let mut forward = String::new();
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => forward.push_str(&t),
            Piece::Request(r, _) => chunks.supply(r.kind, r.ordinal, description(r).as_deref()).unwrap(),
            Piece::Wait(r) => panic!("{r:?}"),
        }
    }
    assert_eq!(forward, text);
    assert_eq!(chunks.pass().pictures, pass.pictures);
}

#[test]
fn a_gfm_cell_has_its_description_inline_after_the_marker() {
    let row = format!(
        "<w:tr>{}{}</w:tr>",
        tc("", &picture(5, "rIdP", "cell")),
        tc("", &run("beside"))
    );
    let doc = Doc {
        rels: vec![("rIdP", "image", "media/image1.png", false)],
        files: vec![("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        ..Doc::body(tbl("", 2, &[row.clone(), row]))
    };
    let reading = stream(&doc.bytes()).unwrap();
    let (text, pass) = described(&reading, 16, Ahead::default(), description);
    for k in [1, 2] {
        let cell = format!(r#"| ![cell](word/media/image1.png "Picture 5") Desc picture {k}\|x<br>line2 | beside |"#);
        assert!(text.contains(&cell), "{text}");
    }
    for picture in &pass.pictures {
        assert!(text
            .chars()
            .skip(picture.offset.unwrap())
            .collect::<String>()
            .starts_with("![cell]"));
    }
}

#[test]
fn none_and_empty_answers_write_the_marker_alone() {
    let bytes = captioned().bytes();
    let (plain, pass) = streamed(&bytes);
    let reading = stream(&bytes).unwrap();
    let (empty, met) = described(&reading, 9, Ahead::default(), |_| Some(" \n".into()));
    assert_eq!((empty, met.pictures), (plain, pass.pictures));
}

#[test]
fn an_embedded_object_is_described_after_its_paragraph() {
    let reading = stream(&embedded_object().bytes()).unwrap();
    let (text, pass) = described(&reading, 64, Ahead::default(), description);
    assert!(text.ends_with(")\n\nDesc embedded 1|x\n\nline2\n"), "{text:?}");
    let at = pass.embedded[0].offset.unwrap();
    assert!(text
        .chars()
        .skip(at)
        .collect::<String>()
        .starts_with("[Embedded object: "));
}

#[test]
fn answers_are_refused_for_requests_not_outstanding() {
    let reading = stream(&captioned().bytes()).unwrap();
    let asks = Asks {
        pictures: true,
        embedded: false,
    };
    let ahead = Ahead {
        requests: 1,
        held_bytes: 1 << 20,
    };
    let mut chunks = reading.described(64, asks, ahead).unwrap();
    let first = loop {
        if let Piece::Request(r, _) = chunks.next_piece().unwrap().unwrap() {
            break r;
        }
    };
    let not_asked = SupplyError::NotAsked {
        kind: Described::Picture,
        ordinal: first.ordinal + 1,
    };
    assert_eq!(
        chunks.supply(Described::Picture, first.ordinal + 1, None),
        Err(not_asked)
    );
    // the bound reached: the reading waits on it, again until it is answered
    assert_eq!(chunks.next_piece().unwrap().unwrap(), Piece::Wait(first));
    assert_eq!(chunks.next_piece().unwrap().unwrap(), Piece::Wait(first));
    chunks.supply(first.kind, first.ordinal, Some("x")).unwrap();
    let again = chunks.supply(first.kind, first.ordinal, None);
    assert!(matches!(again, Err(SupplyError::Answered { .. })), "{again:?}");
    assert!(again.unwrap_err().to_string().contains("already supplied"));
}

#[test]
fn the_reading_stays_within_its_bounds() {
    let body: String = (1..=20)
        .map(|k| {
            format!(
                "<w:p><w:r><w:t>Paragraph {k}</w:t></w:r>{}</w:p>",
                picture(k, "rIdP", "")
            )
        })
        .collect();
    let doc = Doc {
        rels: vec![("rIdP", "image", "media/image1.png", false)],
        files: vec![("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        ..Doc::body(body)
    };
    let reading = stream(&doc.bytes()).unwrap();
    let four = Ahead {
        requests: 4,
        held_bytes: 1 << 20,
    };
    let (text, pass) = described(&reading, 64, four, description);
    assert_eq!(pass.counters.outstanding_peak, 4);
    assert_eq!(text.matches("Desc picture").count(), 20);
    let small = Ahead {
        requests: 64,
        held_bytes: 200,
    };
    let (held, pass) = described(&reading, 64, small, description);
    assert_eq!(held, text);
    // a paragraph's piece is under 200 bytes: the bound is passed by one piece at most
    assert!(pass.counters.held_peak <= 400, "{:?}", pass.counters);
    assert!(pass.counters.outstanding_peak < 20, "{:?}", pass.counters);
}

#[test]
fn nothing_asked_reads_as_the_plain_chunks() {
    let bytes = captioned().bytes();
    let (plain, _) = streamed(&bytes);
    let reading = stream(&bytes).unwrap();
    let mut chunks = reading.described(5, Asks::default(), Ahead::default()).unwrap();
    let mut text = String::new();
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => text.push_str(&t),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(text, plain);
}

/// The requests of a reading carrying the 40 characters before each marker, answered in
/// order one at a time (or last first, 64 ahead): each with what comes before it and its
/// record as asked; and the text.
fn with_before(bytes: &[u8], last_first: bool) -> (Vec<(Request, Before, Picture)>, String) {
    let reading = stream(bytes).unwrap();
    let asks = Asks {
        pictures: true,
        embedded: false,
    };
    let ahead = Ahead {
        requests: if last_first { 64 } else { 1 },
        held_bytes: 1 << 20,
    };
    let mut chunks = reading.described(50, asks, ahead).unwrap().with_before(40);
    let (mut asked, mut open, mut text) = (Vec::new(), Vec::new(), String::new());
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => text.push_str(&t),
            Piece::Request(r, before) => {
                asked.push((r, before.unwrap(), chunks.picture(r.ordinal).unwrap()));
                open.push(r);
                if !last_first {
                    let r = open.remove(0);
                    chunks.supply(r.kind, r.ordinal, description(r).as_deref()).unwrap();
                }
            }
            Piece::Wait(_) => {
                while let Some(r) = open.pop() {
                    chunks.supply(r.kind, r.ordinal, description(r).as_deref()).unwrap();
                }
            }
        }
    }
    (asked, text)
}

#[test]
fn a_request_carries_the_plain_text_before_it_and_its_record_with_its_caption() {
    let bytes = captioned().bytes();
    let (plain, pass) = streamed(&bytes);
    let chars: Vec<char> = plain.chars().collect();
    let (asked, text) = with_before(&bytes, false);
    // answered last first, many ahead: the same requests, texts and records
    assert_eq!(with_before(&bytes, true), (asked.clone(), text.clone()));
    // the text is the reading's without them
    let reading = stream(&bytes).unwrap();
    assert_eq!(described(&reading, 50, Ahead::default(), description).0, text);
    let shown = pass.pictures.iter().filter(|p| p.offset.is_some()).count();
    assert_eq!(asked.len(), shown);
    for (request, before, record) in &asked {
        let met = &pass.pictures[request.ordinal - 1];
        assert_eq!(Some(before.plain_offset), met.offset, "{request:?}");
        let at = before.plain_offset;
        assert_eq!(before.text, chars[at.saturating_sub(40)..at].iter().collect::<String>());
        // the record as the reading leaves it: its caption and heading known
        assert_eq!(
            record,
            &Picture {
                offset: None,
                ..met.clone()
            }
        );
    }
    let captions: Vec<&str> = asked.iter().filter_map(|(_, _, p)| p.caption.as_deref()).collect();
    assert!(captions.contains(&"Figure 1: The three stages"), "{captions:?}");
    let met = pass
        .pictures
        .iter()
        .filter(|p| p.offset.is_some() && p.caption.is_some());
    assert_eq!(captions.len(), met.count());
}

/// What a cell's picture is described with: two paragraphs (1), a Markdown table (2), a
/// line (3), nothing (4: `None`; 5: empty).
fn cell_answer(request: Request) -> Option<String> {
    match request.ordinal {
        1 => Some("Step one: open the file.\n\nStep two: read it.".into()),
        2 => Some("| Stage | Days |\n|---|---|\n| Draft | 3 |".into()),
        3 => Some("A logo".into()),
        4 => None,
        _ => Some(String::new()),
    }
}

/// A reading of `reading` with `cells`, answered with `answer` in order one at a time, or
/// last first (64 ahead) when it waits; with `before`, each request carrying 30
/// characters before its marker. The text, what it met, and the requests.
fn cells_read(
    reading: &WordStream,
    cells: CellDescriptions,
    last_first: bool,
    before: bool,
    answer: fn(Request) -> Option<String>,
) -> (String, Pass, Vec<(Request, Option<Before>)>) {
    let asks = Asks {
        pictures: true,
        embedded: true,
    };
    let ahead = Ahead {
        requests: if last_first { 64 } else { 1 },
        held_bytes: 1 << 20,
    };
    let mut chunks = reading.described(9, asks, ahead).unwrap().with_cells(cells);
    if before {
        chunks = chunks.with_before(30);
    }
    let (mut text, mut asked, mut open) = (String::new(), Vec::new(), Vec::new());
    while let Some(piece) = chunks.next_piece() {
        match piece.unwrap() {
            Piece::Text(t) => text.push_str(&t),
            Piece::Request(r, b) => {
                asked.push((r, b));
                open.push(r);
                if !last_first {
                    let r = open.remove(0);
                    chunks.supply(r.kind, r.ordinal, answer(r).as_deref()).unwrap();
                }
            }
            Piece::Wait(_) => {
                while let Some(r) = open.pop() {
                    chunks.supply(r.kind, r.ordinal, answer(r).as_deref()).unwrap();
                }
            }
        }
    }
    (text, chunks.pass(), asked)
}

/// A GFM table of five rows, a picture in each row's first cell, then a paragraph.
fn five_pictures() -> Vec<u8> {
    let rows: Vec<String> = (1..=5)
        .map(|k| {
            format!(
                "<w:tr>{}{}</w:tr>",
                tc("", &picture(k, "rIdP", "cell")),
                tc("", &run(&format!("row {k}")))
            )
        })
        .collect();
    let body = format!("{}<w:p>{}</w:p>", tbl("", 2, &rows), run("After the table."));
    Doc {
        rels: vec![("rIdP", "image", "media/image1.png", false)],
        files: vec![("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        ..Doc::body(body)
    }
    .bytes()
}

/// Every marker's offset is where it is in `text`.
fn offsets_on_markers(text: &str, pass: &Pass) {
    for picture in pass.pictures.iter().filter(|p| p.offset.is_some()) {
        let at: String = text.chars().skip(picture.offset.unwrap()).take(4).collect();
        assert!(at.starts_with("![") || at == "<img", "{picture:?} at {at:?}");
    }
}

#[test]
fn a_cells_description_after_its_table_is_a_note_the_cell_points_to() {
    let bytes = five_pictures();
    let reading = stream(&bytes).unwrap();
    let (text, pass, asked) = cells_read(&reading, CellDescriptions::AfterTable, false, false, cell_answer);
    let marker = r#"![cell](word/media/image1.png "Picture"#;
    for k in 1..=3 {
        assert!(
            text.contains(&format!("{marker} {k}\")[^picture-{k}] | row {k} |")),
            "{text}"
        );
    }
    // none and empty answers: the cell as without them, no note
    for k in 4..=5 {
        assert!(text.contains(&format!("{marker} {k}\") | row {k} |")), "{text}");
    }
    assert!(!text.contains("picture-4") && !text.contains("picture-5"));
    let notes = "| ![cell](word/media/image1.png \"Picture 5\") | row 5 |\n\n\
                 [^picture-1]: Step one: open the file.\n\n    Step two: read it.\n\n\
                 [^picture-2]: | Stage | Days |\n    |---|---|\n    | Draft | 3 |\n\n\
                 [^picture-3]: A logo\n\nAfter the table.\n";
    assert!(text.ends_with(notes), "{text}");
    assert!(asked.iter().all(|(r, _)| r.context == Context::AfterTable), "{asked:?}");
    offsets_on_markers(&text, &pass);
    // answered last first, many ahead: the same text and records
    let (again, met, _) = cells_read(&reading, CellDescriptions::AfterTable, true, false, cell_answer);
    assert_eq!((again, met.pictures), (text, pass.pictures));
}

#[test]
fn auto_moves_only_what_a_cell_cannot_say() {
    let reading = stream(&five_pictures()).unwrap();
    let (text, pass, asked) = cells_read(&reading, CellDescriptions::Auto, true, false, cell_answer);
    assert!(text.contains(r#""Picture 1")[^picture-1] |"#), "{text}");
    assert!(text.contains(r#""Picture 2")[^picture-2] |"#), "{text}");
    assert!(text.contains(r#""Picture 3") A logo | row 3 |"#), "{text}");
    assert!(!text.contains("[^picture-3]"), "{text}");
    assert!(asked.iter().all(|(r, _)| r.context == Context::Cell), "{asked:?}");
    offsets_on_markers(&text, &pass);
    assert_eq!(
        cells_read(&reading, CellDescriptions::Auto, false, false, cell_answer).0,
        text
    );
}

#[test]
fn inline_is_the_default_byte_for_byte() {
    for bytes in [five_pictures(), captioned().bytes()] {
        let reading = stream(&bytes).unwrap();
        let (default, pass) = described(&reading, 9, Ahead::default(), cell_answer);
        let (inline, met, asked) = cells_read(&reading, CellDescriptions::Inline, true, false, cell_answer);
        assert_eq!((inline, met), (default, pass));
        assert!(asked.iter().all(|(r, _)| r.context != Context::AfterTable));
    }
}

#[test]
fn a_nested_tables_cell_points_to_a_note_after_the_outermost_table() {
    let inner = tbl(
        "",
        1,
        &[format!("<w:tr>{}</w:tr>", tc("", &picture(7, "rIdP", "inner")))],
    );
    let cell = format!("<w:tc><w:tcPr/>{inner}<w:p/></w:tc>");
    let outer = tbl(
        "",
        2,
        &[format!("<w:tr>{cell}{}</w:tr>", tc("", &picture(8, "rIdP", "outer")))],
    );
    let doc = Doc {
        rels: vec![("rIdP", "image", "media/image1.png", false)],
        files: vec![("word/media/image1.png", b"\x89PNG\r\n\x1a\n".to_vec())],
        ..Doc::body(format!("{outer}<w:p>{}</w:p>", run("Next.")))
    };
    let reading = stream(&doc.bytes()).unwrap();
    let (text, pass, _) = cells_read(&reading, CellDescriptions::AfterTable, true, false, cell_answer);
    assert_eq!(text.matches("<table>").count(), 2, "{text}");
    assert!(text.contains(r#"title="Picture 7">[^picture-1]"#), "{text}");
    assert!(text.contains(r#"title="Picture 8">[^picture-2]"#), "{text}");
    // both notes after the outer table's end, in marker order
    let end = text.rfind("</table>").unwrap();
    let after = &text[end..];
    assert!(
        after.starts_with(
            "</table>\n\n[^picture-1]: Step one: open the file.\n\n    Step two: read it.\n\n[^picture-2]: | Stage"
        ),
        "{text}"
    );
    assert!(after.ends_with("\n\nNext.\n"), "{text}");
    offsets_on_markers(&text, &pass);
}

#[test]
fn the_text_before_a_marker_is_the_same_with_notes_after_tables() {
    let bytes = five_pictures();
    let reading = stream(&bytes).unwrap();
    let (_, _, inline) = cells_read(&reading, CellDescriptions::Inline, false, true, cell_answer);
    for cells in [CellDescriptions::AfterTable, CellDescriptions::Auto] {
        for last_first in [false, true] {
            let (_, _, asked) = cells_read(&reading, cells, last_first, true, cell_answer);
            let befores: Vec<_> = asked.iter().map(|(_, b)| b.clone()).collect();
            assert_eq!(befores, inline.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>());
        }
    }
    assert!(inline.iter().all(|(_, b)| b.is_some()));
}
