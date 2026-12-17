//! The scanner against the tree parser: for any input, the root element scanned and built by
//! value equals the parsed tree's root, or both refuse the input with the same error.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_xml::{parse, scan, Limits, Token, XmlError};

fuzz_target!(|data: &[u8]| {
    let limits = Limits::default();
    let tree = parse(data, &limits);
    let scanned = scan(data, &limits, |reader| {
        match reader.next()? {
            Some(Token::Start(_)) => {}
            _ => {
                return Err(XmlError::Syntax {
                    offset: 0,
                    message: "no root start",
                })
            }
        }
        let root = reader.element()?;
        if reader.next()?.is_some() {
            return Err(XmlError::Syntax {
                offset: 0,
                message: "tokens after the root",
            });
        }
        Ok(root)
    });
    match (tree, scanned) {
        (Ok(tree), Ok(root)) => assert_eq!(&root, &**tree.root(), "the scanned root is the parsed root"),
        (Err(a), Err(b)) => assert_eq!(a, b, "the same error"),
        (tree, scanned) => panic!("parse {:?} against scan {:?}", tree.err(), scanned.err()),
    }
});
