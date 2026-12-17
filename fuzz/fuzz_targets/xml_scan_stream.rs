//! The streamed scanner against the whole one: for any input, read from a source that hands
//! its bytes over in pieces of random sizes through a window of random size, the tokens (and
//! the offset after each) are those `scan` gives, or both refuse the input with the same
//! error. The last two bytes choose the piece and window sizes (so an XML seed stays XML);
//! markup is far below the ceiling a streamed scan refuses past.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_xml::{scan, scan_read_with, Limits, Scan, Token, XmlError};
use std::io::Read;

/// A source handing over pieces of 1 to 16 bytes, their sizes stepping by `step`.
struct Pieces<'a> {
    bytes: &'a [u8],
    step: usize,
    at: usize,
}

impl Read for Pieces<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let size = (self.at * self.step) % 16 + 1;
        self.at += 1;
        let n = size.min(buf.len()).min(self.bytes.len());
        buf[..n].copy_from_slice(&self.bytes[..n]);
        self.bytes = &self.bytes[n..];
        Ok(n)
    }
}

fn tokens(reader: &mut Scan<'_>) -> Result<Vec<(String, usize)>, XmlError> {
    let mut out = Vec::new();
    while let Some(token) = reader.next()? {
        let token = match token {
            Token::Start(tag) => format!(
                "start {:?} {:?} {:?}",
                tag.name(),
                tag.attributes().collect::<Vec<_>>(),
                tag.namespaces().collect::<Vec<_>>()
            ),
            other => format!("{other:?}"),
        };
        out.push((token, reader.offset()));
    }
    Ok(out)
}

fuzz_target!(|data: &[u8]| {
    let [input @ .., step, window] = data else {
        return;
    };
    let limits = Limits::default();
    let whole = scan(input, &limits, tokens);
    let source = Pieces {
        bytes: input,
        step: usize::from(*step),
        at: 0,
    };
    let streamed = scan_read_with(source, &limits, usize::from(*window) + 1, tokens);
    assert_eq!(whole, streamed, "the streamed scan is the whole scan");
});
