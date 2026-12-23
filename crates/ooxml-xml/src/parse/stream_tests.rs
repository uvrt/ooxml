//! A part scanned from a stream ([`scan_read`]) against the same part scanned whole
//! ([`scan`]): the same tokens and the same errors, whatever the sizes the source hands its
//! bytes over in and the window the scan reads ahead (down to one byte, so that every item and
//! every character is cut somewhere).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{scan, scan_read_with, scan_stream_with, Scan, Token};
use crate::encoding::SEARCHED;
use crate::XmlError;
use ooxml_base::XmlLimits;
use std::io::{self, Read};

/// A source handing over at most `chunk` bytes per read.
pub(crate) struct Chunked<'a> {
    bytes: &'a [u8],
    chunk: usize,
}

impl<'a> Chunked<'a> {
    pub(crate) fn new(bytes: &'a [u8], chunk: usize) -> Self {
        Chunked { bytes, chunk }
    }
}

impl Read for Chunked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.chunk.min(buf.len()).min(self.bytes.len());
        buf[..n].copy_from_slice(&self.bytes[..n]);
        self.bytes = &self.bytes[n..];
        Ok(n)
    }
}

/// A token, owned.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Owned {
    Start(
        String,
        Option<String>,
        Vec<(String, Option<String>, String)>,
        Vec<(Option<String>, String)>,
    ),
    End,
    Text(String),
    Comment(String),
    Pi(String, String),
    Entity(String),
}

fn owned(token: &Token<'_>) -> Owned {
    match token {
        Token::Start(tag) => Owned::Start(
            tag.name().qualified().to_owned(),
            tag.name().namespace().map(str::to_owned),
            tag.attributes()
                .map(|(n, v)| (n.qualified().to_owned(), n.namespace().map(str::to_owned), v.to_owned()))
                .collect(),
            tag.namespaces()
                .map(|(p, u)| (p.map(str::to_owned), u.to_owned()))
                .collect(),
        ),
        Token::End => Owned::End,
        Token::Text(t) => Owned::Text((*t).to_owned()),
        Token::Comment(c) => Owned::Comment((*c).to_owned()),
        Token::Pi { target, data } => Owned::Pi((*target).to_owned(), (*data).to_owned()),
        Token::Entity(e) => Owned::Entity((*e).to_owned()),
    }
}

/// Every token to the end, with the offset after each.
fn all(reader: &mut Scan<'_>) -> Result<Vec<(Owned, usize)>, XmlError> {
    let mut tokens = Vec::new();
    while let Some(token) = reader.next()? {
        let token = owned(&token);
        tokens.push((token, reader.offset()));
    }
    Ok(tokens)
}

/// The whole part's scan.
pub(crate) fn whole(input: &[u8], limits: &XmlLimits) -> Result<Vec<(Owned, usize)>, XmlError> {
    scan(input, limits, all)
}

/// The streamed scan, `chunk` bytes per read and a window of `window`; and the most text it
/// held.
pub(crate) fn streamed(
    input: &[u8],
    limits: &XmlLimits,
    chunk: usize,
    window: usize,
) -> (Result<Vec<(Owned, usize)>, XmlError>, usize) {
    let mut peak = 0;
    let tokens = scan_read_with(Chunked::new(input, chunk), limits, window, |reader| {
        let tokens = all(reader);
        peak = reader.window_peak().unwrap_or(usize::MAX);
        tokens
    });
    (tokens, peak)
}

/// The streamed scan of `input` gives what its whole scan gives, at every chunk size.
pub(crate) fn alike(input: &[u8], limits: &XmlLimits, chunks: &[usize]) {
    let expected = whole(input, limits);
    for &chunk in chunks {
        let (got, _) = streamed(input, limits, chunk, chunk);
        assert_eq!(got, expected, "chunk {chunk}: {:?}", String::from_utf8_lossy(input));
    }
}

const CHUNKS: [usize; 6] = [1, 2, 3, 7, 4096, 1 << 20];

fn utf16(xml: &str, bom: bool, le: bool) -> Vec<u8> {
    let mut out = if bom {
        if le {
            vec![0xFF, 0xFE]
        } else {
            vec![0xFE, 0xFF]
        }
    } else {
        Vec::new()
    };
    out.extend(
        xml.encode_utf16()
            .flat_map(|w| if le { w.to_le_bytes() } else { w.to_be_bytes() }),
    );
    out
}

#[test]
fn a_stream_reads_what_the_whole_part_reads() {
    let limits = XmlLimits::default();
    for input in [
        "<a/>",
        "  <a/>  ",
        "<?xml version=\"1.0\"?>\n<!-- c --><a x='1'>t&amp;u<![CDATA[<v>]]>w\r\n<b/><c:d xmlns:c='u'><c:e c:f='&#65;'/></c:d><?p q\r\nr?>x</a><!-- after -->",
        "<w xmlns='m'><r><c r='A1' t='s'><v>0</v></c><c><f>SUM(A1)</f><v>1</v></c></r>\n<r/></w>",
        "<a xmlns='u' xmlns:p='v' p:x='1' y='a&#9;b&#10;c\td'><b xmlns=''><p:c/></b><p:d xmlns:p='w' p:e='2'/><p:f/></a>",
        "<a xml:lang='en' xmlns:xml='http://www.w3.org/XML/1998/namespace'>&lt;&gt;&quot;&apos;&#x1F600;</a>",
        "<a><!--x--><!--y-->t<?q?></a>",
        "<?xml version='1.0' standalone='no'?><!DOCTYPE a SYSTEM 'x>y.dtd'><a>t&e;u&f;<b>&g;</b></a>",
        "<?xml version='1.0' encoding='UTF-8'?><a b=\"x'>y\" c='q\"<r'>z</a>",
        "<a>\u{e9}t\u{e9} \u{1F600}\u{4e2d}\u{6587}<b k='\u{1F600}\u{e9}'>\u{20ac}</b><!--\u{e9}\u{1F600}--><![CDATA[\u{1F600}]]></a>",
        "<a>x\r\ny\rz\r\n\r\n<![CDATA[\r\n]]>\r</a>",
        "<a>]]]]]]]]]] ] ]] </a>",
        "<a>&#x000000000041;&#0000065;</a>",
        "<a><![CDATA[]]><![CDATA[]]>x<![CDATA[]]]]>y</a>",
        "<a  b = '1'   c\n=\n\"2\"\t></a   >",
        "<?xml version='1.0'?>\n\n<!--c1-->\n<?pi data?>\n<!DOCTYPE a>\n<a/>\n<!--c2-->\n<?pi2?>\n\n",
    ] {
        alike(input.as_bytes(), &limits, &CHUNKS);
    }
    let long_text = format!("<a>{}</a>", "lorem ipsum \u{e9}\r\n".repeat(3000));
    let long_attribute = format!("<a v='{}'/>", "x&amp;y ".repeat(3000));
    let long_comment = format!("<a><!--{}--></a>", "c".repeat(30_000));
    for input in [long_text, long_attribute, long_comment] {
        alike(input.as_bytes(), &limits, &[1, 7, 4096, 1 << 20]);
    }
}

/// A scanner the caller owns ([`scan_stream_with`]) reads what one lent to a closure reads,
/// read on from where it stood after being kept between reads.
#[test]
fn an_owned_streamed_scan_reads_what_a_lent_one_reads() {
    let limits = XmlLimits::default();
    let input = "<?xml version='1.0'?><a x='1'>t<b/><c>\u{e9}</c><!--k--></a>";
    for window in [1, 7, 4096] {
        let lent = scan_read_with(Chunked::new(input.as_bytes(), 3), &limits, window, all).unwrap();
        let mut owned_scan = scan_stream_with(Chunked::new(input.as_bytes(), 3), &limits, window).unwrap();
        let mut read = Vec::new();
        for _ in 0..2 {
            let token = owned(&owned_scan.next().unwrap().unwrap());
            read.push((token, owned_scan.offset()));
        }
        read.extend(all(&mut owned_scan).unwrap());
        assert_eq!(read, lent);
    }
    assert!(scan_stream_with(Chunked::new(b"\xff\xfe<", 3), &limits, 7).is_err());
}

#[test]
fn a_stream_meets_the_errors_the_whole_part_meets() {
    let limits = XmlLimits::default();
    for input in [
        "<a><b></a>",
        "<a>",
        "<a/><b/>",
        "<a/>x",
        "<a x='1' x='2'/>",
        "<a xmlns:p='u' xmlns:q='u' p:x='1' q:x='2'/>",
        "<p:a/>",
        "<a p:x='1'/>",
        "<a>&undefined;</a>",
        "<a x='&undefined;'/>",
        "<a>]]></a>",
        "<a>x]]>y</a>",
        "<a><!-- -- --></a>",
        "<a><!DOCTYPE></a>",
        "<a><?xml x?></a>",
        "<a xmlns:xml='other'/>",
        "<a xmlns:p=''/>",
        "<a:b:c/>",
        "<a b:c:d='1'/>",
        "<a x='<'/>",
        "<a x=1/>",
        "<a x='1'y='2'/>",
        "",
        "   ",
        "text",
        "<a>&amp</a>",
        "<a x='&amp'>;</a>",
        "<a>&#xD800;</a>",
        "<a x='unclosed/>",
        "<a><!-- unclosed",
        "<a><![CDATA[ unclosed",
        "<a><? unclosed",
        "<!DOCTYPE a [<!ENTITY e 'x'>]><a/>",
        "<!DOCTYPE a><!DOCTYPE a><a/>",
        "<?xml version='1.0'?><?xml version='1.0'?><a/>",
        "<?xml encoding='UTF-8'?><a/>",
        "<a/><!--",
        "<a></b>",
        "<a></a",
        "<a>x\u{1}</a>",
        "<a>\u{fffe}</a>",
    ] {
        alike(input.as_bytes(), &limits, &CHUNKS);
    }
    let many: String = (0..40).map(|k| format!(" a{k}='1'")).collect();
    alike(format!("<r{many} a3='2'/>").as_bytes(), &limits, &CHUNKS);
}

#[test]
fn a_stream_keeps_the_limits() {
    let input = "<a x='12345'><b><c>text &amp; more</c></b><!--c--><d y='1' z='2' w='3'/>tail</a>";
    let base = XmlLimits::default();
    for limits in [
        XmlLimits { max_depth: 2, ..base },
        XmlLimits { max_nodes: 4, ..base },
        XmlLimits { max_nodes: 7, ..base },
        XmlLimits {
            max_text_len: 5,
            ..base
        },
        XmlLimits {
            max_attribute_len: 3,
            ..base
        },
        XmlLimits {
            max_name_len: 0,
            ..base
        },
        XmlLimits {
            max_attributes: 2,
            ..base
        },
    ] {
        alike(input.as_bytes(), &limits, &CHUNKS);
    }
    // a text cut into pieces goes past its limit; a `]]>` later in the same run still comes
    // first, as in the whole part
    let limits = XmlLimits {
        max_text_len: 8,
        ..base
    };
    for input in [
        "<a>0123456789abcdef]]>xyz</a>",
        "<a>0123456789abcdef]]</a>",
        "<a>0123456789abcdef&amp;]]></a>",
        "<a>0123456789abcdef",
    ] {
        alike(input.as_bytes(), &limits, &CHUNKS);
    }
}

#[test]
fn a_stream_decodes_every_encoding_the_whole_part_does() {
    let limits = XmlLimits::default();
    let xml = "<?xml version='1.0' encoding='UTF-16'?><a xmlns='u'><b k='\u{e9}'>\u{1F600} t</b><b/>x</a>";
    let mut inputs = Vec::new();
    for (bom, le) in [(true, true), (true, false), (false, true), (false, false)] {
        inputs.push(utf16(xml, bom, le));
    }
    let mut odd = utf16(xml, true, true);
    odd.push(b'x');
    inputs.push(odd);
    let mut lone = utf16("<a>x</a>", true, true);
    lone.splice(6..6, [0x00, 0xD8]);
    inputs.push(lone);
    let mut high_at_end = utf16("<a/>", true, true);
    high_at_end.extend([0x00, 0xD8]);
    inputs.push(high_at_end);
    inputs.extend([
        b"\xEF\xBB\xBF<a>\xC3\xA9</a>".to_vec(),
        b"\xEF\xBB\xBF<a>\xC3</a>".to_vec(),
        b"<a>\xC3\xA9\xE2\x82</a>".to_vec(),
        b"<a>\xE2\x82".to_vec(),
        b"<?xml version='1.0' encoding='ISO-8859-1'?><a>\xE9\xFF</a>".to_vec(),
        b"<?xml version='1.0' encoding='US-ASCII'?><a>x</a>".to_vec(),
        b"<?xml version='1.0' encoding='US-ASCII'?><a>\xC3\xA9</a>".to_vec(),
        b"<?xml version='1.0' encoding='windows-1252'?><a/>".to_vec(),
        b"<?xml".to_vec(),
        b"<?x".to_vec(),
        b"\xFF".to_vec(),
    ]);
    for input in &inputs {
        alike(input, &limits, &CHUNKS);
    }
}

#[test]
fn a_stream_gives_the_earliest_kind_of_fault_as_the_whole_part_does() {
    let limits = XmlLimits::default();
    // an XML error first, then a character XML does not allow, then invalid UTF-8
    let mut input = b"<a><b></a>".to_vec();
    input.extend(b"x".repeat(5000));
    input.extend(b"\x01");
    input.extend(b"y".repeat(5000));
    input.extend(b"\xC3");
    alike(&input, &limits, &[1, 7, 4096]);
    assert!(matches!(whole(&input, &limits), Err(XmlError::Encoding(_))));
    // a US-ASCII part: the first byte that is not ASCII, wherever it is
    let mut ascii = b"<?xml version='1.0' encoding='ascii'?><a>\x01</a>".to_vec();
    ascii.extend(b"<!--".iter().chain(&b"z".repeat(3000)));
    ascii.extend(b"\xE9-->");
    alike(&ascii, &limits, &[1, 7, 4096]);
    // a UTF-16 part of an odd length, with an unpaired surrogate before
    let mut odd = utf16("<a>x</a>", true, true);
    odd.splice(6..6, [0x00, 0xDC]);
    odd.push(0);
    alike(&odd, &limits, &[1, 3, 4096]);
    assert_eq!(
        whole(&odd, &limits),
        Err(XmlError::Encoding("UTF-16 text of an odd number of bytes".into()))
    );
}

#[test]
fn a_streamed_scan_builds_elements_and_skips() {
    let input = "<a xmlns='u'><x/><b xmlns:p='v' p:k='1'>t<!--c--><c>&amp;</c><?p d?></b><e><f/>g</e><h/></a>";
    let read = |reader: &mut Scan<'_>| {
        let mut got = Vec::new();
        while let Some(token) = reader.next()? {
            let local = match &token {
                Token::Start(tag) => tag.name().local().to_owned(),
                _ => continue,
            };
            match local.as_str() {
                "b" => got.push(format!("{:?}", reader.element()?)),
                "e" => {
                    reader.skip()?;
                    got.push(format!("skipped to {}", reader.offset()));
                }
                other => got.push(other.to_owned()),
            }
        }
        Ok(got)
    };
    let expected = scan(input.as_bytes(), &XmlLimits::default(), read).unwrap();
    for chunk in CHUNKS {
        let got = scan_read_with(
            Chunked::new(input.as_bytes(), chunk),
            &XmlLimits::default(),
            chunk,
            read,
        )
        .unwrap();
        assert_eq!(got, expected, "chunk {chunk}");
    }
}

/// A source failing after `after` bytes.
struct Failing<'a>(&'a [u8], usize);

impl Read for Failing<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1 == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "made-up corrupt entry"));
        }
        let n = buf.len().min(self.0.len()).min(self.1);
        buf[..n].copy_from_slice(&self.0[..n]);
        self.0 = &self.0[n..];
        self.1 -= n;
        Ok(n)
    }
}

#[test]
fn a_source_error_is_a_read_error() {
    let input = format!("<a>{}</a>", "<b>x</b>".repeat(100));
    for after in [0, 3, 50] {
        let got = scan_read_with(Failing(input.as_bytes(), after), &XmlLimits::default(), 16, all);
        assert_eq!(
            got.unwrap_err(),
            XmlError::Read {
                kind: io::ErrorKind::InvalidData,
                message: "made-up corrupt entry".into()
            },
            "after {after}"
        );
    }
}

#[test]
fn a_streamed_part_is_held_a_window_at_a_time() {
    // a made-up sheet-like part of about 5 MB, read through a 64 KiB window
    let mut xml = String::from("<?xml version='1.0'?><w xmlns='m'><d>");
    for r in 0..40_000 {
        xml.push_str(&format!(
            "<r n='{r}'><c t='s'><v>{r}</v></c><c><f>SUM(A{r}:B{r})</f><v>{}</v></c><c t='str'><v>made-up text \u{e9}</v></c></r>",
            r * 3
        ));
    }
    xml.push_str("</d></w>");
    let window = 64 << 10;
    let (tokens, peak) = streamed(xml.as_bytes(), &XmlLimits::default(), 4096, window);
    assert_eq!(
        tokens.as_ref().map(Vec::len),
        whole(xml.as_bytes(), &XmlLimits::default()).as_ref().map(Vec::len)
    );
    assert!(xml.len() > 60 * window, "{}", xml.len());
    assert!(peak <= 3 * window, "peak {peak}");
    // a text far longer than the window is read a piece at a time
    let text = format!("<a>{}</a>", "made-up words \u{e9} ".repeat(200_000));
    let (tokens, peak) = streamed(text.as_bytes(), &XmlLimits::default(), 4096, window);
    assert_eq!(tokens.unwrap().len(), 3);
    assert!(peak <= 3 * window, "peak {peak}");
}

#[test]
fn markup_past_the_ceiling_is_refused() {
    // the one difference from a whole scan: a single item of markup longer than twice the
    // text and attribute limits together, never held
    let limits = XmlLimits {
        max_text_len: 10,
        max_attribute_len: 10,
        ..XmlLimits::default()
    };
    let comment = format!("<a><!--{}--></a>", "c".repeat(100));
    assert!(whole(comment.as_bytes(), &limits).is_ok());
    let ceiling = XmlError::Limit {
        what: "markup length in a streamed part",
        limit: 40,
    };
    assert_eq!(streamed(comment.as_bytes(), &limits, 4, 4).0, Err(ceiling.clone()));
    let padded = format!("<a{}x='1'/>", " ".repeat(100));
    assert_eq!(streamed(padded.as_bytes(), &limits, 4, 4).0, Err(ceiling));
    // markup within the ceiling, and a window larger than it, are read as whole
    alike(format!("<a><!--{}--></a>", "c".repeat(30)).as_bytes(), &limits, &[1, 4]);
    assert_eq!(
        streamed(comment.as_bytes(), &limits, 4, 4096).0,
        whole(comment.as_bytes(), &limits)
    );
}

/// A part whose declaration is `len` bytes long, blanks before its end.
fn declared(len: usize) -> String {
    let (start, end) = ("<?xml version='1.0'", "?>");
    format!("{start}{}{end}<a/>", " ".repeat(len - start.len() - end.len()))
}

#[test]
fn a_declaration_is_searched_once_however_it_is_read() {
    let limits = XmlLimits::default();
    for len in [4096, 8192] {
        let input = declared(len);
        let expected = whole(input.as_bytes(), &limits);
        assert!(expected.is_ok());
        for piece in [1, 2, 16] {
            SEARCHED.set(0);
            assert_eq!(streamed(input.as_bytes(), &limits, piece, 256).0, expected);
            let searched = SEARCHED.get();
            // each byte once, and the last of each read again (it may begin the `?>`)
            assert!(
                searched <= len + len / piece + piece,
                "{searched} bytes searched for a declaration of {len} read by {piece}"
            );
        }
    }
}

#[test]
fn a_declaration_past_the_ceiling_is_refused_where_it_was() {
    let limits = XmlLimits {
        max_text_len: 20,
        max_attribute_len: 20,
        ..XmlLimits::default()
    };
    let limit = 80;
    for piece in [1, 2, 3, 7, 16] {
        // what was read when the ceiling was passed: refused unless the end is in it
        let passed = (limit / piece + 1) * piece;
        for len in limit - 1..=passed + 1 {
            let input = declared(len);
            let expected = if len <= passed {
                whole(input.as_bytes(), &limits)
            } else {
                Err(XmlError::Limit {
                    what: "markup length in a streamed part",
                    limit,
                })
            };
            assert_eq!(expected.is_ok(), len <= passed);
            let got = streamed(input.as_bytes(), &limits, piece, piece).0;
            assert_eq!(got, expected, "a declaration of {len} read by {piece}");
        }
    }
}
