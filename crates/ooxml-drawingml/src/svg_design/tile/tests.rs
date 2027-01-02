//! Icons on their tiles, in the look `tile` (an icon of 20 on a tile of 30), `bare` (20, no side said) and `pin`
//! (no tile). A case is what is written and, after `=>`, each tile and icon made, then what was noted.

use super::super::tests::design;
use super::super::Item;
use super::*;

fn read(inner: &str) -> String {
    fn all(items: &[Item], within: &str, out: &mut Vec<String>) {
        let short = |all: [f64; 4]| all.map(|v| ((v * 10.0).round() / 10.0).to_string()).join(" ");
        for item in items {
            match &item.made {
                Made::Group(members) => all(members, "+", out),
                Made::Shape(shape) => {
                    let [x, y, right, bottom] = shape.form.extent();
                    let tile = shape.worn.as_ref().and_then(|worn| worn.tile);
                    let what = match tile.map(|tile| tile.sides) {
                        Some(Some((icon, side))) => format!("tile of {icon}/{side}"),
                        Some(None) => "tile".to_owned(),
                        None => "box".to_owned(),
                    };
                    out.push(format!("{within}{what} {}", short([x, y, right - x, bottom - y])));
                }
                Made::Picture(picture) => {
                    let look = picture.look.as_ref();
                    let what = match (look.is_some_and(|look| look.size), &picture.worn) {
                        (_, Some(_)) => "photo",
                        (true, _) => "icon",
                        _ => "own icon",
                    };
                    out.push(format!("{within}{what} {}", short(picture.frame)));
                }
                Made::Text(block) => out.push(format!("text {}", (block.at.0 * 10.0).round() / 10.0)),
            }
        }
    }
    let made = design(inner);
    let mut out = Vec::new();
    all(&made.items, "", &mut out);
    out.extend(
        made.overflow
            .iter()
            .map(|o| format!("needs {} {}", o.needs.0, o.needs.1)),
    );
    out.extend(made.notes.iter().map(|n| n.what.to_string()));
    out.join(", ")
}

#[track_caller]
fn are(cases: &[(&str, &str)]) {
    for (written, expected) in cases {
        assert_eq!(&read(written), expected, "{written}");
    }
}

const ROW: &str = "<g style='display:flex; gap:10px; width:200px'>";

#[test]
fn an_image_in_a_look_is_an_icon_on_its_tile() {
    are(&[
        (
            "<image href='b1' look='tile'/>",
            "+tile of 20/30 0 0 30 30, +icon 5 5 20 20",
        ),
        (
            "<image href='b1' look='tile' x='100' y='50'/>",
            "+tile of 20/30 100 50 30 30, +icon 105 55 20 20",
        ),
        // (half as large again as the icon where no side is said; no tile)
        (
            "<image href='b1' look='bare'/>",
            "+tile of 20/30 0 0 30 30, +icon 5 5 20 20",
        ),
        ("<image href='b1' look='pin'/>", "icon 0 0 20 20"),
        // (a card's: the image as large as it is)
        (
            "<image href='b1' look='card'/>",
            "+tile of 24/36 0 0 36 36, +own icon 6 6 24 24",
        ),
        // points of the slide, however the drawing is scaled
        (
            "<g transform='scale(2)'><image href='b1' look='tile'/></g>",
            "+tile of 20/30 0 0 30 30, +icon 5 5 20 20",
        ),
        ("<image href='photo' look='card'/>", "photo 0 0 200 100"),
        (
            "<image href='bare' look='card'/>",
            "it states no size of its own: give it a width and a height",
        ),
    ]);
}

#[test]
fn what_an_image_says_is_its_tiles() {
    are(&[
        (
            "<image href='b1' look='tile' width='40' height='50'/>",
            "+tile 0 0 40 50, +icon 10 15 20 20",
        ),
        (
            "<image href='b1' look='tile' width='40'/>",
            "+tile 0 0 40 40, +icon 10 10 20 20",
        ),
        (
            "<image href='b1' look='tile' width='18'/>",
            &format!("+tile 0 0 18 18, +own icon 3 3 12 12, {SMALLER}"),
        ),
        (
            "<image href='b1' look='tile' style='padding:10px'/>",
            "+tile 0 0 40 40, +icon 10 10 20 20",
        ),
        (
            "<image href='b1' look='card' width='30'/>",
            "+tile 0 0 30 30, +own icon 5 5 20 20",
        ),
    ]);
}

#[test]
fn a_tile_has_its_place_in_a_group() {
    let image = "<image href='b1' look='tile'/>";
    let text = "<text font-size='10'>ab</text>";
    for (way, at) in [
        ("display:flex; gap:10px", 40.0),
        ("display:grid; grid-template-columns:30px 50px; gap:10px", 40.0),
        ("display:flex; flex-direction:column; gap:10px", 0.0),
    ] {
        for icon in [
            image,
            "<g look='tile'><image href='b1'/></g>",
            "<g look='tile' style='display:flex'><image href='b1'/></g>",
            "<g look='tile' style='display:flex'><image href='b1' width='20' height='20'/></g>",
        ] {
            let made = read(&format!("<g style='{way}'>{icon}{text}</g>"));
            let whole = made.contains("0 0 30 30,") && made.contains("icon 5 5 20 20") && made.contains("+tile");
            assert!(whole && made.ends_with(&format!("text {at}")), "{way} {icon}: {made}");
        }
    }
    // in the middle of its row, and with a share of it
    are(&[
        (
            &format!("{ROW}<rect width='9' height='50'/>{image}</g>"),
            "box 0 0 9 50, +tile of 20/30 19 0 30 30, +icon 24 5 20 20",
        ),
        (
            "<g style='display:flex; align-items:center; height:50px'><image href='b1' look='tile'/></g>",
            "+tile of 20/30 0 10 30 30, +icon 5 15 20 20",
        ),
    ]);
}

#[test]
fn a_group_with_one_icon_is_its_tile() {
    let flex =
        |more: &str, image: &str| format!("<g look='tile' style='display:flex; {more}'><image href='b1' {image}/></g>");
    let whole = "+tile of 20/30 0 0 30 30, +icon 5 5 20 20";
    are(&[
        ("<g look='tile'><image href='b1'/></g>", whole),
        ("<g look='tile'><title>a</title><image href='b1'/></g>", whole),
        (&flex("", ""), whole),
        (
            &flex("", "width='20' height='20'"),
            "+tile 0 0 30 30, +own icon 5 5 20 20",
        ),
        (&flex("", "width='24'"), "+tile 0 0 36 36, +own icon 6 6 24 24"),
        (&flex("width:40px", ""), "+tile 0 0 40 40, +icon 10 10 20 20"),
        (
            &flex("width:60px; height:40px; justify-content:flex-start", ""),
            "+tile 0 0 60 40, +icon 0 10 20 20",
        ),
        (
            &flex("width:18px", ""),
            &format!("+tile 0 0 18 18, +own icon 3 3 12 12, {SMALLER}"),
        ),
        // what people write today: room of its own around the icon
        (
            &flex("padding:5px", "width='20' height='20'"),
            "box 0 0 30 30, own icon 5 5 20 20",
        ),
        (&flex("padding:5px", ""), "box 0 0 30 30, icon 5 5 20 20"),
        // around an icon that says where it stands
        (
            "<g look='tile'><image href='b1' x='105' y='55'/></g>",
            "+tile of 20/30 100 50 30 30, +icon 105 55 20 20",
        ),
        // several, or a look for no icon: a card as before
        (
            "<g look='tile' style='display:flex'><image href='b1'/><image href='b1'/></g>",
            "box 0 0 40 20, icon 0 0 20 20, icon 20 0 20 20",
        ),
        (
            "<g look='card' style='display:flex'><image href='photo'/></g>",
            "box 1 1 202 102, own icon 2 2 200 100",
        ),
    ]);
}

#[test]
fn a_tile_is_round_and_as_its_element_says() {
    let tile = |more: &str| {
        let mut items = design(&format!("<image href='b1' look='tile' {more}/>")).items;
        match items.remove(0).made {
            Made::Group(mut members) => match members.remove(0).made {
                Made::Shape(shape) => *shape,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    };
    let corner = |more: &str| match tile(more).form {
        super::super::Form::Preset { corner, .. } => corner,
        other => panic!("{other:?}"),
    };
    assert_eq!(corner(""), None);
    assert_eq!(corner("style='border-radius:6px'"), Some(20_000));
    let own = |more: &str| tile(more).worn.unwrap().own;
    assert!(!own("fill='tx1'").fill && own("style='background:tx1'").fill && own("style='border-radius:6px'").corner);
    assert_eq!(
        read("<image href='b1' look='tile' style='background:tx1'/>")
            .matches(',')
            .count(),
        1
    );
}
