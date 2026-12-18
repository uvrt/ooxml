//! The streamed scan the sheet store reads (`ooxml_xml::scan_stream` over
//! `ooxml_opc::Package::reader`, each part inflated as it is read) over the repo's sheets --
//! every worksheet part of the frozen xlsx-agent inputs: the same tokens, and the same end,
//! as the scan of the whole part decoded first, with the default window and with windows
//! small enough that rows straddle them.

use ooxml_opc::{Limits, Package};
use ooxml_xml::{scan_stream_with, scan_text, PartText, Scan, Token, XmlError};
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

/// Every token, as text, and how the scan ended.
fn all(reader: &mut Scan<'_>) -> (Vec<String>, Result<(), XmlError>) {
    let mut tokens = Vec::new();
    loop {
        match reader.next() {
            Ok(Some(token)) => tokens.push(shown(&token)),
            Ok(None) => return (tokens, Ok(())),
            Err(error) => return (tokens, Err(error)),
        }
    }
}

#[test]
fn a_sheet_streamed_from_its_entry_scans_as_the_whole_part() {
    let limits = ooxml_xml::Limits::default();
    let (mut parts, mut tokens) = (0usize, 0usize);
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
            let whole =
                PartText::decode(&bytes).map(|text| scan_text(&text, &limits, |reader| Ok(all(reader))).unwrap());
            for window in [1 << 20, 997] {
                let source = package.reader(&name).unwrap().unwrap();
                let streamed = scan_stream_with(source, &limits, window).map(|mut reader| all(&mut reader));
                assert_eq!(streamed, whole, "{} {name}, window {window}", path.display());
            }
            parts += 1;
            tokens += whole.map_or(0, |(t, _)| t.len());
        }
    }
    assert!(parts > 50 && tokens > 10_000, "{parts} sheets, {tokens} tokens");
}
