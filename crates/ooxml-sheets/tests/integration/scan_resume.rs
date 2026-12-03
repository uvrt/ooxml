//! The resumable scan (`ooxml_xml::resume`) over the repo's sheets -- every worksheet part of
//! the frozen xlsx-agent inputs: from every row start, reading on from a mark taken there
//! gives the full scan's tokens through that row's end; from the first and the last row's
//! start, its tokens and its end through to the end of the part.

use ooxml_opc::{Limits, Package};
use ooxml_xml::{resume, scan_text, Mark, PartText, Scan, Token, XmlError};
use std::sync::Arc;

const INPUTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../ooxml-oracle/frozen/xlsx-agent/streams/inputs"
);

/// A token, as text.
fn shown(token: &Token<'_>) -> String {
    match token {
        Token::Start(tag) => {
            let attributes: Vec<String> = tag
                .attributes()
                .map(|(n, v)| format!("{}={:?}@{:?}", n.qualified(), v, n.namespace()))
                .collect();
            let declared: Vec<String> = tag.namespaces().map(|(p, u)| format!("{p:?}={u}")).collect();
            format!(
                "<{}@{:?} {} {}",
                tag.name().qualified(),
                tag.name().namespace(),
                attributes.join(" "),
                declared.join(" ")
            )
        }
        Token::End => "</>".to_owned(),
        Token::Text(t) => format!("text {t:?}"),
        Token::Comment(c) => format!("comment {c:?}"),
        Token::Pi { target, data } => format!("pi {target} {data:?}"),
        Token::Entity(e) => format!("entity {e}"),
    }
}

/// Up to `most` tokens, as text, and how the scan ended when it did.
fn read_on(reader: &mut Scan<'_>, most: usize) -> (Vec<String>, Option<Result<(), XmlError>>) {
    let mut tokens = Vec::new();
    while tokens.len() < most {
        match reader.next() {
            Ok(Some(token)) => tokens.push(shown(&token)),
            Ok(None) => return (tokens, Some(Ok(()))),
            Err(error) => return (tokens, Some(Err(error))),
        }
    }
    (tokens, None)
}

/// The marks before each row: the token the mark was taken before, the row's start token and
/// the mark.
type RowMarks = Vec<(usize, usize, Mark)>;

/// The full scan's tokens and end, and a mark before each row start.
fn rows_marked(text: &PartText, limits: &ooxml_xml::Limits) -> (Vec<String>, Result<(), XmlError>, RowMarks) {
    let mut tokens = Vec::new();
    let mut marks = Vec::new();
    let mut last: Option<(usize, Mark)> = None;
    let end = scan_text(text, limits, |reader| {
        let mut depth = 0usize;
        while let Some(token) = reader.next()? {
            let row = matches!(&token, Token::Start(tag) if depth == 2 && tag.name().local() == "row");
            match &token {
                Token::Start(_) => depth += 1,
                Token::End => depth -= 1,
                _ => {}
            }
            tokens.push(shown(&token));
            if row {
                if let Some((before, mark)) = last.take() {
                    marks.push((before, tokens.len() - 1, mark));
                }
            }
            // a mark between this token and the next, kept until a row starts
            if depth == 2 {
                if let Some(mark) = reader.mark() {
                    last = Some((tokens.len(), mark));
                }
            }
        }
        Ok(())
    });
    (tokens, end, marks)
}

#[test]
fn a_scan_resumed_at_every_row_start_reads_on_as_the_full_scan() {
    let limits = ooxml_xml::Limits::default();
    let (mut parts, mut rows) = (0usize, 0usize);
    let mut inputs: Vec<_> = std::fs::read_dir(INPUTS).unwrap().map(|e| e.unwrap().path()).collect();
    inputs.sort();
    for path in inputs.iter().filter(|p| p.extension().is_some_and(|e| e == "xlsx")) {
        let Ok(package) = Package::open(Arc::from(std::fs::read(path).unwrap()), &Limits::default()) else {
            continue;
        };
        for name in package.part_names() {
            if !(name.starts_with("xl/worksheets/") && name.ends_with(".xml")) {
                continue;
            }
            let Ok(Some(bytes)) = package.read(&name) else { continue };
            let Ok(text) = PartText::decode(&bytes) else { continue };
            let (tokens, end, marks) = rows_marked(&text, &limits);
            parts += 1;
            for (k, (before, at, mark)) in marks.iter().enumerate() {
                let whole = k == 0 || k + 1 == marks.len();
                // the row's tokens: from its start to its end
                let mut depth = 0usize;
                let row_len = tokens[*at..]
                    .iter()
                    .position(|t| {
                        depth = if t == "</>" {
                            depth - 1
                        } else if t.starts_with('<') {
                            depth + 1
                        } else {
                            depth
                        };
                        depth == 0
                    })
                    .map_or(tokens.len() - at, |p| p + 1);
                // the tokens between the mark and the row's start, then the row's
                let most = if whole { usize::MAX } else { at - before + row_len };
                let (after, resumed_end) = resume(&text, &limits, mark, |reader| Ok(read_on(reader, most))).unwrap();
                let want = &tokens[*before..before.saturating_add(most).min(tokens.len())];
                assert_eq!(after, want, "{} {name}: row {k}", path.display());
                if whole {
                    assert_eq!(resumed_end, Some(end.clone()), "{} {name}: row {k}", path.display());
                }
                rows += 1;
            }
        }
    }
    assert!(parts > 50 && rows > 1000, "{parts} sheets, {rows} rows");
}
