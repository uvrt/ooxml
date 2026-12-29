//! Another editor's version that comes in where this document took a picture, its file or its relationship away since
//! their base ([`ooxml_opc::brought`]): what they show comes with its file, what went here stays away, a file of ours
//! that took a name keeps its own content under another.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::copied_files::{copy, dangling, delete, destination, link, open, picture, run, shown, FILE, HEADER};
use crate::foreign::png;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_store::Snapshot;
use ooxml_word_edit::{ChartParts, CopySource, Editor, InsertChart, RevisionPolicy, WordDoc};
use std::sync::Arc;

fn received(ours: &Editor, base: &Snapshot<WordDoc>, edit: impl Fn(&Editor)) -> usize {
    let bytes: Arc<[u8]> = base.doc().package().save().unwrap().into();
    let other = open(Package::open(bytes, &Limits::default()).unwrap());
    edit(&other);
    let theirs: Arc<[u8]> = other.store().snapshot().doc().package().save().unwrap().into();
    let theirs = Package::open(theirs, &Limits::default()).unwrap();
    ours.receive("Ada", base.seq(), theirs).unwrap().handed_back.len()
}

/// The images `part` shows, in document order, by their bytes.
fn images(editor: &Editor, part: &str) -> Vec<Arc<[u8]>> {
    let head = editor.store().snapshot();
    let package = head.doc().package();
    let text = String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap();
    let rels = package.relationships(part).unwrap();
    let ids = text.split("r:embed=\"").skip(1).map(|s| s.split('"').next().unwrap());
    let target = |id: &str| rels.get(id).unwrap().target_part.clone().unwrap();
    ids.map(|id| package.read(&target(id)).unwrap().unwrap()).collect()
}

const BODY: &str = "word/document.xml";

/// Another editor's version shows a picture from a file taken away here since their base: the file comes with it.
#[test]
fn a_picture_of_theirs_brings_the_file_taken_away_here() {
    let ours = destination();
    let base = ours.store().snapshot();
    run(&ours, &delete(HEADER));
    assert_eq!(received(&ours, &base, |x| run(x, &copy("end"))), 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
    assert_eq!(images(&ours, BODY), [png([10, 10, 200]), shown()]);
}

/// The same where a picture added here since took the file's name: each shows its own.
#[test]
fn a_picture_of_theirs_brings_its_file_past_one_of_ours_under_its_name() {
    let ours = destination();
    let base = ours.store().snapshot();
    let new = png([10, 200, 10]);
    run(&ours, &delete(HEADER));
    run(&ours, &picture("header1/p:4D5E6F01", Arc::clone(&new)));
    let handed_back = received(&ours, &base, |x| run(x, &copy("end")));
    assert_eq!(handed_back, 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
    assert_eq!(images(&ours, BODY), [png([10, 10, 200]), shown()]);
    assert_eq!(images(&ours, "word/header1.xml"), [new]);
}

/// A picture taken away here stays away where their version changes its part's relationships for something else.
#[test]
fn a_picture_taken_away_here_does_not_come_back_with_their_link() {
    let ours = destination();
    run(&ours, &picture("p:1A2B3C08", png([1, 2, 3])));
    let base = ours.store().snapshot();
    run(&ours, &delete("p:1A2B3C08"));
    let handed_back = received(&ours, &base, |x| {
        run(x, &link("p:1A2B3C01", "https://example.com/theirs"))
    });
    assert_eq!(handed_back, 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
    assert_eq!(images(&ours, BODY), [png([10, 10, 200])]);
    assert_eq!(
        ours.store()
            .snapshot()
            .doc()
            .package()
            .part_names()
            .iter()
            .filter(|p| p.ends_with(".png"))
            .count(),
        2
    );
}

/// A picture replaced here (its relationship's id and file name given to the new one) keeps the new one.
#[test]
fn a_picture_replaced_here_keeps_its_image_past_their_link() {
    let ours = destination();
    run(&ours, &picture("p:1A2B3C08", png([1, 2, 3])));
    let base = ours.store().snapshot();
    run(&ours, &delete("p:1A2B3C08"));
    run(&ours, &picture("p:1A2B3C08", png([4, 5, 6])));
    let handed_back = received(&ours, &base, |x| {
        run(x, &link("p:1A2B3C01", "https://example.com/theirs"))
    });
    assert_eq!(handed_back, 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
    assert_eq!(images(&ours, BODY), [png([10, 10, 200]), png([4, 5, 6])]);
}

/// The same where their version shows the old picture once more in the same part, by the relationship ours gave the
/// new one.
#[test]
fn a_picture_replaced_here_and_shown_again_by_theirs_are_both_there() {
    let ours = destination();
    let (old, new) = (png([1, 2, 3]), png([4, 5, 6]));
    run(&ours, &picture("p:1A2B3C08", Arc::clone(&old)));
    let base = ours.store().snapshot();
    run(&ours, &delete("p:1A2B3C08"));
    run(&ours, &picture("p:1A2B3C08", Arc::clone(&new)));
    let mut again = copy("end");
    again.source = CopySource::Own;
    again.range = ooxml_word_edit::CopyRange::Blocks("p:1A2B3C08".to_owned());
    assert_eq!(received(&ours, &base, |x| run(x, &again)), 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
    assert_eq!(images(&ours, BODY), [png([10, 10, 200]), new, old]);
}

/// A link of ours that reuses the relationship of one they took away keeps it.
#[test]
fn a_link_of_ours_keeps_the_relationship_theirs_took_away() {
    let ours = destination();
    let base = ours.store().snapshot();
    run(&ours, &link("p:1A2B3C08", "https://example.com/"));
    assert_eq!(received(&ours, &base, |x| run(x, &delete("p:1A2B3C09"))), 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
}

/// A file of ours moved to a name of its own is so named everywhere, and stays there: when the same version comes in
/// once more, and when their next one, made from the merged document, does.
#[test]
fn a_file_moved_out_of_the_way_moves_once() {
    let ours = destination();
    let base = ours.store().snapshot();
    let new = png([10, 200, 10]);
    run(&ours, &delete(HEADER));
    run(&ours, &picture("header1/p:4D5E6F01", Arc::clone(&new)));
    let names = |editor: &Editor| {
        let head = editor.store().snapshot();
        let package = head.doc().package();
        let named = package.part_names().into_iter().filter(|p| p.contains("/media/"));
        let types = package.content_types().unwrap();
        named
            .map(|p| (types.of(&p).unwrap().to_owned(), package.read(&p).unwrap().unwrap(), p))
            .collect::<Vec<_>>()
    };
    received(&ours, &base, |x| run(x, &copy("end")));
    let first = names(&ours);
    assert_eq!(first.len(), 3, "{first:?}");
    assert!(first.iter().all(|(kind, _, _)| kind == "image/png"));
    assert!(first.iter().any(|(_, bytes, name)| name == FILE && *bytes == shown()));
    let merged = ours.store().snapshot();
    received(&ours, &merged, |x| {
        run(x, &link("p:1A2B3C01", "https://example.com/theirs"))
    });
    assert_eq!(names(&ours), first);
    let merged = ours.store().snapshot();
    received(&ours, &merged, |x| run(x, &copy("end")));
    assert_eq!(names(&ours), first);
    assert_eq!(dangling(&ours), Vec::<String>::new());
    assert_eq!(images(&ours, "word/header1.xml"), [new]);
}

/// A made-up chart: `name` as its content and its workbook's.
struct Chart(&'static str);

impl ChartParts for Chart {
    fn parts(&self, _part: &str, workbook_rel: &str) -> ooxml_word_edit::Result<(ooxml_xml::Tree, Arc<[u8]>)> {
        let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let xml = format!(
            r#"<c xmlns:r="{r}" name="{}"><data r:id="{workbook_rel}"/></c>"#,
            self.0
        );
        let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        Ok((tree, Arc::from(self.0.as_bytes())))
    }
}

/// Another editor's version shows a chart again that was taken away here: it comes with its workbook, whether or not a
/// new chart took its name here; the new one keeps its own.
#[test]
fn a_chart_of_theirs_comes_back_past_a_new_one_of_ours() {
    let chart = |name, at: &str| InsertChart {
        at: ooxml_word_model::address::Address::from(at.to_owned()),
        chart: Chart(name),
        size: (100.0, 80.0),
        policy: RevisionPolicy::Untracked,
    };
    for replaced in [false, true] {
        let ours = destination();
        run(&ours, &chart("old", "p:1A2B3C08@0"));
        let base = ours.store().snapshot();
        // theirs moves the chart's text to the header, with a relationship of its own to the same part
        let saved = Package::open(base.doc().package().save().unwrap().into(), &Limits::default()).unwrap();
        let text = |part: &str| String::from_utf8(saved.read(part).unwrap().unwrap().to_vec()).unwrap();
        let header = text("word/header1.xml");
        let body = text(BODY);
        let from = body.find("<c:chart").unwrap();
        let shown = &body[from..from + body[from..].find("/>").unwrap() + 2];
        let id = shown.split("r:id=\"").nth(1).unwrap().split('"').next().unwrap();
        let header = header.replacen("</w:r>", &format!("{}</w:r>", shown.replace(id, "rIdTheirs")), 1);
        let rel = r#"<Relationship Id="rIdTheirs" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart1.xml"/></Relationships>"#;
        let rels = text("word/_rels/header1.xml.rels").replace("</Relationships>", rel);
        let theirs = [("word/header1.xml", header), ("word/_rels/header1.xml.rels", rels)]
            .into_iter()
            .fold(saved.clone(), |p, (part, text)| {
                p.with_bytes(part, Arc::from(text.into_bytes()))
            });
        let theirs = Package::open(theirs.save().unwrap().into(), &Limits::default()).unwrap();
        run(&ours, &delete("p:1A2B3C08"));
        if replaced {
            run(&ours, &chart("new", "p:1A2B3C08"));
        }
        let arrived = ours.receive("Ada", base.seq(), theirs).unwrap();
        assert_eq!(arrived.handed_back.len(), 0);
        assert_eq!(dangling(&ours), Vec::<String>::new());
        let head = ours.store().snapshot();
        let package = head.doc().package();
        // each chart a place shows, with its workbook
        let charts = |part: &str| -> Vec<(String, String)> {
            let of = |part: &str, kind: &str| -> Vec<String> {
                let rels = package.relationships(part).unwrap();
                let found = rels.iter().filter(|r| r.rel_type.ends_with(kind));
                found.filter_map(|r| r.target_part.clone()).collect()
            };
            let read = |part: &str| String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
            let one = |chart: &String| {
                let named = read(chart)
                    .split("name=\"")
                    .nth(1)
                    .unwrap()
                    .split('"')
                    .next()
                    .unwrap()
                    .to_owned();
                (named, read(&of(chart, "/package")[0]))
            };
            of(part, "/chart").iter().map(one).collect()
        };
        let same = |name: &str| (name.to_owned(), name.to_owned());
        assert_eq!(charts("word/header1.xml"), [same("old")]);
        let new = if replaced { vec![same("new")] } else { Vec::new() };
        assert_eq!(charts(BODY), new);
    }
}
