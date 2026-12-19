//! StreamedPackage against the in-memory Package over the oracle's packages, and on
//! made-up packages: media described from a prefix, one part read alone.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_opc::media::ImageFormat;
use ooxml_opc::{Limits, Package, StreamError, StreamedPackage};
use ooxml_zip::{Archive, InMemory, Method, NewEntry, ReadAt, Writer};
use std::io::{self, Read};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Every file of the oracle's case and host inputs: the streamed package lists what the
/// in-memory one lists (names, content types, every part's relationships), or both refuse.
#[test]
fn listing_equals_the_in_memory_package_for_every_oracle_input() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ooxml-oracle");
    let limits = Limits::default();
    let mut compared = 0;
    for folder in ["cases/inputs", "host/inputs"] {
        let mut paths: Vec<_> = std::fs::read_dir(root.join(folder))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        paths.sort();
        for path in paths {
            let bytes = std::fs::read(&path).unwrap();
            let name = path.display();
            let memory = Package::open(Arc::from(&bytes[..]), &limits);
            let streamed = StreamedPackage::open(InMemory(Arc::<[u8]>::from(&bytes[..])), &limits);
            let (memory, streamed) = match (memory, streamed) {
                (Ok(m), Ok(s)) => (m, s),
                (Err(_), Err(_)) => continue,
                (Ok(m), Err(StreamError::NotOpc(_))) => {
                    assert!(!m.has_part("[Content_Types].xml"), "{name}");
                    continue;
                }
                (m, s) => panic!("{name}: in memory {:?}, streamed {:?}", m.err(), s.err()),
            };
            assert_eq!(streamed.part_names(), memory.part_names(), "{name}");
            let types = memory.content_types().unwrap();
            assert_eq!(streamed.content_types(), &types, "{name}");
            for part in std::iter::once("").chain(memory.part_names().iter().map(String::as_str)) {
                assert_eq!(
                    streamed.relationships(part).ok(),
                    memory.relationships(part).ok(),
                    "{name}: {part}"
                );
                assert_eq!(streamed.content_type(part), types.of(part));
            }
            compared += 1;
        }
    }
    assert!(compared > 900, "{compared} packages compared");
}

/// Bytes in memory that log every positioned read.
#[derive(Clone)]
struct Logged {
    bytes: Arc<[u8]>,
    reads: Arc<Mutex<Vec<Range<u64>>>>,
}

impl Logged {
    fn new(bytes: &[u8]) -> Logged {
        Logged {
            bytes: Arc::from(bytes),
            reads: Arc::default(),
        }
    }

    /// The reads since the last call.
    fn take(&self) -> Vec<Range<u64>> {
        std::mem::take(&mut *self.reads.lock().unwrap())
    }
}

impl ReadAt for Logged {
    fn len(&self) -> io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        let n = InMemory(&self.bytes[..]).read_at(buf, at)?;
        self.reads.lock().unwrap().push(at..at + n as u64);
        Ok(n)
    }
}

/// Made-up data that deflate cannot shrink much.
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn png(w: u32, h: u32, len: usize) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend(noise(len - b.len(), 7));
    b
}

/// A JPEG whose frame header follows `app` bytes of metadata segments.
fn jpeg(w: u16, h: u16, app: usize, len: usize) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8];
    let mut left = app;
    while left > 0 {
        let n = left.min(60_000);
        b.extend([0xFF, 0xE1]);
        b.extend(((n + 2) as u16).to_be_bytes());
        b.extend(noise(n, 11));
        left -= n;
    }
    b.extend([0xFF, 0xC0, 0, 17, 8]);
    b.extend(h.to_be_bytes());
    b.extend(w.to_be_bytes());
    b.extend(noise(len - b.len(), 13));
    b
}

const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Default Extension="bmp" ContentType="image/bmp"/><Default Extension="webp" ContentType="image/webp"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const DOC_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="https://example.com/far.png" TargetMode="External"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId4" Type="http://purl.oclc.org/ooxml/officeDocument/relationships/image" Target="media/image2.jpeg"/></Relationships>"#;

/// A made-up document with pictures of every sized format, the big ones megabytes long.
fn made_up() -> Vec<u8> {
    let gif = {
        let mut b = b"GIF89a\x07\0\x05\0".to_vec();
        b.extend(noise(100, 3));
        b
    };
    let bmp = {
        let mut b = b"BM".to_vec();
        b.resize(18, 0);
        b.extend(12i32.to_le_bytes());
        b.extend((-9i32).to_le_bytes());
        b.extend(noise(2000, 5));
        b
    };
    let webp = {
        let mut b = b"RIFF\0\0\0\0WEBPVP8L".to_vec();
        b.resize(21, 0);
        b.extend((63u32 | (31 << 14)).to_le_bytes());
        b.extend(noise(500, 9));
        b
    };
    let document = format!(
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}</w:body></w:document>",
        "<w:p><w:r><w:t>Made-up text.</w:t></w:r></w:p>".repeat(20_000)
    );
    let parts: Vec<(&str, Vec<u8>, Method)> = vec![
        ("[Content_Types].xml", TYPES.into(), Method::Deflated),
        ("_rels/.rels", ROOT_RELS.into(), Method::Deflated),
        ("word/document.xml", document.into_bytes(), Method::Deflated),
        ("word/_rels/document.xml.rels", DOC_RELS.into(), Method::Deflated),
        (
            "word/styles.xml",
            b"<w:styles xmlns:w=\"urn:w\"/>".to_vec(),
            Method::Deflated,
        ),
        ("word/media/image1.png", png(640, 480, 6 << 20), Method::Stored),
        (
            "word/media/image2.jpeg",
            jpeg(300, 200, 150_000, 3 << 20),
            Method::Deflated,
        ),
        ("word/media/image3.gif", gif, Method::Deflated),
        ("word/media/image4.bmp", bmp, Method::Deflated),
        ("word/media/image5.webp", webp, Method::Stored),
    ];
    let mut w = Writer::new();
    for (name, data, method) in parts {
        let entry = NewEntry {
            name: name.into(),
            method,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, &data).unwrap();
    }
    w.finish(b"").unwrap()
}

/// Where each part's local header and stored data lie.
fn entry_spans(bytes: &[u8]) -> Vec<(String, Range<u64>)> {
    let memory = Archive::read(Arc::from(bytes), &Limits::default().zip).unwrap();
    memory
        .entries()
        .iter()
        .map(|e| {
            let stored = memory.stored_data(e).unwrap();
            let start = (stored.as_ptr() as usize - memory.bytes().unwrap().as_ptr() as usize) as u64;
            (e.meta().name.clone(), start..start + stored.len() as u64)
        })
        .collect()
}

#[test]
fn media_are_described_from_a_prefix() {
    let bytes = made_up();
    let source = Logged::new(&bytes);
    let package = StreamedPackage::open(source.clone(), &Limits::default()).unwrap();
    source.take();
    let media = package.media_parts(false).unwrap();
    let read: u64 = source.take().iter().map(|r| r.end - r.start).sum();
    let found: Vec<_> = media
        .iter()
        .map(|m| (m.part.as_str(), m.content_type.as_deref().unwrap(), m.format, m.pixels))
        .collect();
    assert_eq!(
        found,
        [
            (
                "word/media/image1.png",
                "image/png",
                Some(ImageFormat::Png),
                Some((640, 480))
            ),
            (
                "word/media/image2.jpeg",
                "image/jpeg",
                Some(ImageFormat::Jpeg),
                Some((300, 200))
            ),
            (
                "word/media/image3.gif",
                "image/gif",
                Some(ImageFormat::Gif),
                Some((7, 5))
            ),
            (
                "word/media/image4.bmp",
                "image/bmp",
                Some(ImageFormat::Bmp),
                Some((12, 9))
            ),
            (
                "word/media/image5.webp",
                "image/webp",
                Some(ImageFormat::WebP),
                Some((64, 32))
            ),
        ]
    );
    assert_eq!(media[0].size, 6 << 20);
    assert_eq!(media[0].compressed_size, 6 << 20);
    assert!(media[1].compressed_size > 0 && media[1].size == 3 << 20);
    // 9 MB of pictures: the PNG's header, the JPEG's metadata to its frame header (and the
    // inflater's read-ahead), the small ones
    assert!(read < 600_000, "{read} bytes read");
    // the pictures the document points at: internal by part, external flagged
    let links = package.image_links("word/document.xml").unwrap();
    let links: Vec<_> = links
        .iter()
        .map(|r| (r.id.as_str(), r.target_part.as_deref(), r.external))
        .collect();
    assert_eq!(
        links,
        [
            ("rId1", Some("word/media/image1.png"), false),
            ("rId2", None, true),
            ("rId4", Some("word/media/image2.jpeg"), false)
        ]
    );
    assert_eq!(package.media("word/media/none.png").unwrap(), None);
    // a part that is no picture: described without format or size
    let styles = package.media("word/styles.xml").unwrap().unwrap();
    assert_eq!((styles.format, styles.pixels), (None, None));
}

#[test]
fn a_digest_is_of_the_uncompressed_bytes_and_kept() {
    use sha2::{Digest, Sha256};
    let bytes = made_up();
    let source = Logged::new(&bytes);
    let package = StreamedPackage::open(source.clone(), &Limits::default()).unwrap();
    assert!(package.media_parts(false).unwrap().iter().all(|m| m.sha256.is_none()));
    assert_eq!(package.digest_kept("word/media/image2.jpeg"), None);
    let jpeg = package.read("word/media/image2.jpeg").unwrap().unwrap();
    let expected: [u8; 32] = Sha256::digest(&jpeg).into();
    source.take();
    assert_eq!(package.digest("/word/media/image2.jpeg").unwrap(), Some(expected));
    assert!(!source.take().is_empty());
    // kept: asked again (any spelling), nothing is read
    assert_eq!(package.digest("word/media/image2.jpeg").unwrap(), Some(expected));
    assert_eq!(package.digest_kept("word/media/image2.jpeg"), Some(expected));
    assert!(source.take().is_empty());
    assert_eq!(package.digest("word/media/none.png").unwrap(), None);
    // described: each part once, in archive order, those missing left out
    let described = package
        .describe(
            [
                "word/media/image2.jpeg",
                "word/media/none.png",
                "/word/media/image1.png",
                "word/media/image2.jpeg",
            ],
            true,
        )
        .unwrap();
    let parts: Vec<_> = described.iter().map(|m| m.part.as_str()).collect();
    assert_eq!(parts, ["word/media/image1.png", "word/media/image2.jpeg"]);
    assert_eq!(described[1].sha256, Some(expected));
    let all = package.media_parts(true).unwrap();
    assert!(all.iter().all(|m| m.sha256.is_some()));
    assert_eq!(all[1].sha256, Some(expected));
}

#[test]
fn reading_one_part_reads_no_other() {
    let bytes = made_up();
    let spans = entry_spans(&bytes);
    let source = Logged::new(&bytes);
    let package = StreamedPackage::open(source.clone(), &Limits::default()).unwrap();
    source.take();
    let mut text = String::new();
    package
        .reader("/word/document.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text.len() as u64, package.entry("word/document.xml").unwrap().size);
    let (_, own) = spans.iter().find(|(n, _)| n == "word/document.xml").unwrap();
    let reads = source.take();
    assert!(!reads.is_empty());
    for read in reads {
        assert!(
            own.start <= read.start && read.end <= own.end,
            "{read:?} outside {own:?}"
        );
    }
    // the reader outlives the package and reads on another thread
    let reader = package.reader("word/styles.xml").unwrap();
    drop(package);
    let styles = std::thread::spawn(move || io::read_to_string(reader).unwrap())
        .join()
        .unwrap();
    assert!(styles.starts_with("<w:styles"));
}

#[test]
fn the_limits_are_the_ones_given() {
    // the archive's limits bound the package (no other cap on its size); a tighter entry
    // limit refuses it, by kind
    let bytes = made_up();
    let package = StreamedPackage::open(InMemory(bytes.clone()), &Limits::default()).unwrap();
    assert_eq!(package.part_names().len(), 10);
    let mut tight = Limits::default();
    tight.zip.max_entry_size = 1 << 20;
    assert!(matches!(
        StreamedPackage::open(InMemory(bytes.clone()), &tight).unwrap_err(),
        StreamError::Limit { what: _, limit } if limit == 1 << 20
    ));
}
