#![allow(clippy::unwrap_used, clippy::expect_used)]

// Made-up decks: test_golden's pilot-retrospective.pptx (four slides, 256-259, the third with
// notes; no sections, no creation ids), changed as each test needs.

use super::*;
use crate::provenance::tags::{self, FACTS_TAG};
use ooxml_opc::Limits;
use std::cell::RefCell;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
);
const PRES: &str = "ppt/presentation.xml";
const TOP: u32 = crate::MAX_SLIDE_ID;
const SAVE: &str = "a1b2c3-7";
const BASE: &str = "0f1e2d3c";

fn deck() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

fn xml(package: &Package, part: &str) -> String {
    String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap()
}

fn with_text(package: &Package, part: &str, old: &str, new: &str) -> Package {
    let was = xml(package, part);
    assert!(was.contains(old), "{part}: {old}");
    package.with_bytes(part, Arc::from(was.replacen(old, new, 1).into_bytes()))
}

/// The deck with two sections: slides 256-257 in "Intro", 258-259 in "Body".
fn sectioned() -> Package {
    with_text(
        &deck(),
        PRES,
        "</p:presentation>",
        r#"<p:extLst><p:ext uri="{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><p14:section name="Intro" id="{11111111-2222-3333-4444-555555555555}"><p14:sldIdLst><p14:sldId id="256"/><p14:sldId id="257"/></p14:sldIdLst></p14:section><p14:section name="Body" id="{66666666-7777-8888-9999-AAAAAAAAAAAA}"><p14:sldIdLst><p14:sldId id="258"/><p14:sldId id="259"/></p14:sldIdLst></p14:section></p14:sectionLst></p:ext></p:extLst></p:presentation>"#,
    )
}

fn plan(entries: &[Entry]) -> Plan<'_> {
    Plan {
        save: SAVE,
        base: BASE,
        entries,
    }
}

fn copies(now: &Package, base: &Package, entries: &[Entry]) -> Package {
    with_copies(now, base, &plan(entries), None).unwrap()
}

/// The deck's slides: `(id, part)` in list order.
fn slides(package: &Package) -> Vec<(u32, String)> {
    Deck::read(package.clone())
        .unwrap()
        .slides()
        .iter()
        .map(|s| (s.id, s.part.clone()))
        .collect()
}

/// Every part but `docProps/app.xml` alike: XML parts as written, others byte for byte.
fn assert_same_parts(left: &Package, right: &Package) {
    let names = |p: &Package| {
        let mut names = p.part_names();
        names.retain(|n| n != "docProps/app.xml");
        names.sort();
        names
    };
    assert_eq!(names(left), names(right));
    for name in names(left) {
        match (left.tree(&name), right.tree(&name)) {
            (Ok(Some(a)), Ok(Some(b))) => assert_eq!(
                String::from_utf8(a.write()).unwrap(),
                String::from_utf8(b.write()).unwrap(),
                "{name}"
            ),
            _ => assert_eq!(left.read(&name).unwrap(), right.read(&name).unwrap(), "{name}"),
        }
    }
}

#[test]
fn a_mark_is_kept_and_read_back_as_a_slide_tag() {
    let mark = Marker {
        kind: Kind::Removed,
        of: 258,
        save: SAVE.into(),
        base: BASE.into(),
    };
    assert_eq!(
        mark.record(),
        r#"{"v":1,"kind":"removed","of":258,"save":"a1b2c3-7","base":"0f1e2d3c"}"#
    );
    let part = "ppt/slides/slide2.xml";
    let marked = marker::stored(&deck(), part, Some(&mark)).unwrap();
    assert_eq!(marker::read(&marked, part).unwrap(), Some(mark.clone()));
    let slide = xml(&marked, part);
    assert!(slide.contains("</p:spTree><p:custDataLst><p:tags r:id="), "{slide}");
    assert_eq!(marker::read(&deck(), part).unwrap(), None);
    let unmarked = marker::stored(&marked, part, None).unwrap();
    assert_eq!(marker::read(&unmarked, part).unwrap(), None);
    // another version's record, or one that does not parse, is no mark
    assert_eq!(Marker::parse(&mark.record().replace(r#""v":1"#, r#""v":2"#)), None);
    assert_eq!(Marker::parse("{not json"), None);
    assert_eq!(Marker::parse(&mark.record().replace("removed", "moved")), None);
}

#[test]
fn copies_go_last_hidden_marked_and_numbered_from_the_top() {
    let out = copies(&deck(), &deck(), &[Entry::New { now: 257 }, Entry::New { now: 259 }]);
    let listed = slides(&out);
    assert_eq!(
        listed.iter().map(|s| s.0).collect::<Vec<_>>(),
        [256, 257, 258, 259, TOP, TOP - 1]
    );
    assert_eq!(listed[4].1, "ppt/slides/slide5.xml");
    assert_eq!(listed[5].1, "ppt/slides/slide6.xml");
    let copy = xml(&out, "ppt/slides/slide5.xml");
    assert!(copy.contains(r#" show="0""#), "{copy}");
    let mark = marker::read(&out, "ppt/slides/slide5.xml").unwrap().unwrap();
    assert_eq!(
        mark,
        Marker {
            kind: Kind::New,
            of: 257,
            save: SAVE.into(),
            base: BASE.into()
        }
    );
    // the original is untouched
    assert_eq!(
        text(&out, "ppt/slides/slide2.xml"),
        text(&deck(), "ppt/slides/slide2.xml")
    );
}

#[test]
fn a_new_slide_copy_has_all_its_text_inserted_and_a_label_back_to_it() {
    let out = copies(&deck(), &deck(), &[Entry::New { now: 257 }]);
    let copy = xml(&out, "ppt/slides/slide5.xml");
    for words in ["Agenda", "What we set out to do", "Next steps"] {
        let run = format!(
            r#"<a:rPr lang="en-US" b="1"><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></a:rPr><a:t>{words}</a:t>"#
        );
        assert!(copy.contains(&run), "{words}: {copy}");
    }
    // the label: last in the tree, light-filled, its banner jumping to slide 2
    let label_at = copy.find("New slide (slide 2)").unwrap();
    assert!(
        copy[..label_at].contains(r#"<p:cNvPr id="4" name="TextBox 3">"#),
        "{copy}"
    );
    assert!(copy.contains(r#"<a:srgbClr val="FFF2CC"/>"#), "{copy}");
    assert!(copy.contains(r#"sz="1200" b="1" dirty="0"><a:latin typeface="+mn-lt"/><a:hlinkClick r:id="#));
    assert!(copy.contains(r#"action="ppaction://hlinksldjump"/>"#), "{copy}");
    let rels = out.relationships("ppt/slides/slide5.xml").unwrap();
    let jump = rels
        .iter()
        .find(|r| r.rel_type.ends_with("/slide"))
        .expect("a slide relationship");
    assert_eq!(jump.target_part.as_deref(), Some("ppt/slides/slide2.xml"));
    assert!(copy.contains(&format!(r#"<a:hlinkClick r:id="{}""#, jump.id)), "{copy}");
}

#[test]
fn a_removed_slide_comes_from_the_base_struck_with_its_notes() {
    let now = with_removed(&deck(), PRES, 258).unwrap().package;
    let out = copies(&now, &deck(), &[Entry::Removed { base: 258 }]);
    let listed = slides(&out);
    assert_eq!(listed.iter().map(|s| s.0).collect::<Vec<_>>(), [256, 257, 259, TOP]);
    let part = &listed[3].1;
    let copy = xml(&out, part);
    assert!(copy.contains(r#" show="0""#), "{copy}");
    assert!(copy.contains(r#"strike="sngStrike""#), "{copy}");
    assert!(copy.contains(r#"<a:srgbClr val="C00000"/>"#), "{copy}");
    assert!(copy.contains(">Lessons learned</a:t>"), "{copy}");
    assert!(copy.contains("Slide removed (was slide 3)"), "{copy}");
    assert!(!copy.contains("hlinkClick"), "nothing to jump back to: {copy}");
    let rels = out.relationships(part).unwrap();
    assert!(rels.iter().any(|r| r.rel_type.ends_with("/notesSlide")), "{rels:?}");
    let mark = marker::read(&out, part).unwrap().unwrap();
    assert_eq!((mark.kind, mark.of), (Kind::Removed, 258));
    // and taking the copies out gives the saved deck back
    let cleaned = without_copies(&out).unwrap();
    assert_same_parts(&cleaned.package, &now);
}

#[test]
fn templates_a_removed_slides_copy_brought_go_with_it() {
    // the saved version lacks the removed slide's layout (by name) and has no notes master:
    // its copy brings both in, tagged, and taking the copies out takes them out again
    let base = deck();
    let entry = Deck::read(base.clone()).unwrap().slide(258).cloned().unwrap();
    let layout = entry.layout.clone().unwrap();
    let now = with_removed(&base, PRES, 258).unwrap().package;
    let now = crate::layout_list::with_layout_renamed(&now, &layout, "Not the same name").unwrap();
    let master = Deck::read(base.clone())
        .unwrap()
        .notes_master_of(entry.notes.as_deref().unwrap())
        .unwrap()
        .to_owned();
    let now = brought::without_entry(&now, PRES, "notesMasterIdLst", "notesMasterId", &master).unwrap();
    assert!(!now.has_part(&master));
    let out = copies(&now, &base, &[Entry::Removed { base: 258 }]);
    let came: Vec<String> = brought::templates(&out)
        .difference(&brought::templates(&now))
        .cloned()
        .collect();
    assert!(came.iter().any(|p| p.starts_with("ppt/slideLayouts/")), "{came:?}");
    assert!(came.iter().any(|p| p.starts_with("ppt/notesMasters/")), "{came:?}");
    for part in &came {
        assert_eq!(
            tags::slide_value(&out, part, REDLINE_TAG).unwrap().as_deref(),
            Some("brought"),
            "{part}"
        );
    }
    let cleaned = without_copies(&out).unwrap();
    assert_same_parts(&cleaned.package, &now);
}

#[test]
fn taking_the_copies_out_gives_the_deck_back_part_for_part() {
    let now = deck();
    let out = copies(&now, &now, &[Entry::New { now: 256 }, Entry::New { now: 258 }]);
    assert!(out.part_names().len() > now.part_names().len());
    let cleaned = without_copies(&out).unwrap();
    assert_same_parts(&cleaned.package, &now);
    assert_eq!(cleaned.removed.iter().map(|r| r.0).collect::<Vec<_>>(), [TOP, TOP - 1]);
    assert!(cleaned.kept.is_empty());
    assert!(cleaned.raw.same_parts(&out));
    // a deck without copies comes back as it is
    let clean = without_copies(&now).unwrap();
    assert!(clean.removed.is_empty() && clean.package.same_parts(&now));
}

#[test]
fn a_copy_shown_again_is_kept_as_a_slide() {
    let out = copies(&deck(), &deck(), &[Entry::New { now: 257 }, Entry::New { now: 258 }]);
    let shown = with_text(&out, "ppt/slides/slide5.xml", r#" show="0""#, "");
    let cleaned = without_copies(&shown).unwrap();
    assert_eq!(cleaned.kept, [TOP]);
    assert_eq!(cleaned.removed.len(), 1);
    assert_eq!(
        slides(&cleaned.package).iter().map(|s| s.0).collect::<Vec<_>>(),
        [256, 257, 258, 259, TOP]
    );
}

#[test]
fn copy_ids_skip_the_ids_in_use() {
    let high = with_text(
        &deck(),
        PRES,
        r#"<p:sldId id="259""#,
        &format!(r#"<p:sldId id="{TOP}""#),
    );
    let out = copies(&high, &high, &[Entry::New { now: 256 }]);
    assert_eq!(slides(&out).last().unwrap().0, TOP - 1);
}

#[test]
fn the_same_save_writes_the_same_bytes() {
    let now = with_removed(&deck(), PRES, 259).unwrap().package;
    let entries = [Entry::New { now: 257 }, Entry::Removed { base: 259 }];
    let first = copies(&now, &deck(), &entries).save().unwrap();
    let again = copies(&now, &deck(), &entries).save().unwrap();
    assert_eq!(first, again);
    // creation ids are the copies' own, hashed from the slide and the save
    let out = copies(&now, &deck(), &entries);
    let ids: Vec<String> = slides(&out)
        .iter()
        .filter_map(|(_, part)| {
            let slide = xml(&out, part);
            let at = slide.find("<p14:creationId ")?;
            let value = slide[at..].split("val=\"").nth(1)?.split('"').next()?;
            Some(value.to_owned())
        })
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_ne!(ids[0], ids[1]);
    let other = Plan {
        save: "a1b2c3-8",
        ..plan(&entries)
    };
    assert_ne!(with_copies(&now, &deck(), &other, None).unwrap().save().unwrap(), first);
}

#[test]
fn copies_get_a_section_of_their_own_only_where_the_deck_has_sections() {
    let now = sectioned();
    let out = copies(&now, &now, &[Entry::New { now: 257 }, Entry::New { now: 259 }]);
    let presentation = xml(&out, PRES);
    let expected =
        r#"<p14:sldId id="258"/><p14:sldId id="259"/></p14:sldIdLst></p14:section><p14:section name="Redline" id="{"#;
    assert!(presentation.contains(expected), "{presentation}");
    let held = format!(
        r#"<p14:sldIdLst><p14:sldId id="{TOP}"/><p14:sldId id="{}"/></p14:sldIdLst></p14:section></p14:sectionLst>"#,
        TOP - 1
    );
    assert!(presentation.contains(&held), "{presentation}");
    assert_same_parts(&without_copies(&out).unwrap().package, &now);
    // no sections: none made
    let plain = copies(&deck(), &deck(), &[Entry::New { now: 257 }]);
    assert!(!xml(&plain, PRES).contains("sectionLst"));
}

#[test]
fn a_copy_does_not_carry_the_tools_tags() {
    let part = "ppt/slides/slide2.xml";
    let facts = r#"{"v":1,"facts":[]}"#;
    let tagged = tags::stored(&deck(), part, "2", FACTS_TAG, Some(facts))
        .unwrap()
        .package
        .unwrap();
    let tagged = tags::stored(&tagged, part, "3", "CUSTOMER_TAG", Some("kept"))
        .unwrap()
        .package
        .unwrap();
    let out = copies(&tagged, &tagged, &[Entry::New { now: 257 }]);
    let copy = "ppt/slides/slide5.xml";
    assert_eq!(tags::value(&out, copy, "2", FACTS_TAG).unwrap(), None);
    assert_eq!(
        tags::value(&out, copy, "3", "CUSTOMER_TAG").unwrap().as_deref(),
        Some("kept")
    );
    assert_eq!(tags::value(&out, part, "2", FACTS_TAG).unwrap().as_deref(), Some(facts));
    // the emptied tags part went with its relationship: the shape's other tag and the mark stay
    let copy_xml = xml(&out, copy);
    assert_eq!(copy_xml.matches("<p:tags ").count(), 2, "{copy_xml}");
    let tags_relationships = out
        .relationships(copy)
        .unwrap()
        .iter()
        .filter(|r| r.rel_type == tags::REL_TAGS)
        .count();
    assert_eq!(tags_relationships, 2);
    assert_same_parts(&without_copies(&out).unwrap().package, &tagged);
}

/// What a diff was given: the base slide's id and number, the saved slide's, the copy.
type Given = (u32, usize, u32, usize, String);

/// A diff that marks nothing and says which slides it was given.
struct Recording(RefCell<Vec<Given>>);

impl ChangedSlide for Recording {
    fn marked(
        &self,
        package: Package,
        copy: &str,
        base: Slide<'_>,
        now: Slide<'_>,
    ) -> Result<(Package, Vec<String>), SlidesError> {
        assert!(xml(&package, copy).contains(r#" show="0""#), "hidden before the diff");
        self.0
            .borrow_mut()
            .push((base.id, base.number, now.id, now.number, copy.to_owned()));
        Ok((package, vec!["Title: text changed".to_owned()]))
    }
}

#[test]
fn a_changed_slide_is_marked_by_the_diff_it_is_given() {
    let entries = [Entry::Changed { now: 258, base: 257 }];
    let error = with_copies(&deck(), &deck(), &plan(&entries), None).unwrap_err();
    assert!(error.to_string().contains("needs the redline diff"), "{error}");
    let diff = Recording(RefCell::new(Vec::new()));
    let out = with_copies(&deck(), &deck(), &plan(&entries), Some(&diff)).unwrap();
    assert_eq!(
        diff.0.into_inner(),
        [(257, 2, 258, 3, "ppt/slides/slide5.xml".to_owned())]
    );
    let copy = xml(&out, "ppt/slides/slide5.xml");
    let banner = copy.find(">Slide 3 changed</a:t>").expect("banner");
    let line = copy.find(">Title: text changed</a:t>").expect("the diff's line");
    assert!(banner < line);
    let mark = marker::read(&out, "ppt/slides/slide5.xml").unwrap().unwrap();
    assert_eq!((mark.kind, mark.of), (Kind::Changed, 258));
}

#[test]
fn a_plan_naming_a_slide_its_version_lacks_is_refused() {
    let error = with_copies(&deck(), &deck(), &plan(&[Entry::New { now: 999 }]), None).unwrap_err();
    assert!(error.to_string().contains("no slide with id 999"), "{error}");
    let error = with_copies(&deck(), &deck(), &plan(&[Entry::Removed { base: 998 }]), None).unwrap_err();
    assert!(
        error.to_string().contains("the base has no slide with id 998"),
        "{error}"
    );
    let now = deck();
    assert!(with_copies(&now, &now, &plan(&[]), None).unwrap().same_parts(&now));
}

/// The decks `powerpoint/probes/redline_copies_probe.py` has PowerPoint open and save (its
/// cases): a new and a removed slide's copies, on the deck as it is and with sections; a
/// changed table's copy.
///
///     OOXML_REDLINE_DECKS=<dir> cargo test -p ooxml-slides --lib -- --ignored redline_decks_for_the_probe
#[test]
#[ignore = "writes the probe's decks; run by hand before the probe"]
fn redline_decks_for_the_probe() {
    let dir = std::path::PathBuf::from(std::env::var("OOXML_REDLINE_DECKS").expect("OOXML_REDLINE_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, base) in [("copies", deck()), ("copies-sections", sectioned())] {
        let now = with_removed(&base, PRES, 258).unwrap().package;
        let out = copies(&now, &base, &[Entry::New { now: 257 }, Entry::Removed { base: 258 }]);
        std::fs::write(dir.join(format!("{name}.pptx")), out.save().unwrap()).unwrap();
    }
    let (base, now) = changed_table();
    let entries = plan::plan(&now, &base).unwrap();
    assert_eq!(entries, [Entry::Changed { now: 256, base: 256 }]);
    let diff = Diff::between(&now, &base).unwrap();
    let out = with_copies(&now, &base, &plan(&entries), Some(&diff)).unwrap();
    std::fs::write(dir.join("changed-table.pptx"), out.save().unwrap()).unwrap();
}

/// The deck `powerpoint/probes/redline_session_probe.py` has PowerPoint open and save for
/// the templates a removed slide's copy brings (round 68 PR3): `brought.pptx`, the case of
/// `templates_a_removed_slides_copy_brought_go_with_it` (a layout and a notes master brought,
/// tagged).
///
///     OOXML_REDLINE_DECKS=<dir> cargo test -p ooxml-slides --lib -- --ignored redline_brought_deck_for_the_probe
#[test]
#[ignore = "writes the probe's deck; run by hand before the probe"]
fn redline_brought_deck_for_the_probe() {
    let dir = std::path::PathBuf::from(std::env::var("OOXML_REDLINE_DECKS").expect("OOXML_REDLINE_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    let base = deck();
    let entry = Deck::read(base.clone()).unwrap().slide(258).cloned().unwrap();
    let now = with_removed(&base, PRES, 258).unwrap().package;
    let now =
        crate::layout_list::with_layout_renamed(&now, entry.layout.as_deref().unwrap(), "Not the same name").unwrap();
    let master = Deck::read(base.clone())
        .unwrap()
        .notes_master_of(entry.notes.as_deref().unwrap())
        .unwrap()
        .to_owned();
    let now = brought::without_entry(&now, PRES, "notesMasterIdLst", "notesMasterId", &master).unwrap();
    let out = copies(&now, &base, &[Entry::Removed { base: 258 }]);
    std::fs::write(dir.join("brought.pptx"), out.save().unwrap()).unwrap();
}

/// A made-up table deck (3 x 3, cells `r<row>c<column>`) and a version of it with its second
/// row and column removed, a row added and a cell changed: its copy puts back a struck row
/// and column.
fn changed_table() -> (Package, Package) {
    const TABLE: &[u8] = include_bytes!(
        "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/78bd6b05d33ecf4f69c9e950eda309c4ec3dc2af20559bcde098e86c26968098.pptx"
    );
    let base = Package::open(Arc::from(TABLE), &Limits::default()).unwrap();
    let part = "ppt/slides/slide1.xml";
    let tree = base.tree(part).unwrap().unwrap();
    let mut root = ooxml_xml::owned::Owned::open(tree.root());
    let table = ["cSld", "spTree"]
        .iter()
        .fold(&mut root, |at, name| at.child(name).unwrap());
    let frame = table.places("graphicFrame")[0];
    let table = ["graphic", "graphicData", "tbl"]
        .iter()
        .fold(table.at(frame).unwrap(), |at, name| at.child(name).unwrap());
    crate::table::structure::delete_column(table, "table", 1).unwrap();
    crate::table::structure::delete_row(table, "table", 1).unwrap();
    let now = base.with_tree(part, tree.with_root(Arc::new(root.close()))).unwrap();
    let now = with_text(&now, part, ">r0c0<", ">Region<");
    let added = xml(&now, part);
    let at = added.rfind("<a:tr ").unwrap();
    let end = at + added[at..].find("</a:tr>").unwrap() + "</a:tr>".len();
    let row = added[at..end]
        .replace(">r2c", ">Total ")
        .replace(r#"val="10003""#, r#"val="10077""#);
    let now = with_text(&now, part, "</a:tbl>", &format!("{row}</a:tbl>"));
    (base, now)
}

#[test]
fn the_changed_table_probe_deck_puts_back_a_row_and_a_column() {
    let (base, now) = changed_table();
    let entries = plan::plan(&now, &base).unwrap();
    let out = with_copies(&now, &base, &plan(&entries), Some(&Diff::between(&now, &base).unwrap())).unwrap();
    let copy = xml(&out, &slides(&out)[1].1);
    assert_eq!(copy.matches("<a:tr ").count(), 4, "{copy}");
    assert_eq!(copy.matches("<a:gridCol ").count(), 3, "{copy}");
    assert!(copy.contains("r1c1") && copy.contains("strike=\"sngStrike\""), "{copy}");
}

/// PowerPoint 16.106 (macOS, en_US) opened the probe decks without a repair and saved them
/// with the copies as they were: hidden, last, their ids and marks kept, the Redline section
/// kept, a changed table's struck rows and columns kept
/// (`powerpoint/observations/redline-copies.json`).
#[test]
fn powerpoint_opens_and_keeps_the_copies() {
    let observed: serde_json::Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/redline-copies.json"
    ))
    .unwrap();
    for case in ["copies", "copies-sections"] {
        let row = &observed["cases"][case];
        assert_eq!(row["opens_without_repair"], true, "{case}");
        // (PowerPoint names the parts again; everything else as given)
        let without_parts = |deck: &serde_json::Value| {
            let mut deck = deck.clone();
            for slide in deck["slides"].as_array_mut().unwrap() {
                slide.as_object_mut().unwrap().remove("part");
            }
            deck
        };
        assert_eq!(
            without_parts(&row["saved"]),
            without_parts(&row["given"]),
            "{case}: PowerPoint's save"
        );
        let slides = row["saved"]["slides"].as_array().unwrap();
        let ids: Vec<u64> = slides.iter().map(|s| s["id"].as_u64().unwrap()).collect();
        assert_eq!(ids, [256, 257, 259, u64::from(TOP), u64::from(TOP - 1)], "{case}");
        for slide in &slides[3..] {
            assert_eq!(slide["show"], "0", "{case}");
            let mark = Marker::parse(slide["tag"].as_str().unwrap()).unwrap();
            assert_eq!(mark.save, SAVE, "{case}");
        }
        assert!(slides[..3].iter().all(|s| s["tag"].is_null()), "{case}");
    }
    let sections = &observed["cases"]["copies-sections"]["saved"]["sections"];
    assert_eq!(sections[2]["name"], "Redline");
    // a changed slide's copy with a row and a column put back struck (PR2b): opened without a
    // repair, saved with its rows, columns and struck runs as given
    let table = &observed["cases"]["changed-table"];
    assert_eq!(table["opens_without_repair"], true);
    let without_parts = |slides: &serde_json::Value| -> Vec<serde_json::Value> {
        let mut slides = slides.as_array().unwrap().clone();
        for slide in &mut slides {
            slide.as_object_mut().unwrap().remove("part");
        }
        slides
    };
    assert_eq!(
        without_parts(&table["saved"]["slides"]),
        without_parts(&table["given"]["slides"])
    );
    let copy = &table["saved"]["slides"][1];
    assert_eq!((copy["rows"].as_u64(), copy["columns"].as_u64()), (Some(4), Some(3)));
    assert!(copy["struck"].as_u64().unwrap() > 0);
    assert_eq!(copy["show"], "0");
}

/// What PowerPoint did with round 68 PR3's decks (`powerpoint/probes/redline_session_probe.py`,
/// `powerpoint/observations/redline-session.json`): it numbers slides by their place, a hidden
/// slide counted where it is (Q5: so the copies go last, where they renumber no slide of the
/// deck's); it opens a deck a session saved with a redline without a repair, its slides, hidden
/// flags and marks as written; and it keeps the tag on a layout and a notes master a removed
/// slide's copy brought in, so a deck it saved is cleaned of them too.
#[test]
fn powerpoint_numbers_slides_by_place_and_keeps_a_session_s_copies() {
    let observed: serde_json::Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/redline-session.json"
    ))
    .unwrap();
    for case in ["q5-middle", "q5-end"] {
        let row = &observed["cases"][case];
        assert_eq!(row["opens_without_repair"], true, "{case}");
        for (k, slide) in row["read"].as_array().unwrap().iter().enumerate() {
            let place = k as u64 + 1;
            assert_eq!(slide["slide_number"].as_u64(), Some(place), "{case}");
            assert_eq!(slide["field"].as_str(), Some(place.to_string().as_str()), "{case}");
            let hidden = row["given"][k]["hidden"].as_bool().unwrap();
            assert_eq!(slide["hidden"], if hidden { "true" } else { "false" }, "{case}");
        }
    }
    let saved = &observed["cases"]["session-saved"];
    assert_eq!(saved["opens_without_repair"], true);
    let slides: Vec<(u64, bool, bool)> = saved["saved"]["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["id"].as_u64().unwrap(), s["show"] == "0", s["tag"].is_string()))
        .collect();
    let top = u64::from(TOP);
    assert_eq!(
        slides,
        [
            (256, false, false),
            (258, false, false),
            (259, false, false),
            (top, true, true),
            (top - 1, true, true),
            (top - 2, true, true)
        ]
    );
    let brought = &observed["cases"]["brought"];
    assert_eq!(brought["opens_without_repair"], true);
    assert_eq!(brought["saved_templates"], brought["given_templates"]);
    assert_eq!(brought["saved_templates"].as_array().map(Vec::len), Some(2));
}
