//! What a dot chart's drawing needs of a line chart and of bars with a scatter, drawn as
//! PowerPoint and Word were measured to (`powerpoint/observations/chart-lying-dots.json`,
//! `word/observations/chart-lying-dots-word.json`, chart-lying-dots-2026-12-27): a line chart's
//! high-low lines, the title of the axis a scatter over lying bars has its numbers on, lines from
//! the axis under every dot, and the legend's order and the plot's height where the categories run
//! upwards.

use super::combined_tests::{axis, boxes, legend_of, lines, plot, series, space, words, FIXED};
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

/// Bars unseen with two series of dots over them, each dot with a line from the axis.
fn lying_dots(line: &str) -> String {
    let circle = r#"<c:marker><c:symbol val="circle"/><c:size val="10"/><c:spPr><a:solidFill><a:srgbClr val="ED8B00"/></a:solidFill></c:spPr></c:marker>"#;
    let bars = format!(
        r#"<c:errBars><c:errDir val="x"/><c:errBarType val="minus"/><c:errValType val="percentage"/><c:noEndCap val="1"/><c:val val="100"/>{LINE}</c:errBars>"#
    );
    let dots = |index, values: &[f64]| series("scatterChart", index, values, &format!("{circle}{bars}"));
    let hidden = axis("valAx", 2, 1, false, "autoZero", "").replace(
        "<c:majorTickMark",
        &format!("<c:tickLblPos val=\"none\"/>{line}<c:majorTickMark"),
    );
    let axes = [
        axis("catAx", 1, 2, false, "min", ""),
        hidden,
        axis("valAx", 3, 4, false, "autoZero", "<c:max val=\"6\"/><c:min val=\"0\"/>"),
        axis("valAx", 4, 3, true, "max", ""),
    ];
    let holder = plot(
        "barChart",
        "bar",
        FIXED,
        &series("barChart", 0, &[1.0, 2.0, 3.0], ""),
        (1, 2),
    );
    let both = dots(1, &[1.0, 2.0, 3.0]) + &dots(2, &[3.0, 4.0, 5.0]);
    holder + &plot("scatterChart", "", "", &both, (3, 4)) + &axes.concat()
}

#[test]
fn every_line_from_the_axis_is_under_every_dot() {
    use ooxml_drawingml::drawable::Element;
    for rules in [&POWERPOINT, &WORD] {
        let laid = laid_by(&space(&lying_dots(""), ""), rules);
        let line = |e: &Element| matches!(e, Element::Connector(c) if super::point_look_tests::line(c.outline.as_ref()) == "1565C0 2");
        let last = laid.elements.iter().rposition(line).unwrap();
        let under = laid.elements.iter().take(last).filter(|e| {
            matches!(e, Element::Shape(s)
            if super::point_look_tests::hex(s.fill.as_ref()) == "ED8B00")
        });
        assert_eq!(under.count(), 0);
        assert_eq!(boxes(&laid).iter().filter(|(fill, _)| fill == "ED8B00").count(), 6);
    }
}

#[test]
fn dots_over_bars_keep_the_legends_order_and_an_undrawn_axis_takes_no_room() {
    let legend = r#"<c:legend><c:legendPos val="b"/></c:legend>"#;
    assert_eq!(legend_of(&space(&lying_dots(""), legend)), ["S0", "S1", "S2"]);
    let bottom = |line: &str| {
        let laid = laid_by(&space(&lying_dots(line), ""), &POWERPOINT);
        let up = lines(&laid).into_iter().filter(|(_, b)| b[0] == b[2]);
        up.map(|(_, b)| b[3]).fold(0.0, f64::max)
    };
    let hidden = "<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>";
    let (drawn, undrawn) = (bottom(""), bottom(hidden));
    assert!((undrawn - drawn - 2.75).abs() < 0.01, "{undrawn} {drawn}");
}
