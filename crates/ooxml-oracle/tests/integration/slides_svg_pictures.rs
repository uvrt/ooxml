//! Pictures in `ppt_add_svg` (`<image href="asset:key"/>`, `href="b1"`) through a host with a made-up
//! catalogue (`tests/data/icons`): an icon beside its text in one call, on a tile, turned with its group;
//! a photo in a card; what is stored of them; names that are not there; and what the reply says.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{add, row, slide, svg};
use crate::slides_host::session_of;
use crate::slides_tiles::{ok, DECK};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{HostSession, HostSettings};
use ooxml_opc::{Limits, Package};
use ooxml_session::assets::FolderCatalogue;
use ooxml_session::DocId;
use ooxml_session_slides::SlidesFormat;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

/// A deck with a blank slide `$s` last, the blobs `b1`, a photo of 240 by 135, `b2`, a text, and `b3`, an
/// SVG that draws nothing; and, where `assets`, the icons as its catalogue.
fn host_with(assets: bool) -> HostSession {
    let icons = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/icons"));
    let mut settings = HostSettings::default();
    if assets {
        settings.assets = Some(Arc::new(FolderCatalogue::open(icons, None).unwrap()));
    }
    let mut format = SlidesFormat::new(repo_office_tables());
    format.assets = assets;
    let s = session_of(DECK, format, settings);
    let photo = std::fs::read(icons.join("photo.png")).unwrap();
    s.add_blob(Arc::from(photo), "photo.png", None).unwrap();
    s.add_blob(Arc::from(&b"words"[..]), "words.txt", None).unwrap();
    let empty = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'/>";
    s.add_blob(Arc::from(empty.as_bytes()), "empty.svg", None).unwrap();
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    s
}

/// What `inner` makes on the blank slide: the host and the reply.
fn made(inner: &str) -> (HostSession, Value) {
    let s = host_with(true);
    let reply = add(&s, &svg(inner), json!({}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    (s, reply)
}

/// The deck's SVGs, and how many PNGs it has.
fn media(s: &HostSession) -> (Vec<String>, usize) {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let package = Package::open(Arc::from(saved), &Limits::default()).unwrap();
    let names = package.part_names();
    let svgs = names.iter().filter(|n| n.ends_with(".svg")).map(|n| package.read(n));
    let svgs = svgs.map(|data| String::from_utf8(data.unwrap().unwrap().to_vec()).unwrap());
    (
        svgs.collect(),
        names
            .iter()
            .filter(|n| n.contains("/media/") && n.ends_with(".png"))
            .count(),
    )
}

/// The box of the reply's row `name`.
fn frame(reply: &Value, name: &str) -> [f64; 4] {
    std::array::from_fn(|side| row(reply, name)[3][side].as_f64().unwrap())
}

/// Each line of `cases`, `name => part`: the picture `name` of `xml` has the part.
fn have(xml: &str, cases: &str) {
    for (name, part) in cases.lines().map(|case| case.trim().split_once(" => ").unwrap()) {
        let mut pictures = xml.split("<p:pic>").map(|p| p.split("</p:pic>").next().unwrap());
        let own = pictures.find(|p| p.contains(&format!(" name=\"{name}\""))).unwrap();
        assert!(own.contains(part), "{name} {part}: {own}");
    }
}

/// The card of an icon and a text in one call: beside each other, level, one group and one undo step.
#[test]
fn an_icon_and_its_text_are_one_card_in_one_call() {
    let s = host_with(true);
    let before = slide(&s);
    let card = "<g id='card' style='display:flex; flex-direction:row; gap:8px; width:300px; align-items:center'
        transform='translate(40 130)'><image id='mark' href='asset:key' width='24' height='24' fill='var(--accent1)'/><text
        id='word' font-size='14'>Access</text></g>";
    let reply = add(&s, &svg(card), json!({}));
    let tally = "Made 1 text box(es), 1 picture(s), 1 group(s) on s:259";
    assert_eq!(reply["summary"], json!(tally), "{reply:#}");
    assert_eq!(
        *row(&reply, "$mark"),
        json!(["$mark", "259.7", "picture", [40, 130, 24, 24]])
    );
    let word = frame(&reply, "$word");
    assert!(
        word[0] == 72.0 && (word[1] + word[3] / 2.0 - 142.0).abs() < 0.11,
        "{word:?}"
    );
    // an SVG with its PNG, in the theme's colour, in the card's group
    let xml = slide(&s);
    let group = xml.split("name=\"card\"").nth(1).unwrap();
    have(group.split("</p:grpSp>").next().unwrap(), "mark => <asvg:svgBlip");
    assert!(media(&s).0[0].contains("MsftOfcThm_Accent1_Fill_v2"));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!((slide(&s), media(&s)), (before, (Vec::new(), 0)));
}

/// Cards of different length in a grid: each icon beside its title, no text over another.
#[test]
fn cards_in_a_grid_hold_an_icon_each() {
    let german = "Die Verkehrsüberwachung auf der Donaubrücke misst jede Nacht, und die Straßenbahnen halten sich an
        die Geschwindigkeitsbegrenzung, auch wenn es niemand sieht.";
    let cards = [("key", "Kurz."), ("shield-check", german), ("flag", "Bis Mai fertig.")];
    let cards = cards.iter().enumerate().map(|(n, (icon, text))| {
        format!(
            "<g id='card{n}' style='display:flex; flex-direction:column; gap:8px; padding:16px; background:#EEF2F7'><g
            style='display:flex; gap:10px; align-items:center'><image id='icon{n}' href='asset:{icon}' width='24' height='24'
            fill='#156082'/><text id='head{n}' font-size='16'>Titel {n}</text></g><text id='body{n}'
            font-size='13'>{text}</text></g>"
        )
    });
    let grid =
        "transform='translate(60 60)' style='display:grid; grid-template-columns:repeat(3,1fr); gap:20px; width:840px'";
    let (s, reply) = made(&format!("<g {grid}>{}</g>", cards.collect::<String>()));
    for n in 0..3 {
        let of = |name: &str| frame(&reply, &format!("${name}{n}"));
        let (card, icon) = (of("card"), of("icon"));
        // (a flag twice as high as wide is fitted in the middle of its square)
        let (left, wide) = if n == 2 { (22.0, 12.0) } else { (16.0, 24.0) };
        let expected = [
            card[0] + left,
            76.0,
            wide,
            24.0,
            card[0] + 50.0,
            108.0,
            frame(&reply, "$card1")[3],
        ];
        let found = [
            icon[0],
            icon[1],
            icon[2],
            icon[3],
            of("head")[0],
            of("body")[1],
            card[3],
        ];
        assert!(
            expected.iter().zip(found).all(|(a, b)| (a - b).abs() < 0.11),
            "{expected:?} {found:?}"
        );
    }
    assert_eq!(reply["checks"]["collisions"], json!([]), "{reply:#}");
    let (svgs, pngs) = media(&s);
    assert_eq!((svgs.len(), pngs), (3, 3));
}

/// A tile written as a group is what `ppt_add_picture` makes of `tile`: a filled rounded square and the icon
/// in its middle, one group whose words are the icon's; and one drawing of the icon serves both.
#[test]
fn a_tile_is_the_one_ppt_add_picture_makes() {
    let (s, _) = made(
        "<g id='tile' transform='translate(60 60)' style='display:flex; padding:8px; background:var(--accent1);
        border-radius:8px'><image href='asset:key' width='32' fill='var(--bg1)'><title>Key</title></image></g>",
    );
    let place = json!({"asset": "key", "box": {"x": 60, "y": 60, "w": 48, "h": 48}, "fill": "bg1", "tile": {}, "alt_text": "Key"});
    ok(
        &s,
        "ppt_add_picture",
        json!({"doc": "d1", "slide": "$s", "items": [place]}),
    );
    let xml = slide(&s);
    let count = |part: &str| {
        xml.split("<p:grpSp>")
            .skip(1)
            .map(|g| g.matches(part).count())
            .collect::<Vec<_>>()
    };
    assert_eq!(count(r#"descr="Key""#), [2, 2]);
    for part in [
        r#"<a:ext cx="609600" cy="609600"/></a:xfrm><a:prstGeom prst="roundRect""#,
        r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:ln"#,
        r#"<a:off x="863600" y="863600"/><a:ext cx="406400" cy="406400"/>"#,
    ] {
        assert_eq!(count(part), [1, 1], "{part}: {xml}");
    }
    let (svgs, pngs) = media(&s);
    assert_eq!((svgs.len(), pngs), (1, 1));
}

/// Turned, mirrored, see-through, cut to its frame and round: PowerPoint's own ways, as it draws them
/// (powerpoint/observations/svg-pictures.json); its own size in units, points where the view box is the slide.
#[test]
fn a_picture_has_the_slides_own_turn_crop_and_corners() {
    let (s, reply) = made(
        "<g transform='translate(300 60) rotate(15)' style='display:flex'><image id='turned' href='asset:key'/></g>
        <image id='mirrored' href='asset:flag' transform='translate(600 60) scale(-1 1)' opacity='.4'/>
        <g style='display:flex; flex-direction:column; padding:10px; width:180px; background:#eee'><image id='photo' href='b1'
        width='100%' height='160' preserveAspectRatio='xMidYMid slice' style='border-radius:16px'/><text id='under'
        font-size='12'>Under it</text></g>
        <image id='round' href='photo.png' x='400' width='60' height='60' preserveAspectRatio='xMidYMid slice'
        style='border-radius:50%'/>",
    );
    have(
        &slide(&s),
        r#"turned => <a:xfrm rot="900000">
        mirrored => <a:xfrm flipH="1">
        mirrored => <a:alphaModFix amt="40000"/><a:extLst>
        photo => <a:srcRect l="21875" r="21875"/><a:stretch>
        photo => prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 10000"/>
        round => prst="ellipse""#,
    );
    let found = (frame(&reply, "$photo"), frame(&reply, "$under")[1]);
    assert_eq!(found, ([10.0, 10.0, 160.0, 160.0], 170.0));
    assert_eq!(frame(&reply, "$mirrored")[2..], [16.0, 32.0]);
}

/// An image many times is one file, and one PNG for each size; a later op of the batch reaches it.
#[test]
fn an_image_is_stored_once() {
    let s = host_with(true);
    let several = "<defs><image id='k' href='asset:key' width='20'/></defs><use href='#k'/><use href='#k' x='40'/><use
        href='#k' x='80'/><image id='large' x='300' href='asset:key' width='90'/><image x='400' href='b1' width='90'/><image
        x='500' href='b1' width='60'/>";
    let ops = json!([
        {"tool": "ppt_add_svg", "arguments": {"doc": "d1", "slide": "$s", "svg": svg(several)}},
        {"tool": "ppt_set_shape", "arguments": {"doc": "d1", "items": [{"target": "$large", "x": 640}]}}
    ]);
    ok(&s, "batch", json!({"ops": ops}));
    let (svgs, pngs) = media(&s);
    assert_eq!((slide(&s).matches("<p:pic>").count(), svgs.len(), pngs), (6, 1, 3));
    have(&slide(&s), r#"large => <a:off x="8128000""#);
}

/// Names that are not there refuse the call, all at once, each with what is near it; without a catalogue
/// there are blobs alone, and the way out does not give the SVG back.
#[test]
fn a_name_that_is_not_there_is_refused_with_those_near() {
    let s = host_with(true);
    let before = slide(&s);
    let of = |s: &HostSession, names: &str| {
        let images: String = names.split(", ").map(|n| format!("<image href='{n}'/>")).collect();
        add(s, &svg(&images), json!({}))["error"].clone()
    };
    let error = of(&s, "asset:shield-lock, asset:key, asset:ShieldCheck, kee, b9, b2");
    assert_eq!(
        (&error["code"], &error["field"]),
        (&json!("not_found"), &json!("svg")),
        "{error:#}"
    );
    let said = r#"the SVG names images that are not there: "shield-lock" (nearest: asset:key, asset:shield-check); "ShieldCheck" (nearest: asset:shield-check); "kee" (nearest: asset:key); "b9" (nearest: b1, b3); "b2" (nearest: b1, b3)"#;
    assert_eq!(error["message"], json!(said));
    assert_eq!(
        error["valid_options"],
        json!(["asset:key", "asset:shield-check", "b1", "b3"])
    );
    let find = &error["try_call"]["arguments"];
    assert_eq!(*find, json!({"queries": ["shield-lock", "ShieldCheck", "kee"]}));
    ok(&s, "ppt_find_asset", find.clone());
    assert_eq!(slide(&s), before);
    let bare = &of(&host_with(false), "asset:key")["try_call"];
    let without = json!({"doc": "d1", "slide": "s:259"});
    assert_eq!((&bare["fill"], &bare["arguments"]), (&json!(["svg"]), &without));
    let many: Vec<String> = (0..20).map(|n| format!("asset:none{n}")).collect();
    let many = of(&s, &many.join(", "));
    assert!(
        many["message"]
            .as_str()
            .unwrap()
            .ends_with("\"none11\"; there may be more"),
        "{many:#}"
    );
}

/// What is not opened here, or cannot be done to an image, is told, with what to write; the rest is made.
#[test]
fn what_is_not_made_of_an_image_is_told() {
    let data = "A".repeat(5_000);
    let (s, reply) = made(&format!(
        "<image id='web' href='https://example.com/a.png' width='900' height='9'/><image id='file' href='icons/a.svg'/><image
        id='empty'/><image id='held' href='data:image/png;base64,{data}'/><image id='toned' href='b1' fill='red'/><image id='cut'
        href='asset:logo' clip-path='url(#c)'/><image id='blank' href='b3' fill='red'/>"
    ));
    assert_eq!(slide(&s).matches("<p:pic>").count(), 3);
    let none = "no address is fetched or opened: name an image blob the application gives (b1) or an asset (asset:ID)";
    let round = "clip-path is not made on a picture: border-radius rounds one, 50% to an ellipse";
    let whole = format!("{none}, or place the whole SVG with ppt_add_picture");
    let told = json!({none: "web, file, empty", whole: "held", round: "cut"});
    assert_eq!(reply["data"]["not_made"], told);
    let kept = "fill colours an SVG alone: a bitmap keeps its colours";
    let own = "its SVG takes no colour: the picture keeps its own";
    assert_eq!(reply["data"]["approximated"], json!({kept: "toned", own: "blank"}));
}

/// A text over a photo is judged by the photo's edge; a photo too large for its group is told as a text is.
#[test]
fn a_photo_is_seen_by_the_edges_and_the_overflow() {
    let (_, reply) = made(
        "<image id='photo' href='b1' x='60' y='60'/><text id='long' x='80' y='100' font-size='20'>A caption that runs on past
        the photo's right side</text><g id='small' transform='translate(500 60)' style='display:flex; width:100px'><image
        href='b1'/></g>",
    );
    let edge = &reply["data"]["edges"][0];
    let (long, photo) = (&row(&reply, "$long")[1], &row(&reply, "$photo")[1]);
    assert_eq!((&edge["shape"], &edge["of"]), (long, photo), "{reply:#}");
    let short = json!([{"group": "$small", "needs": [240, 135], "has": [100, 135],
        "largest": {"part": "image", "size": [240, 135]}}]);
    assert_eq!(reply["data"]["overflow"], short);
}

/// Fallbacks of more pixels than a call may draw refuse it before any is drawn, with the size that would do.
#[test]
fn pictures_too_large_together_are_refused() {
    let sizes = (0..6).map(|n| format!("<image id='i{n}' href='asset:key' width='85{n}'/>"));
    let sizes = sizes.collect::<String>() + "<image id='small' href='asset:key'/>";
    let error = add(&host_with(true), &svg(&sizes), json!({}))["error"].clone();
    let said = error["message"].as_str().unwrap();
    let large = "come to 76 million pixels, at most 64: i0 850 x 850 pt, i1 851 x 851 pt";
    assert!(said.contains(large) && !said.contains("small"), "{said}");
    let first = error["valid_options"][0].as_str().unwrap();
    let side: f64 = first.split(' ').nth(1).unwrap().parse().unwrap();
    let pixels = (side * 300.0 / 72.0).powi(2) * 6.0;
    assert!(pixels > 63e6 && pixels < 64e6, "{first}");
}
