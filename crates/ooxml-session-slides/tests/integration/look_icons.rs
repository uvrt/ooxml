//! A deck's named looks for icons, the tiles behind them and photos (production round 89, request 2,
//! part 3b): `ppt_add_picture` takes `look` on an item and an SVG `image` of `ppt_add_svg` has that of its
//! group; a changed look changes each, its image too, but for what a call or a person made its own.

use crate::common::{call_as, dot, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocId, DocKind, Session};
use ooxml_slides::looks::Worn;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use ooxml_tools::blobs::{Blob, BlobList};
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const TILE: &str = "fill accent2; corner 4; icon bg1 20 tile 30";
const ICON: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M2 2h20v20z'/></svg>";

/// The images of a call: `b1` a photo, `b2` an icon.
fn images() -> CallContext {
    let mut blobs = dot().0.clone();
    blobs.push(Blob {
        handle: "b2".into(),
        name: "bolt.svg".into(),
        mime: "image/svg+xml".into(),
        data: Arc::from(ICON.as_bytes()),
    });
    CallContext {
        blobs: Some(Arc::new(BlobList(blobs))),
        ..CallContext::default()
    }
}

struct Open<'s> {
    s: &'s Session,
    doc: String,
}

impl<'s> Open<'s> {
    fn bytes(s: &'s Session, bytes: &[u8]) -> Open<'s> {
        let doc = s
            .open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        Open { s, doc }
    }

    /// The deck with the look `tile`.
    fn new(s: &'s Session) -> Open<'s> {
        let open = Open::bytes(s, DECK);
        open.look("tile", TILE);
        open
    }

    fn reply(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        call_as(self.s, tool, arguments, &images())
    }

    #[track_caller]
    fn call(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.reply(tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    }

    #[track_caller]
    fn look(&self, name: &str, look: &str) -> Value {
        self.call("ppt_set_theme", json!({"looks": [{"name": name, "look": look}]}))
    }

    /// `item` added in the look `tile`, the icon at 100, 100 in a box of 60 where it says no other: what was
    /// made, a group with its tile and icon after it where it has one.
    #[track_caller]
    fn add(&self, mut item: Value) -> Vec<String> {
        for (key, value) in [("look", json!("tile")), ("image", json!("b2"))] {
            if item.get(key).is_none() {
                item[key] = value;
            }
        }
        if item.get("target").is_none() && item.get("box").is_none() {
            item["box"] = json!({"x": 100, "y": 100, "w": 60, "h": 60});
        }
        let reply = self.call("ppt_add_picture", json!({"slide": "s:256", "items": [item]}));
        let made = reply["created"][0].as_str().unwrap();
        // (the reply names the group; its tile and icon are in it)
        let ids = self.xml(made);
        let ids = ids
            .split("<p:cNvPr id=\"")
            .skip(1)
            .map(|after| after.split_once('"').unwrap().0);
        let slide = made.split_once('.').unwrap().0;
        ids.map(|id| format!("{slide}.{id}")).collect()
    }

    fn package(&self) -> Package {
        let saved = self.s.save(&DocId::parse(&self.doc).unwrap()).unwrap();
        Package::open(Arc::from(saved), &Limits::default()).unwrap()
    }

    fn part(&self, part: &str) -> String {
        String::from_utf8(self.package().read(part).unwrap().unwrap().to_vec()).unwrap()
    }

    /// The shape `address` of `part` as saved, and its record.
    #[track_caller]
    fn shape(&self, part: &str, address: &str) -> (String, Option<Worn>) {
        let tree = self.package().tree(part).unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let found = index.find(address.split_once('.').unwrap().1).unwrap();
        let shape = shape_at(tree.root(), &found.path).unwrap();
        (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
    }

    #[track_caller]
    fn xml(&self, address: &str) -> String {
        self.shape(SLIDE, address).0
    }

    #[track_caller]
    fn worn(&self, address: &str) -> Worn {
        self.shape(SLIDE, address).1.expect("a record of a look")
    }

    /// Left, top, width and height, points.
    #[track_caller]
    fn frame(&self, address: &str) -> [f64; 4] {
        let xml = self.xml(address);
        let number = |name: &str| {
            let (_, after) = xml.split_once(&format!(" {name}=\"")).unwrap();
            after.split_once('"').unwrap().0.parse::<f64>().unwrap() / 12_700.0
        };
        [number("x"), number("y"), number("cx"), number("cy")]
    }

    /// The SVG the icon `address` of `part` shows.
    #[track_caller]
    fn drawn(&self, part: &str, address: &str) -> String {
        let xml = self.shape(part, address).0;
        let (_, svg) = xml.split_once("svgBlip").unwrap();
        let (_, id) = svg.split_once("r:embed=\"").unwrap();
        let id = id.split_once('"').unwrap().0;
        let package = self.package();
        let target = package
            .relationships(part)
            .unwrap()
            .get(id)
            .unwrap()
            .target_part
            .clone()
            .unwrap();
        String::from_utf8(package.read(&target).unwrap().unwrap().to_vec()).unwrap()
    }

    /// How many images of each kind the saved deck holds: SVG, PNG (one is the deck's own).
    fn media(&self) -> (usize, usize) {
        let package = self.package();
        let names: Vec<String> = package.part_names();
        let of = |end: &str| {
            names
                .iter()
                .filter(|name| name.contains("/media/") && name.ends_with(end))
                .count()
        };
        (of(".svg"), of(".png"))
    }

    /// The one scheme colour the icon is in.
    #[track_caller]
    fn is_in(&self, address: &str, colour: &str) {
        let svg = self.drawn(SLIDE, address);
        assert!(svg.contains(&format!("MsftOfcThm_{colour}_Fill_v2")), "{svg}");
    }
}

#[track_caller]
fn near(is: [f64; 4], wanted: [f64; 4]) {
    for (is, wanted) in is.iter().zip(wanted) {
        assert!((is - wanted).abs() < 0.06, "{is}, not {wanted}");
    }
}

#[track_caller]
fn has(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(xml.contains(part), "{part} is not in {xml}");
    }
}

fn warned(reply: &Value) -> String {
    reply["warnings"].to_string()
}

#[test]
fn an_icon_stands_on_a_tile_as_its_look_says_and_follows_it() {
    let s = session();
    let open = Open::new(&s);
    let made = open.add(json!({"alt_text": "Power"}));
    let [group, tile, icon] = made.as_slice() else {
        panic!("{made:?}")
    };
    near(open.frame(tile), [115.0, 115.0, 30.0, 30.0]);
    near(open.frame(icon), [120.0, 120.0, 20.0, 20.0]);
    has(&open.xml(tile), &["accent2"]);
    open.is_in(icon, "Background1");
    assert_eq!(open.worn(tile).of, Worn::TILE);
    assert_eq!(open.worn(icon).of, Worn::ICON);
    assert_eq!(
        (open.worn(tile).own, open.worn(icon).own),
        (String::new(), String::new())
    );

    let before = open.part(SLIDE);
    let reply = open.look("tile", "fill accent4; corner 4; icon tx1 24 tile 40");
    assert!(reply["summary"].to_string().contains("2 shapes followed"), "{reply}");
    near(open.frame(tile), [110.0, 110.0, 40.0, 40.0]);
    near(open.frame(icon), [118.0, 118.0, 24.0, 24.0]);
    near(open.frame(group), [110.0, 110.0, 40.0, 40.0]);
    has(&open.xml(tile), &["accent4", "fmla=\"val 10000\""]);
    open.is_in(icon, "Text1");
    assert_eq!(open.media(), (1, 2), "the icon in its old colour is gone");

    let context = CallContext::default();
    let undone = call_as(&s, "undo", json!({"doc": open.doc}), &context);
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(open.part(SLIDE), before, "one step");
    open.is_in(icon, "Background1");
    assert_eq!(open.media(), (1, 2));
}

#[test]
fn icons_alike_share_their_images() {
    let s = session();
    let open = Open::new(&s);
    let icons: Vec<String> = (0..3).map(|_| open.add(json!({})).pop().unwrap()).collect();
    assert_eq!(open.media(), (1, 2));
    open.look("tile", "fill accent2; corner 4; icon accent6 20 tile 30");
    icons.iter().for_each(|icon| open.is_in(icon, "Accent6"));
    assert_eq!(open.media(), (1, 2));
}

#[test]
fn what_the_call_says_goes_over_the_look_and_stays() {
    let s = session();
    let open = Open::new(&s);
    let coloured = open.add(json!({"fill": "accent5", "tile": {"fill": "accent6", "preset": "ellipse"}}));
    let sized = open.add(json!({"size": 40}));
    let wide = open.add(json!({"tile": {"size": 50}}));
    near(open.frame(&sized[1]), [100.0, 100.0, 60.0, 60.0]);
    near(open.frame(&wide[1]), [105.0, 105.0, 50.0, 50.0]);
    near(open.frame(&wide[2]), [120.0, 120.0, 20.0, 20.0]);
    open.look("tile", "fill accent4; corner 8; icon tx1 24 tile 36");
    open.is_in(&coloured[2], "Accent5");
    has(&open.xml(&coloured[1]), &["accent6", "ellipse"]);
    near(open.frame(&coloured[1]), [112.0, 112.0, 36.0, 36.0]);
    near(open.frame(&sized[2]), [110.0, 110.0, 40.0, 40.0]);
    near(open.frame(&sized[1]), [100.0, 100.0, 60.0, 60.0]);
    open.is_in(&sized[2], "Text1");
    near(open.frame(&wide[1]), [105.0, 105.0, 50.0, 50.0]);
    near(open.frame(&wide[2]), [118.0, 118.0, 24.0, 24.0]);
}

#[test]
fn a_look_without_a_tile_gives_an_icon_alone_and_a_tile_without_a_side_grows_with_it() {
    let s = session();
    let open = Open::new(&s);
    open.look("mark", "icon accent3 18");
    let alone = open.add(json!({"look": "mark"}));
    assert_eq!(alone.len(), 1);
    near(open.frame(&alone[0]), [121.0, 121.0, 18.0, 18.0]);
    open.look("mark", "icon accent3 36");
    near(open.frame(&alone[0]), [112.0, 112.0, 36.0, 36.0]);
    // (no word says the tile's side: it is half as large again as the icon)
    open.look("spot", "fill accent2; icon bg1 12");
    let table = json!({"slide": "s:256", "box": {"x": 60, "y": 200, "w": 400, "h": 120}, "data": [["Site"], [""]]});
    let table = open.call("ppt_add_table", table)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let made = open.add(json!({"look": "spot", "target": format!("{table}/cell1,0")}));
    let sides = |open: &Open<'_>| (open.frame(&made[1])[2], open.frame(&made[2])[2]);
    assert_eq!(sides(&open), (18.0, 12.0));
    open.look("spot", "icon bg1 16");
    assert_eq!(sides(&open), (24.0, 16.0));
}

#[test]
fn what_a_person_moved_or_resized_stays_and_the_other_follows() {
    let s = session();
    let open = Open::new(&s);
    let moved = open.add(json!({}));
    let sized = open.add(json!({}));
    open.call(
        "ppt_set_shape",
        json!({"items": [
        {"targets": [moved[2]], "x": 130, "y": 120, "w": 20, "h": 20},
        {"targets": [sized[2]], "x": 117, "y": 117, "w": 26, "h": 26}]}),
    );
    let reply = open.look("tile", "fill accent2; corner 4; icon bg1 24 tile 40");
    near(open.frame(&moved[2]), [128.0, 118.0, 24.0, 24.0]);
    near(open.frame(&moved[1]), [110.0, 110.0, 40.0, 40.0]);
    near(open.frame(&sized[2]), [117.0, 117.0, 26.0, 26.0]);
    near(open.frame(&sized[1]), [110.0, 110.0, 40.0, 40.0]);
    assert!(warned(&reply).contains(&sized[2]), "{reply}");
    // (a colour a call gives later is its own too)
    open.call(
        "ppt_set_shape",
        json!({"items": [{"targets": [moved[2]], "fill": "accent5"}]}),
    );
    open.look("tile", "fill accent2; corner 4; icon tx1 24 tile 40");
    open.is_in(&moved[2], "Accent5");
    open.is_in(&sized[2], "Text1");
}

#[test]
fn a_deleted_tile_or_icon_leaves_the_other_following() {
    let s = session();
    let open = Open::new(&s);
    let (one, other) = (open.add(json!({})), open.add(json!({})));
    open.call(
        "ppt_arrange",
        json!({"action": "delete", "targets": [one[1], other[2]]}),
    );
    open.look("tile", "fill accent4; corner 4; icon tx1 24 tile 40");
    near(open.frame(&one[2]), [118.0, 118.0, 24.0, 24.0]);
    open.is_in(&one[2], "Text1");
    near(open.frame(&other[1]), [110.0, 110.0, 40.0, 40.0]);
    has(&open.xml(&other[1]), &["accent4"]);
}

#[test]
fn an_icon_in_a_cell_stays_in_it_after_a_row_above() {
    let s = session();
    let open = Open::new(&s);
    let table = json!({"slide": "s:256", "box": {"x": 60, "y": 200, "w": 400, "h": 120},
        "data": [["Site", "State"], ["North", ""], ["South", ""]]});
    let table = open.call("ppt_add_table", table)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let made = open.add(json!({"target": format!("{table}/cell1,1")}));
    let middle = |address: &str| {
        let [x, y, w, h] = open.frame(address);
        (x + w / 2.0, y + h / 2.0)
    };
    let was = middle(&made[0]);
    near(
        open.frame(&made[1])[2..]
            .try_into()
            .map(|[w, h]: [f64; 2]| [0.0, 0.0, w, h])
            .unwrap(),
        [0.0, 0.0, 30.0, 30.0],
    );
    open.call(
        "ppt_edit_table",
        json!({"target": table, "action": "insert_row", "index": 1}),
    );
    let lower = middle(&made[0]);
    assert!(lower.1 > was.1 + 10.0, "{was:?} {lower:?}");
    open.look("tile", "fill accent2; corner 4; icon tx1 14 tile 22");
    let now = middle(&made[0]);
    assert!(
        (now.0 - lower.0).abs() < 1.0 && (now.1 - lower.1).abs() < 1.0,
        "{lower:?} {now:?}"
    );
    let [.., w, _] = open.frame(&made[1]);
    assert!((w - 22.0).abs() < 0.06, "{w}");
    open.is_in(&made[2], "Text1");
    // and it is still the cell's
    open.call(
        "ppt_edit_table",
        json!({"target": table, "action": "insert_row", "index": 1}),
    );
    assert!(middle(&made[0]).1 > now.1 + 10.0);
}

#[test]
fn a_photo_has_the_line_corner_and_shadow() {
    let s = session();
    let open = Open::new(&s);
    open.look(
        "frame",
        "fill accent2; line accent3 2; corner 6; shadow #000000 alpha=20% blur 4 distance 2 angle 90; icon bg1 20",
    );
    let photo = open.add(json!({"look": "frame", "image": "b1"})).remove(0);
    let xml = open.xml(&photo);
    has(&xml, &["accent3", "25400", "roundRect", "outerShdw"]);
    assert!(!xml.contains("accent2"), "{xml}");
    near(open.frame(&photo), [100.0, 100.0, 60.0, 60.0]);
    assert_eq!(open.worn(&photo).of, Worn::PICTURE);
    open.look("frame", "line accent6 1; corner none; shadow none; icon bg1 30");
    let xml = open.xml(&photo);
    has(&xml, &["accent6", "12700", "prst=\"rect\""]);
    assert!(!xml.contains("outerShdw"), "{xml}");
    near(open.frame(&photo), [100.0, 100.0, 60.0, 60.0]);
    // on a tile of the call's, that has the look
    let made = open.add(json!({"look": "frame", "image": "b1", "tile": {"fill": "accent4"}}));
    has(&open.xml(&made[1]), &["accent6", "accent4"]);
    assert!(open.shape(SLIDE, &made[2]).1.is_none());
}

#[test]
fn an_icon_replaced_takes_no_look_and_is_told_what_does() {
    let s = session();
    let open = Open::new(&s);
    let photo = open.add(json!({"look": "", "image": "b1"})).remove(0);
    let reply = open.reply(
        "ppt_add_picture",
        json!({"items": [{"target": photo, "image": "b2", "look": "tile"}]}),
    );
    assert_eq!(reply["ok"], json!(false), "{reply}");
    assert!(reply["error"].to_string().contains("give fill alone"), "{reply}");
    let again = json!({"items": [{"target": photo, "image": "b1", "look": "tile"}]});
    open.call("ppt_add_picture", again);
    assert_eq!(open.worn(&photo).of, Worn::PICTURE);
}

#[test]
fn an_icon_of_a_drawing_has_its_groups_look() {
    let s = session();
    let open = Open::new(&s);
    let svg = "<svg viewBox='0 0 960 540'><g look='tile'><rect x='100' y='100' width='30' height='30'/>\
               <image href='b2' x='105' y='105'/><image href='b2' x='200' y='100' width='40' height='40' fill='#FF0000'/></g></svg>";
    let reply = open.call("ppt_add_svg", json!({"slide": "s:256", "svg": svg}));
    let made: Vec<&str> = reply["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    let icons: Vec<&&str> = made
        .iter()
        .filter(|id| open.xml(id).contains("svgBlip") && !open.xml(id).contains("<p:grpSp"))
        .collect();
    let [taken, own] = icons.as_slice() else {
        panic!("{made:?}")
    };
    near(open.frame(taken), [105.0, 105.0, 20.0, 20.0]);
    open.is_in(taken, "Background1");
    near(open.frame(own), [200.0, 100.0, 40.0, 40.0]);
    open.look("tile", "fill accent2; corner 4; icon tx1 24 tile 30");
    near(open.frame(taken), [103.0, 103.0, 24.0, 24.0]);
    open.is_in(taken, "Text1");
    near(open.frame(own), [200.0, 100.0, 40.0, 40.0]);
    assert!(open.drawn(SLIDE, own).contains("FF0000"));
}

/// The first shape `ppt_add_svg` makes of `inner`, with what is in it.
#[track_caller]
fn drawn_first(open: &Open<'_>, inner: &str) -> (Value, String) {
    let svg = format!("<svg viewBox='0 0 960 540'>{inner}</svg>");
    let reply = open.call("ppt_add_svg", json!({"slide": "s:256", "svg": svg}));
    let first = reply["created"][0].as_str().unwrap().to_owned();
    (reply, first)
}

/// `xml` without what numbers and names its shapes and its images, and how a text stands that is not there.
fn unnumbered(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some((at, name)) = [" id=\"", " val=\"", " name=\"", ":embed=\""]
        .iter()
        .filter_map(|name| Some((rest.find(name)?, name.len())))
        .min()
    {
        let (before, after) = rest.split_at(at + name);
        out.push_str(before);
        rest = &after[after.find('"').unwrap()..];
    }
    out + rest
}

#[test]
fn a_drawings_icon_on_its_tile_is_the_one_add_picture_makes_and_follows_the_same() {
    let s = session();
    let open = Open::new(&s);
    for look in [
        "fill accent2; line none; corner 4; icon bg1 20 tile 30",
        "fill accent2; line accent3 1 dash; shadow #000000 alpha=16% blur 10 distance 3 angle 90; icon bg1 20 tile 30",
        "icon bg1 20 tile 30",
    ] {
        open.look("tile", "remove");
        open.look("tile", look);
        let [made, tile, icon] = open
            .add(json!({"box": {"x": 100, "y": 100, "w": 30, "h": 30}}))
            .try_into()
            .unwrap();
        let drawings = [
            "<image href='b2' look='tile' x='100' y='100'/>",
            "<g look='tile' transform='translate(100 100)'><image href='b2'/></g>",
            "<g look='tile' transform='translate(100 100)' style='display:flex'><image href='b2'/></g>",
        ];
        let drawn: Vec<String> = drawings.iter().map(|inner| drawn_first(&open, inner).1).collect();
        let same = |when: &str| {
            for (drawn, inner) in drawn.iter().zip(drawings) {
                let (ours, theirs) = (open.xml(drawn), open.xml(&made));
                let part = |xml: &str, from: &str, to: &str| {
                    let (_, after) = xml.split_once(from).unwrap();
                    unnumbered(after.split_once(to).unwrap().0)
                };
                for (from, to) in [("<p:grpSpPr>", "</p:grpSpPr>"), ("<p:pic>", "</p:pic>")] {
                    assert_eq!(part(&ours, from, to), part(&theirs, from, to), "{look} {inner} {when}");
                }
                for from in ["<a:off", "<a:prstGeom", "gave=", " of="] {
                    let at = |xml: &str| {
                        let sp = xml.split_once("<p:sp>").unwrap().1;
                        sp.split_once(from).unwrap().1.split_once("/>").unwrap().0.to_owned()
                    };
                    assert_eq!(at(&ours), at(&theirs), "{look} {inner} {when}: {from}");
                }
            }
        };
        same("as made");
        open.look("tile", "fill accent4; corner 8; icon tx1 24 tile 40");
        near(open.frame(&tile), [95.0, 95.0, 40.0, 40.0]);
        near(open.frame(&icon), [103.0, 103.0, 24.0, 24.0]);
        same("followed");
    }
}

#[test]
fn a_drawings_photo_has_the_line_corner_and_shadow() {
    let s = session();
    let open = Open::new(&s);
    open.look("tile", "fill accent2; line accent3 2; corner 6; icon bg1 20");
    let (_, photo) = drawn_first(&open, "<image href='b1' look='tile' width='100' height='80'/>");
    assert_eq!(open.worn(&photo).of, Worn::PICTURE);
    has(&open.xml(&photo), &["roundRect", "w=\"25400\"", "accent3"]);
    open.look("tile", "fill accent2; line accent4 3; corner 6; icon bg1 20");
    has(&open.xml(&photo), &["w=\"38100\"", "accent4"]);
}

#[test]
fn a_side_a_drawing_states_is_its_tiles_own() {
    let s = session();
    let open = Open::new(&s);
    let (reply, made) = drawn_first(&open, "<image id='go' href='b2' look='tile' width='18'/>");
    assert!(
        reply["data"]["approximated"].to_string().contains("made smaller"),
        "{reply}"
    );
    near(open.frame(&made), [0.0, 0.0, 18.0, 18.0]);
    assert_eq!(reply["data"]["made"][0][0], json!("$go"), "{reply}");
    open.look("tile", "fill accent4; corner 4; icon tx1 24 tile 40");
    near(open.frame(&made), [0.0, 0.0, 18.0, 18.0]);
    has(&open.xml(&made), &["accent4"]);
}

#[test]
fn an_imported_icon_takes_this_decks_look() {
    let s = session();
    let source = Open::new(&s);
    let made = source.add(json!({}));
    let ours = Open::bytes(&s, DECK);
    ours.look("tile", "fill accent4; corner 4; icon tx1 24 tile 40");
    let given = json!({"action": "import", "source_doc": source.doc, "slide": "s:256"});
    let reply = ours.call("ppt_manage_slides", given);
    let slide = reply["created"][0].as_str().unwrap();
    let names: Vec<String> = ours.package().part_names();
    let part = names
        .iter()
        .find(|name| name.as_str() == "ppt/slides/slide4.xml")
        .expect(slide);
    has(&ours.drawn(part, &made[2]), &["MsftOfcThm_Text1_Fill_v2"]);
    has(&ours.shape(part, &made[1]).0, &["accent4", "508000"]);
    has(&ours.shape(part, &made[2]).0, &["304800"]);
    assert_eq!(ours.media(), (1, 2), "what it came with is gone");
    assert_eq!(reply["data"]["looks"], json!({"tile": 2}), "{reply}");

    // a sample of that deck followed: as it is, then with an icon the copy had not
    let follow = || {
        let given = json!({"sample": "s:256", "sample_doc": source.doc, "copies": [slide]});
        ours.call("ppt_follow_sample", given)["data"]["copies"][0].clone()
    };
    let imported = ours.part(part);
    let said = follow();
    assert_eq!(said["changed"], json!(false), "{said}");
    assert_eq!(ours.part(part), imported);
    let added = source.add(json!({"box": {"x": 300, "y": 100, "w": 60, "h": 60}}));
    follow();
    has(&ours.drawn(part, &added[2]), &["MsftOfcThm_Text1_Fill_v2"]);
    has(&ours.shape(part, &added[2]).0, &["304800"]);
    assert_eq!(ours.media(), (1, 2));
    ours.look("tile", "icon accent6");
    for icon in [&made[2], &added[2]] {
        has(&ours.drawn(part, icon), &["MsftOfcThm_Accent6_Fill_v2"]);
    }
}

#[test]
fn check_finds_a_tile_in_its_look_in_the_template() {
    let s = session();
    let open = Open::new(&s);
    open.add(json!({}));
    let reply = open.call("check", json!({"include": ["template"]}));
    assert!(!reply.to_string().contains("s:256.2"), "{reply}");
}

/// The deck of `open` with `change` made to its first slide, as another program saves it.
fn rewritten<'s>(open: &Open<'s>, change: impl FnOnce(&str) -> String) -> Open<'s> {
    let (package, text) = (open.package(), open.part(SLIDE));
    let after = change(&text);
    assert_ne!(after, text, "nothing changed");
    let bytes = package.with_bytes(SLIDE, Arc::from(after.into_bytes())).save().unwrap();
    Open::bytes(open.s, &bytes)
}

#[test]
fn a_record_not_read_here_and_a_pasted_tile_leave_the_icon_alone() {
    let s = session();
    let open = Open::new(&s);
    let made = open.add(json!({}));
    let newer = rewritten(&open, |slide| slide.replace("icon bg1 20", "icon bg1 20 halo 3"));
    let before = newer.xml(&made[2]);
    newer.look("tile", "icon tx1 24 tile 40");
    assert_eq!(newer.xml(&made[2]), before);
    near(newer.frame(&made[1]), [110.0, 110.0, 40.0, 40.0]);

    // pasted with its source's formatting: its colour fixed, its style gone
    let pasted = rewritten(&open, |slide| {
        let at = slide.find("of=\"tile\"").unwrap();
        let (before, tile) = slide.split_at(at);
        let tile = tile.replacen("<a:schemeClr val=\"accent2\"/>", "<a:srgbClr val=\"112233\"/>", 1);
        let (from, to) = (tile.find("<p:style>").unwrap(), tile.find("</p:style>").unwrap());
        format!("{before}{}{}", &tile[..from], &tile[to + "</p:style>".len()..])
    });
    let before = (pasted.xml(&made[1]), pasted.xml(&made[2]));
    let reply = pasted.look("tile", "fill accent4; icon tx1 24 tile 40");
    assert_eq!((pasted.xml(&made[1]), pasted.xml(&made[2])), before);
    assert!(warned(&reply).contains(&made[2]), "{reply}");
}

#[test]
fn a_look_taken_away_leaves_the_icon_as_it_is() {
    let s = session();
    let open = Open::new(&s);
    let made = open.add(json!({}));
    open.call("ppt_set_theme", json!({"looks": [{"name": "tile", "look": "remove"}]}));
    near(open.frame(&made[1]), [115.0, 115.0, 30.0, 30.0]);
    open.is_in(&made[2], "Background1");
    assert!(open.shape(SLIDE, &made[1]).1.is_none() && open.shape(SLIDE, &made[2]).1.is_none());
}

#[test]
fn the_look_new_shapes_get_by_default_is_no_icons() {
    let s = session();
    let open = Open::new(&s);
    open.call("ppt_set_theme", json!({"default_shape": "tile"}));
    let item = json!({"look": "", "tile": {}, "box": {"x": 100, "y": 100, "w": 60, "h": 60}});
    let made = open.add(item);
    has(&open.xml(&made[1]), &["accent1"]);
    assert!(made.iter().all(|one| open.shape(SLIDE, one).1.is_none()));
}
