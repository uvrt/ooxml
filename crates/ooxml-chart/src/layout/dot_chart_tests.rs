//! What a dot chart's drawing needs of a line chart and of bars with a scatter, drawn as
//! PowerPoint and Word were measured to (`powerpoint/observations/chart-lying-dots.json`,
//! `word/observations/chart-lying-dots-word.json`, chart-lying-dots-2026-12-27): a line chart's
//! high-low lines, and the title of the axis a scatter over lying bars has its numbers on.

use super::combined_tests::{axis, lines, plot, series, space, words, FIXED};
use super::point_look_tests::laid_by;
use crate::rules::{POWERPOINT, WORD};

const LINE: &str = r#"<c:spPr><a:ln w="25400"><a:solidFill><a:srgbClr val="1565C0"/></a:solidFill></a:ln></c:spPr>"#;

#[test]
fn a_line_charts_high_low_lines_run_between_its_lowest_and_highest_point() {
    let both = series("lineChart", 0, &[1.0, 4.0, 2.0], "") + &series("lineChart", 1, &[3.0, 1.0, 2.0], "");
    let lined = format!("{both}<c:hiLowLines>{LINE}</c:hiLowLines>");
    let axes = axis("catAx", 1, 2, true, "autoZero", "") + &axis("valAx", 2, 1, true, "autoZero", "");
    for rules in [&POWERPOINT, &WORD] {
        let of = |sers: &str| {
            let laid = laid_by(&space(&(plot("lineChart", "", FIXED, sers, (1, 2)) + &axes), ""), rules);
            let found = lines(&laid).into_iter().filter(|(look, _)| look == "1565C0 2");
            found
                .map(|(_, [_, top, _, bottom])| (bottom - top).abs())
                .collect::<Vec<_>>()
        };
        // 2 and 3 long; none where the two points are one
        let found = of(&lined);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0] * 1.5 - found[1]).abs() < 0.01, "{found:?}");
        assert_eq!(of(&both), Vec::<f64>::new());
    }
}

#[test]
fn a_scatters_own_axis_under_lying_bars_has_its_title() {
    let title = "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Points</a:t></a:r></a:p></c:rich></c:tx></c:title>";
    let titled = |axis: String| {
        let after = "<c:delete val=\"0\"/>";
        axis.replace(after, &format!("{after}<c:axPos val=\"b\"/>{title}"))
    };
    let limits = "<c:max val=\"6\"/><c:min val=\"0\"/>";
    let axes = [
        axis("catAx", 1, 2, false, "min", ""),
        axis("valAx", 2, 1, true, "autoZero", ""),
        titled(axis("valAx", 3, 4, false, "autoZero", limits)),
        axis("valAx", 4, 3, true, "max", ""),
    ];
    let bars = plot(
        "barChart",
        "bar",
        FIXED,
        &series("barChart", 0, &[1.0, 2.0, 3.0], ""),
        (1, 2),
    );
    let dots = plot(
        "scatterChart",
        "",
        "",
        &series("scatterChart", 1, &[1.0, 2.0, 3.0], ""),
        (3, 4),
    );
    for rules in [&POWERPOINT, &WORD] {
        let found = words(&laid_by(&space(&(bars.clone() + &dots + &axes.concat()), ""), rules));
        let down = |text: &str| found.iter().find(|w| w.0 == text).map(|w| w.2);
        let (title, number) = (down("Points"), down("4"));
        assert!(
            title.zip(number).is_some_and(|(t, n)| t > n + 5.0),
            "{title:?} {number:?} {found:?}"
        );
    }
}
