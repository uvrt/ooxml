use super::*;

fn read(given: &str) -> LookChange {
    LookChange::read(given).unwrap_or_else(|e| panic!("{given}: {}", e.message()))
}

fn message(given: &str) -> String {
    LookChange::read(given).unwrap_err().message().to_owned()
}

#[test]
fn a_look_said_is_read_as_the_same() {
    for (given, said) in [
        (EXAMPLE, EXAMPLE),
        (
            "fill none; line none; shadow none; corner none",
            "fill none; line none; corner 0; shadow none",
        ),
        (
            "FILL: accent 1 lumMod=75%\n line 2.5pt sysDot",
            "fill accent1 lumMod=75%; line 2.5 sysDot",
        ),
        (
            "fill accent1 > accent2 75% > #112233 alpha=0% 90",
            "fill accent1 > accent2 75% > #112233 alpha=0% 90",
        ),
        ("fill bg1 > accent1 Circle", "fill bg1 > accent1 circle"),
        (
            "line accent1 > accent1 alpha=0% 45 1 dash",
            "line accent1 > accent1 alpha=0% 45 1 dash",
        ),
        ("line bg1 > accent1 Radial 2", "line bg1 > accent1 circle 2"),
        ("line bg1 > accent1 dot", "line bg1 > accent1 dot"),
        ("text 112233 size 12 not_bold italic", "text #112233 12 not bold italic"),
        ("text not Bold not italic", "text not bold not italic"),
        (
            "fill bg1 > accent1 radial; line accent1 1 lgDashDot",
            "fill bg1 > accent1 circle; line accent1 1 lgDashDot",
        ),
        (
            "fill accent1 hueOff=5400000 satMod=110%",
            "fill accent1 hueOff=5400000 satMod=110%",
        ),
        ("text 32 bold; icon 20", "text 32 bold; icon 20"),
        ("icon bg1 size 20", "icon bg1 20"),
        ("icon bg1 20 Tile 30pt", "icon bg1 20 tile 30"),
        ("icon tile 30 size 20", "icon 20 tile 30"),
        ("shadow blur 4", "shadow blur 4"),
        ("fill accent3 inv", "fill accent3 inv"),
    ] {
        let words = read(given).says;
        assert_eq!(words.to_string(), said, "{given}");
        assert_eq!(LookWords::kept(said), Some(words), "{said}");
    }
}

#[test]
fn a_theme_colour_is_never_its_hex() {
    assert_eq!(
        read("fill Accent2; text text1 9").says.to_string(),
        "fill accent2; text tx1 9"
    );
}

#[test]
fn a_change_keeps_what_it_does_not_say() {
    let look =
        read("fill bg1; line accent1 1 dash; corner 6; shadow #000000 blur 9 angle 90; text tx1 12 bold; icon bg1 20");
    for (change, after) in [
        (
            "text 28",
            "fill bg1; line accent1 1 dash; corner 6; shadow #000000 blur 9 angle 90; text tx1 28 bold; icon bg1 20",
        ),
        (
            "line 2; shadow none; icon accent2",
            "fill bg1; line accent1 2 dash; corner 6; shadow none; text tx1 12 bold; icon accent2 20",
        ),
        (
            "fill inherit; text inherit; line none; shadow blur 3; corner 0",
            "line none; corner 0; shadow #000000 blur 3 angle 90; icon bg1 20",
        ),
        (
            "fill inherit; line inherit; corner inherit; shadow inherit; text inherit; icon tile 32",
            "icon bg1 20 tile 32",
        ),
        (
            "line accent1 > accent2; fill none; shadow inherit",
            "fill none; line accent1 > accent2 90 1 dash; corner 6; text tx1 12 bold; icon bg1 20",
        ),
    ] {
        assert_eq!(look.says.clone().changed(&read(change)).to_string(), after, "{change}");
    }
}

#[test]
fn what_is_no_look_is_refused_with_what_would_do() {
    for (given, says) in [
        ("", "say what the look is"),
        ("radius 6", "a look says fill, line, corner, shadow, text, icon"),
        ("fill bg1; fill bg2", "fill is said twice"),
        ("picture", "a look has none of picture, pattern, group, theme"),
        ("fill picture", "a look has none of picture"),
        ("line Theme 1", "its fill and line are a colour"),
        ("fill", "fill says nothing"),
        ("fill 90", "fill takes a colour"),
        ("fill mauve", "'mauve' is neither a hex colour nor a theme colour"),
        ("fill bg1 90", "not '90'"),
        ("fill bg1 >", "a colour on each side of >"),
        ("fill bg1 90 > bg2", "before >"),
        ("fill bg1 > bg2 400", "the angle is a number from 0 to 360"),
        ("line bg1 1 2", "not '2'"),
        ("line bg1 > bg2 1", "an angle, then the width: 90 0.75"),
        ("line bg1 > bg2 1 dash", "an angle, then the width"),
        ("corner -3", "points is a number from 0 to 1000"),
        ("corner 3 4", "one number of points"),
        ("shadow bg1 far 3", "blur, distance and angle"),
        ("shadow blur", "blur is a number"),
        ("text none", "text inherit leaves it out"),
        ("text 0.5", "1 to 400"),
        ("text tx1 heavy", "not 'heavy'"),
        ("text tx1 not", "not 'not'"),
        ("text not 12", "not 'not'"),
        ("icon bg1 20 30", "not '30'"),
        ("icon bg1 tile 30 tile 31", "not 'tile'"),
        ("icon bg1 20 tile", "the tile's side is a number"),
        ("icon tile 30 bg1", "not 'bg1'"),
        ("icon 0.5", "the size is 1 to 4000"),
    ] {
        let said = message(given);
        assert!(said.contains(says), "{given}: {said}");
        assert!(LookWords::kept(given).is_none());
    }
}

/// Words a look's text is made up of below, those that fit a piece and those that fit none.
const WORDS: &str = "bg1 accent2 accent 1 #DDE5DF 112233 phClr lumMod=75% alpha=16% alpha=33.333% tint=0.1% \
    hueOff=5400000 satMod=110% inv gray lumMod= = > > ; ; : \
    90 360 0.75 0.1 1000 12pt pt . 75% 33.3% 101% % -3 1e3 NaN \
    dash LGDASHDOT solid circle radial blur distance angle bold not not_bold italic size none inherit picture \
    \u{e9} \u{1F600} fill line corner shadow text icon tile";
/// Looks of which a few words, or letters, are changed below.
const LOOKS: [&str; 3] = [
    EXAMPLE,
    "fill accent1 > accent2 75% > #112233 alpha=0% 90; line accent1 > bg1 90 1 dash",
    "fill bg1 lumMod=95% > accent1 circle; text #112233 12 not bold italic; icon bg1 20",
];

/// Any words at all: no panic, and what is read is written so that it reads as the same.
#[test]
fn whatever_is_read_is_written_as_it_reads() {
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state >> 33).unwrap() % n
    };
    let mut read = 0;
    for round in 0..60_000 {
        let given = if round & 1 == 0 {
            let piece = Piece::ALL[below(Piece::ALL.len())].name();
            let more = (0..=below(5)).map(|_| words[below(words.len())]);
            std::iter::once(piece).chain(more).collect::<Vec<_>>().join(" ")
        } else {
            let mut look: Vec<String> = LOOKS[below(LOOKS.len())].split(' ').map(str::to_owned).collect();
            for _ in 0..=below(2) {
                let at = below(look.len());
                match below(3) {
                    0 => words[below(words.len())].clone_into(&mut look[at]),
                    1 => drop(look[at].pop()),
                    _ => look.insert(at, words[below(words.len())].to_owned()),
                }
            }
            look.join(" ")
        };
        let Ok(change) = LookChange::read(&given) else { continue };
        if change.says.is_empty() {
            continue;
        }
        read += 1;
        let said = change.says.to_string();
        assert_eq!(
            LookWords::kept(&said),
            Some(change.says),
            "{given:?} was written {said:?}"
        );
    }
    assert!(read > 2_000, "only {read} were looks");
}

/// What `describe` and `ppt_read_slides` say of a file's look, given back, is that look.
#[test]
fn a_files_look_as_it_is_described_is_read_as_the_same() {
    use ooxml_drawingml::look_words::{fill, line, text};
    use ooxml_drawingml::read::fill::fill as read_fill;
    use ooxml_drawingml::source::Outline;
    let filled = |inner: &str| {
        let xml =
            format!(r#"<a:spPr xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{inner}</a:spPr>"#);
        let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        read_fill(Some(tree.root())).unwrap()
    };
    let shade = r#"<a:schemeClr val="tx1"><a:lumMod val="75500"/><a:hueOff val="5400000"/><a:alpha val="16000"/></a:schemeClr>"#;
    let solid = format!("<a:solidFill>{shade}</a:solidFill>");
    let gradient = |middle: u32, way: &str| {
        format!(
            r#"<a:gradFill><a:gsLst><a:gs pos="0">{shade}</a:gs><a:gs pos="{middle}"><a:schemeClr val="accent2"/></a:gs><a:gs pos="100000"><a:srgbClr val="0A0B0C"/></a:gs></a:gsLst>{way}</a:gradFill>"#
        )
    };
    let same = |said: &str, want: &str| {
        let words = read(said).says;
        assert_eq!(words.to_string(), want, "{said}");
        assert_eq!(LookWords::kept(want), Some(words), "{said}");
    };
    let along = r#"<a:lin ang="5400000"/>"#;
    for inner in [
        "<a:noFill/>".to_owned(),
        solid.clone(),
        gradient(50_000, along),
        gradient(75_500, along),
    ] {
        let said = fill(&filled(&inner));
        same(&said, &said);
        for (width, dash) in [
            (None, None),
            (Some(9_525.0), None),
            (Some(19_050.0), Some("lgDashDotDot")),
        ] {
            let outline = Outline {
                fill: Some(filled(&inner)),
                width,
                dash: dash.map(str::to_owned),
                ..Outline::default()
            };
            let said = line("line", &outline);
            if said.contains('>') && width.is_none() {
                assert!(message(&said).contains("an angle, then the width"), "{said}");
            } else {
                same(&said, &said);
            }
        }
    }
    // (a file's rings are said in one word)
    let around = fill(&filled(&gradient(50_000, r#"<a:path path="circle"/>"#)));
    assert!(around.ends_with(" radial"), "{around}");
    same(&around, &around.replace("radial", "circle"));
    let colour = ooxml_colour::SourceColour::scheme("tx1");
    for (size, bold, italic) in [
        (Some(32.0), Some(true), None),
        (None, Some(false), Some(false)),
        (Some(10.5), None, Some(true)),
    ] {
        let said = text(Some(&colour), size, bold, italic).unwrap();
        same(&said, &said);
    }
    for not_a_looks in ["fill picture", "fill pattern", "fill group", "line theme"] {
        assert!(message(not_a_looks).contains("a look has none of"), "{not_a_looks}");
    }
}

/// A gradient line with one number, as a file's without a width is described: the refusal has the
/// caller's own look with both, so that one retry does.
#[test]
fn a_gradient_line_of_one_number_is_given_back_with_its_width() {
    for (given, mended) in [
        (
            "fill bg1; line accent1 > #112233 90; corner 6",
            "fill bg1; line accent1 > #112233 90 0.75; corner 6",
        ),
        (
            "line accent1 > accent2 75% > bg1 0 dash",
            "line accent1 > accent2 75% > bg1 0 0.75 dash",
        ),
        ("line: accent1 > bg1 1.5", "line accent1 > bg1 90 1.5"),
    ] {
        let error = LookChange::read(given).unwrap_err();
        let way_out = format!("{:?}", error.way_out());
        assert!(way_out.contains(&format!("\"{mended}\"")), "{given}: {way_out}");
        assert!(LookWords::kept(mended).is_some(), "{mended}");
    }
    let other = LookChange::read("line accent1 > bg1 90 dash 2").unwrap_err();
    assert!(format!("{:?}", other.way_out()).contains(EXAMPLE));
}
