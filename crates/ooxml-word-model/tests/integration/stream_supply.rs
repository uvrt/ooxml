//! The supply protocol of the streamed reading (round 71): descriptions asked for as the
//! markers are read, answered in any order, framed where each belongs (after its block,
//! indented in a list item; inline in a table cell), the offsets those of the text written;
//! the bounds on what is read ahead. Made-up documents only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::stream::captioned;
use super::stream_diff::{described, stream, streamed};
use super::stream_doc::{embedded_object, picture, run, tbl, tc, Doc};
use ooxml_base::supply::{Ahead, Asks, Before, Context, Described, Piece, Request, SupplyError};
use ooxml_word_model::markdown::stream::Picture;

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
