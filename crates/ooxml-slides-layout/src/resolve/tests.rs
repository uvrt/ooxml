#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::text_chain::{Layer as TextLayer, MasterStyle, Source};
use ooxml_drawingml::text::TextFill;
use ooxml_opc::{Limits, Package};

/// A deck of four slides, the first with speaker notes (a frozen pptx-agent input).
const NOTES_DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
);
/// pptx2svg's frozen sample: slide 1 a title and a subtitle (idx 1) on layout 1.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
/// Its slide 3 a table with a header row and banding.
const TABLE_DECK: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/corpus/customer-review.pptx");
const FIXTURE: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

fn deck(bytes: &[u8], edit: Option<(&str, &str, &str)>) -> Deck {
    edited(bytes, &edit.into_iter().collect::<Vec<_>>())
}

fn edited(bytes: &[u8], edits: &[(&str, &str, &str)]) -> Deck {
    let mut package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    for &(part, old, new) in edits {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(old), "{old}");
        package = package.with_bytes(part, Arc::from(text.replacen(old, new, 1).into_bytes()));
    }
    Deck::read(package).unwrap()
}

fn first_run(element: &Element) -> &crate::text::ResolvedRun {
    let Kind::Shape(look) = &element.kind else {
        panic!("not a shape: {element:?}");
    };
    let body = look.text.as_ref().unwrap();
    body.paragraphs.iter().flat_map(|p| &p.runs).next().unwrap()
}

#[test]
fn a_slide_member_by_address_is_the_member_the_slide_shows() {
    let deck = deck(NOTES_DECK, None);
    for entry in deck.slides() {
        let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry)
            .unwrap()
            .unwrap();
        let shown: Vec<&Element> = slide.elements.iter().filter(|e| e.layer == Layer::Slide).collect();
        assert!(!shown.is_empty());
        for element in shown {
            let by_address = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &entry.part, &element.path)
                .unwrap()
                .unwrap();
            assert_eq!(&by_address, element, "{} {:?}", entry.part, element.path);
        }
    }
}

#[test]
fn a_hidden_member_resolves_by_address_only() {
    let deck = deck(
        FIXTURE,
        Some((
            "ppt/slides/slide1.xml",
            r#"name="Contract shape""#,
            r#"name="Contract shape" hidden="1""#,
        )),
    );
    let entry = &deck.slides()[0];
    let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry)
        .unwrap()
        .unwrap();
    assert!(slide
        .elements
        .iter()
        .all(|e| e.info.name.as_deref() != Some("Contract shape")));
    let hidden = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &entry.part, &[1])
        .unwrap()
        .unwrap();
    assert_eq!(hidden.info.name.as_deref(), Some("Contract shape"));
    assert!(hidden.info.hidden);
    assert!(
        resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &entry.part, &[1, 0])
            .unwrap()
            .is_none()
    );
    assert!(
        resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &entry.part, &[99])
            .unwrap()
            .is_none()
    );
    assert!(
        resolve_shape(&deck, ooxml_fonts::testing::repo_office(), "ppt/presentation.xml", &[0])
            .unwrap()
            .is_none()
    );
}

#[test]
fn layout_and_master_placeholders_resolve_on_their_own_sheet() {
    let deck = deck(NOTES_DECK, None);
    let entry = &deck.slides()[0];
    let layout = entry.layout.as_deref().unwrap();
    let master = entry.master.as_deref().unwrap();
    let on_layout = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), layout, &[0])
        .unwrap()
        .unwrap();
    assert_eq!(on_layout.layer, Layer::Layout);
    assert!(on_layout.placeholder.is_some());
    // a layout placeholder inherits from its master's, never from a layout
    assert!(on_layout.chain.layout.is_none());
    assert!(on_layout.chain.master.is_some());
    let on_master = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), master, &[0])
        .unwrap()
        .unwrap();
    assert_eq!(on_master.layer, Layer::Master);
    // a master placeholder is the top of its chain, not matched with itself
    assert!(on_master.chain.master.is_none());
    let title = MasterStyle::for_placeholder(on_master.placeholder.as_ref().map(|(k, _)| k.as_str()));
    assert_eq!(
        first_run(&on_master).sources.size,
        Some(Source::Layer(TextLayer::MasterText(title), 0))
    );
}

#[test]
fn a_notes_body_walks_the_notes_master_and_its_notes_style() {
    let deck = deck(NOTES_DECK, None);
    let notes = deck.slides().iter().find_map(|e| e.notes.clone()).unwrap();
    let body = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &notes, &[1])
        .unwrap()
        .unwrap();
    assert_eq!(body.layer, Layer::Notes);
    assert_eq!(body.info.name.as_deref(), Some("Notes Placeholder 2"));
    let run = first_run(&body);
    assert_eq!(run.properties.font_size, Some(12.0));
    assert_eq!(run.sources.size.unwrap().source_name(), "master notesStyle lvl1");
    assert_eq!(run.sources.lang, Some(Source::Run));
    assert!(run.properties.colour.is_some());
}

#[test]
fn an_unmatched_placeholder_takes_its_text_from_the_master_placeholder_of_its_type_not_its_frame() {
    // measured: orphan-placeholder-text-2026-12-02 (observations/resolver-gaps-orphan.json)
    let deck = edited(
        SAMPLE,
        &[
            (
                "ppt/slides/slide1.xml",
                r#"<p:ph type="subTitle" idx="1"/>"#,
                r#"<p:ph type="subTitle" idx="4294967295"/>"#,
            ),
            (
                "ppt/slideMasters/slideMaster1.xml",
                r#"<a:lstStyle/><a:p><a:pPr lvl="0"/>"#,
                r#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:pPr lvl="0"/>"#,
            ),
        ],
    );
    let entry = &deck.slides()[0];
    let subtitle = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &entry.part, &[1])
        .unwrap()
        .unwrap();
    assert!(subtitle.chain.layout.is_none() && subtitle.chain.master.is_none());
    assert_eq!(subtitle.transform.extent_width, 0.0);
    let run = first_run(&subtitle);
    assert_eq!(run.properties.colour.as_ref().unwrap().hex.to_uppercase(), "#FF0000");
    assert_eq!(run.sources.colour, Some(Source::Layer(TextLayer::Master, 0)));
}

#[test]
fn a_placeholder_without_a_style_takes_its_layout_placeholder_s() {
    // measured: placeholder-style-inherited-2026-12-02 (observations/resolver-gaps-fills.json)
    let plain = deck(SAMPLE, None);
    let entry = &plain.slides()[0];
    let fill = |deck: &Deck| match resolve_shape(deck, ooxml_fonts::testing::repo_office(), &entry.part, &[1])
        .unwrap()
        .unwrap()
        .kind
    {
        Kind::Shape(look) => look.fill,
        _ => None,
    };
    assert!(fill(&plain).is_none());
    let styled = deck(
        SAMPLE,
        Some((
            "ppt/slideLayouts/slideLayout1.xml",
            r#"<p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:spPr>"#,
            r#"<p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent2"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style><p:spPr>"#,
        )),
    );
    assert!(fill(&styled).is_some());
}

#[test]
fn a_fill_s_source_is_the_layer_that_states_it_or_the_style_it_references() {
    let source =
        |deck: &Deck| match resolve_shape(deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0].part, &[1])
            .unwrap()
            .unwrap()
            .kind
        {
            Kind::Shape(look) => look.fill_source,
            _ => None,
        };
    assert_eq!(source(&deck(SAMPLE, None)), None);
    let layout = r#"<p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:spPr>"#;
    let referenced = deck(
        SAMPLE,
        Some((
            "ppt/slideLayouts/slideLayout1.xml",
            layout,
            r#"<p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="0"><a:schemeClr val="accent2"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style><p:spPr>"#,
        )),
    );
    // idx 0 draws nothing, but the source still says so
    assert_eq!(
        source(&referenced),
        Some(FillSource::Reference {
            layer: Layer::Layout,
            idx: 0,
            colour: Some(SourceColour::scheme("accent2")),
        })
    );
    let stated = deck(
        SAMPLE,
        Some((
            "ppt/slideLayouts/slideLayout1.xml",
            layout,
            r#"<p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:solidFill><a:schemeClr val="accent3"/></a:solidFill>"#,
        )),
    );
    assert_eq!(
        source(&stated),
        Some(FillSource::Stated {
            layer: Layer::Layout,
            fill: Fill::Solid(SourceColour::scheme("accent3")),
        })
    );
}

#[test]
fn a_picture_filled_level_stands_where_a_colour_would() {
    // measured: text-fill-non-solid-2026-12-02 (observations/resolver-gaps-picture-text.json)
    let deck = deck(
        SAMPLE,
        Some((
            "ppt/slideLayouts/slideLayout1.xml",
            r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" smtClean="0"/><a:t>Click to edit Master title style"#,
            r#"<p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr><a:blipFill><a:blip r:embed="rId9"/></a:blipFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:r><a:rPr lang="en-US" smtClean="0"/><a:t>Click to edit Master title style"#,
        )),
    );
    let entry = &deck.slides()[0];
    let title = resolve_shape(&deck, ooxml_fonts::testing::repo_office(), &entry.part, &[0])
        .unwrap()
        .unwrap();
    let run = first_run(&title);
    assert_eq!(
        run.sources.other_fill,
        Some((TextFill::Picture, Source::Layer(TextLayer::Layout, 0)))
    );
    // painted as before: the master's colour
    assert_eq!(
        run.sources.colour,
        Some(Source::Layer(TextLayer::MasterText(MasterStyle::Title), 0))
    );
}

#[test]
fn a_table_is_resolved_through_its_built_in_style() {
    // "Medium Style 2 - Accent 1" with a header row and banded rows; the header's own fill
    let deck = deck(FIXTURE, None);
    let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0])
        .unwrap()
        .unwrap();
    let look = slide
        .elements
        .iter()
        .find_map(|e| match &e.kind {
            Kind::Table(look) => Some(look),
            _ => None,
        })
        .unwrap();
    let solid = |p: Option<&Paint>| match p.map(|p| &p.fill) {
        Some(Resolved::Solid(c)) => c.hex(),
        other => panic!("not solid: {other:?}"),
    };
    let (header, body) = (&look.rows[0].cells[0], &look.rows[1].cells[0]);
    assert_eq!(
        solid(header.fill.as_ref()),
        "#dbeafe",
        "the cell's own fill over its style's"
    );
    assert_eq!(solid(body.fill.as_ref()), "#cfd5ea", "band1H: accent1 at tint 40 %");
    let run = |cell: &TableCellLook| cell.text.as_ref().unwrap().paragraphs[0].runs[0].clone();
    let (h, b) = (run(header), run(body));
    assert!(h.properties.bold && !b.properties.bold, "firstRow's tcTxStyle is bold");
    assert_eq!(
        h.properties.colour.map(|c| c.hex.to_lowercase()),
        Some("#ffffff".into())
    );
    assert_eq!(
        b.properties.colour.map(|c| c.hex.to_lowercase()),
        Some("#000000".into())
    );
    let width = |o: Option<&ResolvedOutline>| o.map(|o| o.width);
    assert_eq!(
        width(header.borders.bottom.as_ref()),
        Some(38_100.0),
        "firstRow's 3 pt bottom"
    );
    assert_eq!(
        width(body.borders.top.as_ref()),
        Some(38_100.0),
        "the shared edge is the higher region's"
    );
    assert_eq!(
        width(body.borders.left.as_ref()),
        Some(12_700.0),
        "wholeTbl's 1 pt outline"
    );
}

/// The rows of a table as an edit of its text leaves them, put in place of the deck's
/// ([`OnlyCells::rows`]), give what the slide that holds the edit gives: text with a size and font
/// of its own, several paragraphs, an emptied cell, a cell with margins of its own, each made on
/// the slide the one before left, and all of them at once on the first.
#[test]
fn an_edited_cell_put_in_place_is_as_on_the_slide_that_holds_it() {
    let office = ooxml_fonts::testing::repo_office();
    let first = deck(TABLE_DECK, None);
    let entry = first.slides().iter().find(|e| e.part.ends_with("/slide3.xml")).unwrap();
    let table = |slide: ResolvedSlide| {
        let mut found = slide.elements.into_iter().filter_map(|e| match e.kind {
            Kind::Table(look) => Some((e.path, *look)),
            _ => None,
        });
        found.next().unwrap()
    };
    let bodies = [
        r#"<a:p><a:r><a:rPr lang="en-US" sz="2800" b="1"><a:latin typeface="Courier New"/></a:rPr><a:t>Moved to spring</a:t></a:r></a:p>"#,
        r#"<a:p><a:pPr algn="ctr"/><a:r><a:t>One</a:t></a:r></a:p><a:p><a:r><a:t>Two</a:t></a:r></a:p><a:p><a:r><a:t>Three</a:t></a:r></a:p>"#,
        r#"<a:p><a:endParaRPr lang="en-US" sz="900"/></a:p>"#,
    ];
    let same = |before: &Deck, after: &Deck, cells: &[(usize, usize)]| {
        let (path, held) = table(resolve_slide(after, office, entry).unwrap().unwrap());
        let tree = after.package().tree(&entry.part).unwrap().unwrap();
        let written = descendant(tree.root(), "tbl").unwrap();
        let rows = ooxml_drawingml::read::tree::table_rows(written, |r| cells.iter().any(|at| at.0 == r));
        let only = OnlyCells {
            cells: cells.iter().copied().collect(),
            rows,
        };
        let (_, placed) = table(resolve_table(before, office, entry, &path, |_| only).unwrap().unwrap());
        let heights = |look: &TableLook| look.rows.iter().map(|r| r.height).collect::<Vec<_>>();
        assert_eq!(heights(&placed), heights(&held));
        for &(r, c) in cells {
            let (placed, held) = (&placed.rows[r].cells[c], &held.rows[r].cells[c]);
            assert_eq!((&placed.text, &placed.fill), (&held.text, &held.fill), "{r},{c}");
        }
        held
    };
    let mut before = first.clone();
    let mut cells = Vec::new();
    for (step, body) in bodies.iter().enumerate() {
        let xml = String::from_utf8(before.package().read(&entry.part).unwrap().unwrap().to_vec()).unwrap();
        let row = xml.match_indices("<a:tr ").nth(step).unwrap().0;
        let open = row + xml[row..].find("<a:p>").unwrap();
        let close = open + xml[open..].find("</a:txBody>").unwrap();
        let edited = format!("{}{body}{}", &xml[row..open], &xml[close..]).replacen("<a:tr h=\"", "<a:tr h=\"1", 1);
        let edited = edited.replacen(
            "<a:tcPr",
            r#"<a:tcPr marL="300000" marT="200000""#,
            usize::from(step == 1),
        );
        let bytes: Arc<[u8]> = Arc::from(format!("{}{edited}", &xml[..row]).into_bytes());
        let after = Deck::read(before.package().with_bytes(&entry.part, bytes)).unwrap();
        cells.push((step, 0));
        let (_, was) = table(resolve_slide(&before, office, entry).unwrap().unwrap());
        let held = same(&before, &after, &[(step, 0)]);
        assert_ne!(held.rows[step].cells[0].text, was.rows[step].cells[0].text);
        same(&first, &after, &cells);
        before = after;
    }
}

fn descendant<'e>(element: &'e ooxml_xml::Element, name: &str) -> Option<&'e ooxml_xml::Element> {
    if element.name().local() == name {
        return Some(element);
    }
    element.child_elements().find_map(|e| descendant(e, name))
}

/// `resolve_table` of one cell gives that cell's text and fill as the whole slide gives them, and
/// of the others only their spans: a deck's own style with a font, bold and italic of its first and
/// last rows and its banding, and every region on.
#[test]
fn one_cell_of_a_table_is_resolved_as_on_the_whole_slide() {
    let id = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";
    let mine = "{11111111-2222-4333-8444-555555555555}";
    let region = |name: &str, text: &str| format!("<a:{name}><a:tcTxStyle {text}</a:tcTxStyle><a:tcStyle/></a:{name}>");
    let latin = r#"b="on"><a:font><a:latin typeface="Courier New"/><a:ea typeface=""/><a:cs typeface=""/></a:font>"#;
    let style = format!(
        r#"{id}"><a:tblStyle styleId="{mine}" styleName="Own">{}{}{}{}</a:tblStyle></a:tblStyleLst>"#,
        region("wholeTbl", r#">"#),
        region("band1H", r#"i="on">"#),
        region("lastRow", r#"b="on">"#),
        region("firstRow", latin),
    );
    let list = format!(r#"{id}"/>"#);
    let flags = format!(r#"<a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{id}"#);
    let all = format!(r#"<a:tblPr firstRow="1" lastRow="1" bandRow="1"><a:tableStyleId>{mine}"#);
    let deck = edited(
        TABLE_DECK,
        &[
            ("ppt/tableStyles.xml", list.as_str(), style.as_str()),
            ("ppt/slides/slide3.xml", flags.as_str(), all.as_str()),
        ],
    );
    let office = ooxml_fonts::testing::repo_office();
    let entry = deck.slides().iter().find(|e| e.part.ends_with("/slide3.xml")).unwrap();
    let table = |slide: &ResolvedSlide| {
        let mut found = slide.elements.iter().filter_map(|e| match &e.kind {
            Kind::Table(look) => Some((e.path.clone(), (**look).clone())),
            _ => None,
        });
        found.next().unwrap()
    };
    let (path, whole) = table(&resolve_slide(&deck, office, entry).unwrap().unwrap());
    let only = |at| OnlyCells {
        cells: HashSet::from([at]),
        rows: Vec::new(),
    };
    let mut kinds: Vec<(bool, bool, bool)> = Vec::new();
    for (r, row) in whole.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            let slide = resolve_table(&deck, office, entry, &path, |_| only((r, c)));
            let slide = slide.unwrap().unwrap();
            assert_eq!(slide.elements.len(), 1);
            let (at, one) = table(&slide);
            assert_eq!((at, &one.columns), (path.clone(), &whole.columns));
            let found = &one.rows[r].cells[c];
            assert_eq!((&found.text, &found.fill), (&cell.text, &cell.fill), "{r},{c}");
            let others = one
                .rows
                .iter()
                .flat_map(|row| &row.cells)
                .filter(|cell| cell.text.is_some());
            assert_eq!(others.count(), usize::from(cell.text.is_some()));
            if let Some(run) = cell
                .text
                .iter()
                .flat_map(|t| &t.paragraphs)
                .flat_map(|p| &p.runs)
                .next()
            {
                let p = &run.properties;
                kinds.push((p.bold, p.italic, format!("{p:?}").contains("Courier New")));
            }
        }
    }
    for kind in [
        (true, false, true),
        (false, true, false),
        (true, false, false),
        (false, false, false),
    ] {
        assert!(kinds.contains(&kind), "{kind:?} {kinds:?}");
    }
    assert!(resolve_table(&deck, office, entry, &[99], |_| OnlyCells::default())
        .unwrap()
        .is_none());
}

/// `text-superscript.json`, `cells`: a cell takes nothing of the presentation's default text style,
/// with a table style or none; where nothing else says, it is 18 pt in the theme's body face
/// and text colour.
#[test]
fn a_table_cell_takes_nothing_of_the_default_text_style() {
    let loud = r#"<p:defaultTextStyle><a:lvl1pPr algn="r"><a:spcBef><a:spcPts val="1200"/></a:spcBef><a:defRPr sz="3000" b="1" i="1" u="sng" spc="600"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:latin typeface="Times New Roman"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#;
    let default = ("ppt/presentation.xml", "</p:presentation>", loud);
    let style = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let text = (
        "ppt/theme/theme1.xml",
        r#"<a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>"#,
        "<a:dk1><a:srgbClr val=\"112233\"/></a:dk1>",
    );
    for edits in [
        vec![default, text],
        vec![default, text, ("ppt/slides/slide1.xml", style, "")],
    ] {
        let deck = edited(FIXTURE, &edits);
        let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0])
            .unwrap()
            .unwrap();
        let look = slide.elements.iter().find_map(|e| match &e.kind {
            Kind::Table(look) => Some(look),
            _ => None,
        });
        // the second row, which the table style leaves upright
        let paragraph = look.unwrap().rows[1].cells[0].text.as_ref().unwrap().paragraphs[0].clone();
        let run = &paragraph.runs[0].properties;
        assert_eq!((run.font_size, run.spacing), (Some(18.0), 0.0));
        assert!(!run.bold && !run.italic && !run.underline);
        assert_eq!(
            run.colour.as_ref().map(|c| c.hex.to_uppercase()).as_deref(),
            Some("#112233")
        );
        assert_eq!(run.font_family.as_deref(), Some("Aptos"));
        assert_eq!(paragraph.properties.alignment.as_deref(), Some("l"));
        assert_eq!(
            paragraph.properties.space_before,
            ooxml_drawingml::text::Spacing::Percent(0.0)
        );
    }
}

/// pptx2svg's frozen SmartArt deck: slide 1 a title and a diagram (frame `3`) whose cached
/// drawing is `ppt/diagrams/drawing1.xml`.
const SMARTART: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/corpus/powerpoint-smartart.pptx");

#[test]
fn a_diagram_shows_its_cached_drawing_resolved_as_the_slide_s_shapes() {
    let deck = deck(SMARTART, None);
    let entry = &deck.slides()[0];
    let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry)
        .unwrap()
        .unwrap();
    let frame = slide
        .elements
        .iter()
        .find(|e| e.info.id.as_deref() == Some("3"))
        .unwrap();
    let Kind::Diagram(look) = &frame.kind else {
        panic!("not drawn from its drawing: {:?}", frame.kind);
    };
    assert_eq!(look.part, "ppt/diagrams/drawing1.xml");
    assert_eq!(look.children.len(), look.shapes.len(), "none hidden");
    let first = &look.children[0];
    assert_eq!(first.path, [frame.path[0], 0], "below the frame's path");
    let Kind::Shape(shape) = &first.kind else {
        panic!("a shape");
    };
    let Some(Resolved::Solid(fill)) = shape.fill.as_ref().map(|p| &p.fill) else {
        panic!("a solid fill: {:?}", shape.fill);
    };
    assert_eq!(
        fill.hex().to_lowercase(),
        "#4472c4",
        "accent1 through the slide's theme"
    );
    assert!(shape.text_transform.is_some(), "dsp:txXfrm places its text");
    let run = first_run(first);
    assert_eq!(
        run.properties.colour.as_ref().map(|c| c.hex.to_lowercase()),
        Some("#ffffff".into()),
        "fontRef lt1"
    );
    // a drawing that does not read leaves the frame as it was
    let broken = deck_with_rels(SMARTART);
    let slide = resolve_slide(&broken, ooxml_fonts::testing::repo_office(), &broken.slides()[0])
        .unwrap()
        .unwrap();
    let frame = slide
        .elements
        .iter()
        .find(|e| e.info.id.as_deref() == Some("3"))
        .unwrap();
    assert_eq!(frame.kind, Kind::Frame("diagram".into()));
}

/// [`SMARTART`] with its first diagram's data model relationship pointing nowhere.
fn deck_with_rels(bytes: &[u8]) -> Deck {
    deck(
        bytes,
        Some((
            "ppt/slides/_rels/slide1.xml.rels",
            "../diagrams/data1.xml",
            "../diagrams/missing.xml",
        )),
    )
}

/// The rows and columns the bands of a deck's own styles fill are those PowerPoint for Windows
/// fills (`observations/windows/table-styles.json`, `bands`): a header row or first column starts the banding after itself only where the style has it.
#[test]
fn bands_leave_out_the_header_only_where_the_style_has_one() {
    let deck = deck(
        include_bytes!("../../../ooxml-oracle/powerpoint/observations/windows/table-bands.pptx"),
        None,
    );
    let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0])
        .unwrap()
        .unwrap();
    let odd = ["rows-none", "rows-total-bold", "rows-total-bare", "rows-corner"];
    let odd_columns = ["cols-none", "cols-last-bold", "cols-last-bare"];
    let mut tables = 0;
    for element in &slide.elements {
        let Kind::Table(look) = &element.kind else { continue };
        let name = element.info.name.as_deref().unwrap();
        let mut filled = std::collections::BTreeSet::new();
        for (r, row) in look.rows.iter().enumerate() {
            for (c, cell) in row.cells.iter().enumerate() {
                if cell.fill.is_some() {
                    filled.insert(if name.starts_with("rows") { r + 1 } else { c + 1 });
                }
            }
        }
        let expected: &[usize] = match name {
            "cols-both" => &[2, 4],
            n if odd.contains(&n) || odd_columns.contains(&n) => &[1, 3, 5],
            _ => &[2, 4, 6],
        };
        assert!(filled.iter().eq(expected), "{name}: {filled:?}");
        tables += 1;
    }
    assert_eq!(tables, 16);
}
