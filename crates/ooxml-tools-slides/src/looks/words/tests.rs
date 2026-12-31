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
            "line accent1 > accent1 alpha=0% 1 dash",
            "line accent1 > accent1 alpha=0% 1 dash",
        ),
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
        ("fill", "fill says nothing"),
        ("fill 90", "fill takes a colour"),
        ("fill mauve", "'mauve' is neither a hex colour nor a theme colour"),
        ("fill bg1 90", "not '90'"),
        ("fill bg1 >", "a colour on each side of >"),
        ("fill bg1 90 > bg2", "before >"),
        ("fill bg1 > bg2 400", "the angle is a number from 0 to 360"),
        ("line bg1 1 2", "not '2'"),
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
    ] {
        let said = message(given);
        assert!(said.contains(says), "{given}: {said}");
        assert!(LookWords::kept(given).is_none());
    }
}
