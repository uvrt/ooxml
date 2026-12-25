//! A sheet's store made from the one before against one that reads the part whole: every row and
//! cell of it, over many edits; and the parts that are read whole instead.

use super::*;
use crate::store::block::TABLE_ATTRIBUTES;
use crate::store::Item;
use ooxml_opc::NO_KEY;
use std::fmt::Write as _;

const HEAD: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x="urn:x"><cols><col min="1" max="2" hidden="1"/></cols><sheetData>"#;
const TAIL: &str = r#"</sheetData><mergeCells><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#;

/// Made-up numbers, the same each time.
struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % n
    }
}

/// The row `number`, its cells of every kind.
fn row(dice: &mut Dice, number: i64) -> Piece {
    let hidden = ["", r#" hidden="1""#, r#" ht="0" customHeight="1""#][dice.below(3)];
    let mut xml = format!(r#"<row r="{number}"{hidden}>"#);
    for _ in 0..dice.below(7) {
        let n = dice.below(1_000);
        let cell = [
            format!("<c><v>{n}</v></c>"),
            format!(r#"<c r="C{number}" s="{n}"><f>A{n}*2</f><v>{n}</v></c>"#),
            format!(
                r#"<c s="99999999999"><f t="shared" si="{}" ref="A1:B{n}">B{n}</f></c>"#,
                n % 3
            ),
            format!(r#"<c t="str"><f t="shared" si="{}"/><v>é{n}</v><v/></c>"#, n % 3),
            format!(r#"<c t="inlineStr"><is><r><rPr><b/></rPr><t>{n}</t></r><r><t>, x</t></r></is></c>"#),
            format!(r#"<c t="s" r="$D${number}"><v>{n}</v></c>"#),
            format!(
                r#"<c r="B{}"><f t="dataTable" ref="A1:B{n}" r1="A{n}" dt2D="1"/></c>"#,
                n + 1
            ),
            format!(r#"<c><f t="array" ref="A1:B{n}">A1:A{n}</f></c><x:c/>"#),
            "<c/>".to_owned(),
        ];
        xml.push_str(&cell[dice.below(cell.len())]);
    }
    Piece::whole((xml + "</row>").into_bytes(), number, None)
}

/// All that is read of `store`.
pub(crate) fn told(store: &Arc<SheetStore>) -> Vec<String> {
    let mut out = Vec::new();
    let all = store.items_from(0, true, &mut |item| {
        let row = match item {
            Item::Other(element) => {
                out.push(format!("{:?}", element.name()));
                return true;
            }
            Item::Row(row) => row,
        };
        let mut line = format!("{} {:?}", row.index, row.entry);
        for cell in row.cells() {
            let runs = cell.is_runs();
            let at = (
                cell.row(row.entry),
                cell.column(),
                cell.off_grid(),
                cell.style(),
                cell.kind(),
            );
            write!(
                line,
                " {at:?} {:?} {:?} {:?} {runs:?}",
                cell.v(),
                cell.is(),
                cell.edit_value()
            )
            .unwrap();
            if let Some(f) = cell.formula() {
                let table: Vec<_> = TABLE_ATTRIBUTES.iter().zip(f.table()).collect();
                write!(
                    line,
                    " {:?}{:?}{:?}{:?}{table:?}",
                    f.kind(),
                    f.group(),
                    f.reference(),
                    f.text()
                )
                .unwrap();
            }
        }
        out.push(line);
        true
    });
    assert!(all.unwrap());
    out
}

fn read(pieces: &Pieces, limits: &Limits) -> Arc<SheetStore> {
    let store = Arc::new(SheetStore::build("sheet.xml", pieces.reader(), limits));
    let _ = store.decoded();
    store
}

fn made(dice: &mut Dice, rows: i64) -> Pieces {
    let pieces = (1..=rows).flat_map(|n| [Piece::whole(b"\n".to_vec(), NO_KEY, None), row(dice, n * 3)]);
    Pieces::new(HEAD.into(), pieces.collect(), TAIL.into())
}

#[test]
fn a_store_made_from_the_one_before_holds_what_a_whole_read_does() {
    let (mut dice, limits) = (Dice(5), Limits::default());
    let mut now = made(&mut dice, 1_500);
    let mut store = read(&now, &limits);
    let first = now.clone();
    for step in 0..30 {
        let was = now.clone();
        // rows written, put between two or after all, and taken out, here and there or in a run
        let (mut splices, mut at) = (Vec::new(), dice.below(400));
        while at < was.count() && splices.len() < 12 {
            let key = was.get(at).unwrap().key();
            let run = 1 + dice.below(3) * dice.below(40);
            splices.push(match dice.below(4) {
                _ if key == NO_KEY => (at..at, vec![]),
                0 => (at..(at + run).min(was.count()), vec![]),
                1 if was.first_from(key - 1).is_some_and(|(_, p)| p.key() == key) => {
                    (at..at, vec![row(&mut dice, key - 1)])
                }
                _ => (at..at + 1, vec![row(&mut dice, key)]),
            });
            at += run + 1 + dice.below(900);
        }
        if step % 5 == 0 {
            let last = was.last_keyed().unwrap().1.key();
            let more = (1..=1 + dice.below(90)).map(|n| row(&mut dice, last + n as i64));
            splices.retain(|(range, _)| range.end < was.count());
            splices.push((was.count()..was.count(), more.collect()));
        }
        now = was.spliced(HEAD.into(), splices, TAIL.into());
        let part = |pieces: &Pieces| PartVersion::Pieces(pieces.clone());
        let made = SheetStore::after(&store, &part(&was), &part(&now), &limits);
        let made = Arc::new(made.unwrap_or_else(|| panic!("step {step} read whole")));
        assert!(made.kept > 600, "{} rows kept", made.kept);
        let whole = read(&now, &limits);
        assert_eq!(told(&made), told(&whole), "step {step}");
        let (own, fresh) = (made.decoded().unwrap(), whole.decoded().unwrap());
        assert_eq!((own.rows, own.has_data), (fresh.rows, fresh.has_data));
        assert!(
            own.blocks.len() <= 3 * fresh.blocks.len(),
            "{} blocks",
            own.blocks.len()
        );
        assert!(made.state().nodes >= whole.state().nodes);
        // and back: the version before, and the first of all, from this one
        for before in [&was, &first] {
            let back = SheetStore::after(&whole, &part(&now), &part(before), &limits);
            match back.map(Arc::new) {
                Some(back) => assert_eq!(told(&back), told(&read(before, &limits)), "step {step}"),
                None => assert!(std::ptr::eq(before, &first) && step > 4, "step {step} read whole"),
            }
        }
        store = made;
    }
}

#[test]
fn a_part_that_may_read_otherwise_is_read_whole() {
    let (mut dice, limits) = (Dice(9), Limits::default());
    let was = made(&mut dice, 300);
    let store = read(&was, &limits);
    let part = PartVersion::Pieces(was.clone());
    let with = |head: &str, splices| was.spliced(head.into(), splices, TAIL.into());
    let one = |xml: &str, key| vec![(5..6, vec![Piece::whole(xml.into(), key, None)])];
    let after =
        |now: &Pieces, part: &PartVersion| SheetStore::after(&store, part, &PartVersion::Pieces(now.clone()), &limits);
    let written = with(HEAD, one(r#"<row r="9"><c><v>1</v></c></row>"#, 9));
    assert!(after(&written, &part).is_some());
    // the columns, and what comes after the rows, are read again
    let cols = with(&HEAD.replace("hidden", "x:hidden"), Vec::new());
    assert_eq!(
        told(&Arc::new(after(&cols, &part).unwrap())),
        told(&read(&cols, &limits))
    );
    // what a name in a row's bytes means may have changed
    for (from, to) in [
        ("urn:x", "urn:y"),
        ("spreadsheetml/2006/main", "spreadsheetml/2006/other"),
        ("<cols>", r#"<cols xmlns:mc="m">"#),
        ("xmlns:x", r#"mc:Ignorable="x" xmlns:mc="urn:mc" xmlns:x"#),
        ("<sheetData>", r#"<sheetData xmlns:y="urn:y">"#),
    ] {
        let told_apart = !from.starts_with("<cols");
        let now = with(&HEAD.replacen(from, to, 1), one(r#"<row r="9"/>"#, 9));
        assert_eq!(after(&now, &part).is_none(), told_apart, "{to}");
    }
    // a row whose number rests on the row before it is not one a writer makes, nor its key right
    assert!(after(&with(HEAD, one("<row/>", 9)), &part).is_none());
    assert!(after(&with(HEAD, one(r#"<row r="x"/>"#, 9)), &part).is_none());
    assert!(
        after(&with(HEAD, one(r#"<row r="9"/>"#, 2_000)), &part).is_none(),
        "out of order"
    );
    assert!(
        after(&with(HEAD, one(r#"<row r="9"><c></row>"#, 9)), &part).is_none(),
        "its error"
    );
    // a part before that says nothing of its rows, a store not read to its end, too many written
    let bytes = PartVersion::Bytes(was.to_vec().unwrap().into());
    assert!(after(&written, &bytes).is_none());
    let begun = Arc::new(SheetStore::build("sheet.xml", was.reader(), &limits));
    begun.block_at(0).unwrap();
    assert!(SheetStore::after(&begun, &part, &PartVersion::Pieces(written), &limits).is_none());
    let many = (1..=MOST_WRITTEN as i64 + 1).map(|n| row(&mut dice, 900 + n)).collect();
    let many = with(HEAD, vec![(was.count()..was.count(), many)]);
    assert!(after(&many, &part).is_none());
}

#[test]
fn a_part_past_the_node_limit_is_refused_as_a_whole_read_refuses_it() {
    let (mut dice, limits) = (Dice(3), Limits::default());
    let was = made(&mut dice, 300);
    let nodes = |pieces: &Pieces| read(pieces, &limits).state().nodes;
    let cells = "<c><v>1</v></c>".repeat(40);
    let more = Piece::whole(format!(r#"<row r="9">{cells}</row>"#).into_bytes(), 9, None);
    let now = was.spliced(HEAD.into(), vec![(5..6, vec![more])], TAIL.into());
    let least = nodes(&now);
    assert!(least > nodes(&was));
    let (mut made, mut refused) = (0, 0);
    for max_nodes in (least - 3..=least + 3).chain([least + 2 * nodes(&was)]) {
        let limits = Limits { max_nodes, ..limits };
        let before = read(&was, &limits);
        let part = PartVersion::Pieces(was.clone());
        let after = SheetStore::after(&before, &part, &PartVersion::Pieces(now.clone()), &limits);
        made += usize::from(after.is_some());
        let own = after.map_or_else(|| read(&now, &limits), Arc::new);
        let (own, whole) = (own.decoded().err(), read(&now, &limits).decoded().err());
        assert_eq!(own, whole, "at most {max_nodes} of {least}");
        assert_eq!(whole.is_some(), max_nodes < least);
        refused += usize::from(whole.is_some());
    }
    assert!(made > 0 && refused == 3);
}

#[test]
fn a_row_written_past_another_limit_is_refused_as_a_whole_read_refuses_it() {
    let (mut dice, wide) = (Dice(3), Limits::default());
    let was = made(&mut dice, 300);
    let long = "x".repeat(500);
    let deep = format!("{}{long}{}", "<is>".repeat(30), "</is>".repeat(30));
    let row = format!(r#"<row r="9"><c s="{long}">{deep}</c></row>"#);
    let row = Piece::whole(row.into_bytes(), 9, None);
    let now = was.spliced(HEAD.into(), vec![(5..6, vec![row])], TAIL.into());
    let (mut fine, mut refused) = (0, 0);
    for (max, set) in [
        (500, (|l, max| l.max_text_len = max) as fn(&mut Limits, usize)),
        (500, |l, max| l.max_attribute_len = max),
        (34, |l, max| l.max_depth = max),
    ] {
        for max in [max - 1, max] {
            let mut limits = wide;
            set(&mut limits, max);
            let before = read(&was, &limits);
            let part = |of: &Pieces| PartVersion::Pieces(of.clone());
            let own = SheetStore::after(&before, &part(&was), &part(&now), &limits);
            let own = own.map_or_else(|| read(&now, &limits), Arc::new).decoded().err();
            assert_eq!(own, read(&now, &limits).decoded().err(), "{max}");
            *if own.is_some() { &mut refused } else { &mut fine } += 1;
        }
    }
    assert_eq!((fine, refused), (3, 3));
}

/// `xml` as its tree.
fn tree(xml: &[u8]) -> Tree {
    ooxml_xml::parse(xml, &Limits::default()).unwrap()
}

/// `tree` with the rows of its `sheetData` as `change` leaves them.
fn with_rows(tree: &Tree, change: impl FnOnce(&mut Vec<Node>)) -> Tree {
    let (root, at) = (tree.root(), data_place(tree).unwrap());
    let data = root.children().get(at).unwrap().as_element().unwrap();
    let mut rows = data.children().to_vec();
    change(&mut rows);
    let data = Node::Element(Arc::new(data.with_children(ooxml_xml::Children::from_vec(rows))));
    let children = root.children().splice(at..at + 1, vec![data]).unwrap();
    tree.with_root(Arc::new(root.with_children(children)))
}

/// Written as no writer of ours writes: what the tree keeps of it is what the scan reads
const ODD: [&str; 5] = [
    "<c><v>1<!-- a -->2</v></c>",
    "<c><v>1<![CDATA[2]]>3</v><f>A1&lt;&#x41;<![CDATA[&]]></f></c>",
    "<c t='str'><v>a\r\nb&#13;</v></c>\n <!-- between --> <?pi x?>",
    "<c t='inlineStr'><is><t xml:space='preserve'> x <?pi y?>z</t></is></c>",
    "<x:c><x:v>4</x:v></x:c><c r='&#66;7'><v/><v>&#x32;</v></c>",
];

#[test]
fn a_sheet_held_as_a_tree_keeps_the_rows_it_shares_with_the_version_before() {
    let limits = Limits::default();
    let mut dice = Dice(21);
    let mut xml = String::from(HEAD);
    for n in 1..=900 {
        let row = row(&mut dice, n * 3);
        let row = String::from_utf8(row.bytes().unwrap().into_owned()).unwrap();
        xml += &row.replace("</row>", &(ODD[dice.below(5)].to_owned() + "</row>\n"));
    }
    xml += TAIL;
    let bytes: Arc<[u8]> = xml.into_bytes().into();
    let mut store = Arc::new(SheetStore::build(
        "sheet.xml",
        std::io::Cursor::new(Arc::clone(&bytes)),
        &limits,
    ));
    store.decoded().unwrap();
    let mut was = tree(&bytes);
    for step in 0..12 {
        let now = with_rows(&was, |rows| {
            for _ in 0..4 {
                let at = dice.below(rows.len());
                let Some(number) = rows[at].as_element().and_then(|r| py_int(r.attribute(None, "r")?)) else {
                    continue;
                };
                let row = row(&mut dice, number);
                let head = format!("{HEAD}{}{TAIL}", String::from_utf8_lossy(&row.bytes().unwrap()));
                let row = tree(head.as_bytes())
                    .root()
                    .children()
                    .get(1)
                    .unwrap()
                    .as_element()
                    .unwrap()
                    .clone();
                match dice.below(3) {
                    0 => drop(rows.remove(at)),
                    _ => rows[at] = row.children().get(0).unwrap().clone(),
                }
            }
        });
        let whole = Arc::new(SheetStore::build(
            "sheet.xml",
            std::io::Cursor::new(now.write()),
            &limits,
        ));
        whole.decoded().unwrap();
        let made = SheetStore::after(
            &store,
            &PartVersion::Tree(was),
            &PartVersion::Tree(now.clone()),
            &limits,
        );
        let made = Arc::new(made.unwrap_or_else(|| panic!("step {step} read whole")));
        assert!(made.kept >= 800);
        assert_eq!(told(&made), told(&whole), "step {step}");
        (store, was) = (made, now);
    }
}

#[test]
fn a_tree_whose_rows_may_be_numbered_otherwise_is_read_whole() {
    let limits = Limits::default();
    let xml = (1..=900).fold(String::from(HEAD), |xml, n| {
        xml + &format!(r#"<row r="{}"><c><v>1</v></c></row>"#, n * 3)
    });
    let bytes: Arc<[u8]> = (xml + TAIL).into_bytes().into();
    let was = tree(&bytes);
    let store = Arc::new(SheetStore::build("sheet.xml", std::io::Cursor::new(bytes), &limits));
    store.decoded().unwrap();
    // rows not numbered by their own `r`, or something else among them
    let part = |tree: &Tree| PartVersion::Tree(tree.clone());
    let odd_one = |xml: &str| {
        let node = tree(format!("{HEAD}{xml}{TAIL}").as_bytes())
            .root()
            .children()
            .get(1)
            .unwrap()
            .clone();
        let node = node.as_element().unwrap().children().get(0).unwrap().clone();
        with_rows(&was, |rows| rows.insert(rows.len() / 2, node))
    };
    for xml in ["<row/>", r#"<row r="x"/>"#, r#"<other r="1500"/>"#, r#"<row r="1"/>"#] {
        let now = odd_one(xml);
        let after = SheetStore::after(&store, &part(&was), &part(&now), &limits);
        let unread = Arc::new(SheetStore::build(
            "sheet.xml",
            std::io::Cursor::new(now.write()),
            &limits,
        ));
        unread.decoded().unwrap();
        match xml {
            r#"<row r="1"/>"# => assert_eq!(told(&Arc::new(after.unwrap())), told(&unread)),
            _ => assert!(after.is_none(), "{xml}"),
        }
        assert!(
            SheetStore::after(&unread, &part(&now), &part(&was), &limits).is_none(),
            "{xml}, before"
        );
    }
}

#[test]
fn a_row_written_leaves_every_other_block_shared() {
    let (mut dice, limits) = (Dice(9), Limits::default());
    let was = made(&mut dice, 9_000);
    let bytes = std::io::Cursor::new(was.to_vec().unwrap());
    let store = Arc::new(SheetStore::build("sheet.xml", bytes, &limits));
    for at in 0..was.count() {
        store.rows_from(at, &mut |_| false).unwrap();
    }
    let (at, piece) = was.first_from(4_000).unwrap();
    let new = row(&mut dice, piece.key());
    let now = was.spliced(HEAD.into(), vec![(at..at + 1, vec![new])], TAIL.into());
    let made = SheetStore::after(&store, &PartVersion::Pieces(was), &PartVersion::Pieces(now), &limits).unwrap();
    let (made, before) = (Arc::new(made).decoded().unwrap(), store.decoded().unwrap());
    let shared = |b: &&Placed| before.blocks.iter().any(|old| Arc::ptr_eq(&old.block, &b.block));
    let count = made.blocks.iter().filter(shared).count();
    // (some are of few rows, where a read that went on by steps left them)
    assert!(before.blocks.iter().any(|b| b.rows() < MIN_BLOCK_ROWS) && before.blocks.len() >= 6);
    assert!(count + 2 >= before.blocks.len(), "{count} of {}", before.blocks.len());
}
