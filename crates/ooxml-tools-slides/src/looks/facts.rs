//! Owns: what a shape states of each piece of a look, as values that compare whatever wrote them
//! (PowerPoint reorders what it saves, writes defaults out and declares other prefixes): a fill or a
//! line's colour ([`Paint`]), a line ([`Line`]), a shadow ([`shadow_of`]), a run's format
//! ([`run_says`]).
//!
//! Must not: change a shape, or say what follows from a difference.

use ooxml_drawingml::shape_props::{fill_of, line_fill};
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;

/// What starts the words of a theme colour.
const THEME: &str = "theme ";

/// A fill or a line's colour.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Paint {
    /// Each colour, and where it stands.
    pub stops: Vec<(i64, String)>,
    /// How they go: a gradient's angle or rings, `none`, or what is no colour, as written.
    pub way: String,
}

impl Paint {
    fn of(fill: &Element) -> Paint {
        let whole = |way: &str, stops| Paint {
            stops,
            way: way.to_owned(),
        };
        let one = |holder: &Element| holder.child_elements().next().map(|c| colour(c)).unwrap_or_default();
        match local(fill) {
            "noFill" => whole("none", Vec::new()),
            "solidFill" => whole("", vec![(0, one(fill))]),
            "gradFill" => {
                let stops = child(fill, "gsLst").into_iter().flat_map(|list| children(list, "gs"));
                let mut stops: Vec<(i64, String)> = stops.map(|stop| (number(stop, "pos"), one(stop))).collect();
                stops.sort_by_key(|(at, _)| *at);
                match (child(fill, "lin"), child(fill, "path")) {
                    (_, Some(path)) => whole(attr(path, "path").unwrap_or("path"), stops),
                    (lin, None) => whole(&format!("to {}", lin.map_or(0, |lin| number(lin, "ang"))), stops),
                }
            }
            _ => whole(&String::from_utf8_lossy(&fill.write()), Vec::new()),
        }
    }

    /// The fill `properties` (a shape's) state.
    pub(super) fn filling(properties: &Element) -> Option<Paint> {
        fill_of(properties).map(|fill| Paint::of(fill))
    }

    /// Whether it is the one `colour`, as it is.
    pub(super) fn is(&self, colour: &str) -> bool {
        self.way.is_empty() && matches!(self.stops.as_slice(), [(_, one)] if one == colour)
    }

    /// Its colours.
    pub(super) fn colours(self) -> Vec<String> {
        self.stops.into_iter().map(|(_, colour)| colour).collect()
    }
}

/// Whether every theme colour of `gave` is a fixed one in `now`, in its place where both have as many;
/// `None` where there is none to tell it by.
pub(super) fn fixed(gave: &[String], now: &[String]) -> Option<bool> {
    let theme = |colour: &String| colour.starts_with(THEME);
    if !gave.iter().any(theme) || now.is_empty() {
        return None;
    }
    Some(match gave.len() == now.len() {
        true => gave.iter().zip(now).all(|(gave, now)| !theme(gave) || !theme(now)),
        false => !now.iter().any(theme),
    })
}

fn number(element: &Element, name: &str) -> i64 {
    attr(element, name).and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}

/// A colour: a theme's by its name, and its modifiers in their order.
fn colour(element: &Element) -> String {
    let value = attr(element, "val").unwrap_or_default();
    let mut out = match local(element) {
        "schemeClr" => format!("{THEME}{value}"),
        "srgbClr" => format!("#{}", value.to_ascii_uppercase()),
        other => format!("{other} {value}"),
    };
    for modifier in element.child_elements() {
        out.push_str(&format!(
            " {}={}",
            local(modifier),
            attr(modifier, "val").unwrap_or_default()
        ));
    }
    out
}

/// A shape's line, each part as it states it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Line {
    pub paint: Option<Paint>,
    pub width: Option<i64>,
    pub dash: Option<String>,
}

impl Line {
    /// The line `properties` (a shape's) state.
    pub(super) fn of(properties: &Element) -> Line {
        let Some(line) = child(properties, "ln") else {
            return Line::default();
        };
        let dash = child(line, "prstDash").map(|dash| attr(dash, "val").unwrap_or(SOLID).to_owned());
        Line {
            paint: line_fill(line).map(|fill| Paint::of(fill)),
            width: attr(line, "w").map(|_| number(line, "w")),
            dash: dash.or_else(|| child(line, "custDash").map(|dash| String::from_utf8_lossy(&dash.write()).into())),
        }
    }
}

/// The dash of a line that states none (PowerPoint writes it out).
pub(super) const SOLID: &str = "solid";

/// The shadow `properties` (a shape's) state: `None` where they state no effects, which leaves its
/// style's; `Some(None)` where they state some, and no shadow.
#[allow(clippy::option_option, reason = "not stated, and stated as none, are two things")]
pub(super) fn shadow_of(properties: &Element) -> Option<Option<&Element>> {
    let list = child(properties, "effectLst")?;
    Some(child(list, "outerShdw").or_else(|| child(list, "prstShdw")))
}

/// A shadow's value: how it is drawn, and its colour.
pub(super) fn shadow_says(shadow: &Element) -> (String, String) {
    let of = |name| number(shadow, name);
    let drawn = format!(
        "{} {} {} {}",
        local(shadow),
        of("blurRad"),
        of("dist"),
        // (a whole turn is none)
        of("dir").rem_euclid(21_600_000)
    );
    let colour = shadow.child_elements().next().map(|c| colour(c));
    (drawn, colour.unwrap_or_default())
}

/// The colour of each run of text of `body` (a shape's); `inherited`, a theme's, where one states none.
pub(super) fn run_colours(body: &Element, inherited: &str) -> Vec<String> {
    let runs = children(body, "p").flat_map(|paragraph| children(paragraph, "r"));
    let colours = runs.map(|run| run_says(child(run, "rPr")?, "solidFill"));
    colours
        .map(|colour| colour.unwrap_or_else(|| inherited.to_owned()))
        .collect()
}

/// What a look may say of a run: its size, bold, italic and colour, as its properties name them.
pub(super) const OF_RUNS: [&str; 4] = ["sz", "b", "i", "solidFill"];

/// What a run's properties state of `name`, one of [`OF_RUNS`].
pub(super) fn run_says(run: &Element, name: &str) -> Option<String> {
    match name {
        "solidFill" => fill_of(run).map(|fill| {
            let paint = Paint::of(fill);
            let first = paint.stops.into_iter().next().map(|(_, colour)| colour);
            first.filter(|_| paint.way.is_empty()).unwrap_or(paint.way)
        }),
        "sz" => attr(run, name).map(str::to_owned),
        _ => attr(run, name).map(|on| if matches!(on, "1" | "true") { "1" } else { "0" }.to_owned()),
    }
}
