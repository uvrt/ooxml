//! Owns: the plain dot chart of a [`super::view`] written as the lying one it stands for
//! ([`written`], the parts nobody sees kept as the chart had them; [`fresh`], a new chart's),
//! those parts drawing from the columns [`helper_columns`] lists.
//!
//! Must not: work out a place or a line's ends, or write the workbook.

use super::cells::Cells;
use super::helpers::{helper_columns, helper_start, HelperColumn};
use super::view::{crossing, renamed, renumbered, turned};
use super::{parts, plot_area, val};
use crate::data::Source;
use crate::edit::create::parts::{no_labels, no_line, none_sp, num_ref, sp, str_ref, unique_id};
use crate::edit::make::Make;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, children, elements, local, text};
use ooxml_xml::Element;

/// The first index the unseen series are given: past any series of dots.
const UNSEEN: usize = 100;

/// The parts nobody sees.
struct Unseen {
    /// The bar plot with the series that carries the categories.
    bars: Owned,
    /// The scatter plot without its series.
    scatter: Owned,
    /// The range line's series, where the chart has one.
    line: Option<Owned>,
    /// The bars' value axis and that of the dots' places.
    axes: [Element; 2],
    /// Where the two axes seen cross, for categories that run as `orientation` says.
    crosses: Option<(String, [String; 2])>,
}

/// The view `view` of the lying dot chart `before`, as edited, written as one: the helper
/// columns from `start`. `None` where `before` is none, or `view` no longer has its data in
/// one column a series.
#[must_use]
pub fn written(view: &Element, before: &Element, start: u32) -> Option<Element> {
    let own = parts(before)?.ok()?;
    let make = Make::of(before);
    let mut scatter = Owned::open(own.scatter);
    for at in scatter.places("ser").into_iter().rev() {
        scatter.remove(at);
    }
    let [names, bars_own, values, places] = own.axes;
    let crosses = |axis: &Element| val(axis, "crosses").map(str::to_owned);
    build(
        view,
        &make,
        start,
        Unseen {
            bars: Owned::open(own.bars),
            scatter,
            line: own.line.map(Owned::open),
            axes: [bars_own.clone(), places.clone()],
            crosses: orientation(names).zip(crosses(names).zip(crosses(values)).map(|(a, b)| [a, b])),
        },
    )
}

fn orientation(axis: &Element) -> Option<String> {
    child(axis, "scaling")
        .and_then(|s| val(s, "orientation"))
        .map(str::to_owned)
}

/// The new chart `view` written as a lying one, its unseen parts made; `tail` ends its
/// series' unique ids.
pub(crate) fn fresh(view: &Element, make: &Make, tail: &str) -> Option<Element> {
    let start = helper_start(view, None)?;
    let set = |name: &str, value: &str| make.c(name).with_attr("val", value);
    let taken = |name| child(plot_area(view)?, name).and_then(|a| val(a, "axId")?.parse::<u64>().ok());
    let free = taken("catAx")?.max(taken("valAx")?) + 1;
    let axis = |id: u64, side: &str, limits: bool, crosses: &str, between: &str| {
        let mut scaling = make.c("scaling").with(set("orientation", "minMax"));
        if limits {
            scaling.push(set("max", "1"));
            scaling.push(set("min", "0"));
        }
        make.c("valAx")
            .with(set("axId", &id.to_string()))
            .with(scaling)
            .with(set("delete", "0"))
            .with(set("axPos", side))
            .with(
                make.c("numFmt")
                    .with_attr("formatCode", "General")
                    .with_attr("sourceLinked", "0"),
            )
            .with(set("majorTickMark", "none"))
            .with(set("minorTickMark", "none"))
            .with(set("tickLblPos", "none"))
            .with(none_sp(make))
            .with(set("crossAx", "0"))
            .with(set("crosses", crosses))
            .with(set("crossBetween", between))
            .close()
    };
    let carrier = make
        .c("ser")
        .with(set("idx", "0"))
        .with(set("order", "0"))
        .with(none_sp(make))
        .with(set("invertIfNegative", "0"))
        .with(unique_id(make, UNSEEN, tail));
    let bars = make
        .c("barChart")
        .with(set("barDir", "bar"))
        .with(set("grouping", "clustered"))
        .with(set("varyColors", "0"))
        .with(carrier)
        .with(no_labels(make, false))
        .with(set("gapWidth", "100"))
        .with(set("axId", "0"))
        .with(set("axId", "0"));
    let scatter = make
        .c("scatterChart")
        .with(set("scatterStyle", "lineMarker"))
        .with(set("varyColors", "0"))
        .with(set("axId", "0"))
        .with(set("axId", "0"));
    build(
        view,
        make,
        start,
        Unseen {
            bars,
            scatter,
            line: child(plot_area(view)?, "lineChart")
                .and_then(|plot| child(plot, "hiLowLines"))
                .map(|_| new_line(make, tail)),
            axes: [
                axis(free, "t", false, "autoZero", "between"),
                axis(free + 1, "r", true, "max", "midCat"),
            ],
            crosses: None,
        },
    )
}

/// The range line's series, without its data.
fn new_line(make: &Make, tail: &str) -> Owned {
    let set = |name: &str, value: &str| make.c(name).with_attr("val", value);
    make.c("ser")
        .with(set("idx", "0"))
        .with(set("order", "1"))
        .with(sp(make, vec![no_line(make)]))
        .with(make.c("marker").with(set("symbol", "none")))
        .with(set("smooth", "0"))
        .with(unique_id(make, UNSEEN + 1, tail))
}

/// A helper column as the chart draws from it.
struct Drawn {
    cells: Cells,
    header: &'static str,
    values: Vec<Option<f64>>,
}

impl Drawn {
    fn of(column: &HelperColumn, names: &Cells) -> Drawn {
        Drawn {
            cells: names.at(column.column),
            header: column.header.1,
            values: column.cells.iter().map(|c| Some(c.value)).collect(),
        }
    }

    /// Its `numRef`.
    fn held(&self, make: &Make) -> Owned {
        num_ref(make, &self.cells.formula(), &self.values, "General")
    }
}

/// The unseen parts' data: the categories, the places, and the range line's ends.
struct Beside {
    names: Element,
    places: Drawn,
    line: Option<[Drawn; 2]>,
}

/// `ser` given its name from the header of `column`, its index and its order.
fn titled(ser: &mut Owned, make: &Make, column: &Drawn, (idx, order): (usize, usize)) {
    for (name, value) in [("idx", idx.to_string()), ("order", order.to_string())] {
        ser.child_or_insert(name, Some(schema::SER), || make.c(name))
            .set_attr("val", &value);
    }
    put(
        ser,
        make.c("tx")
            .with(str_ref(make, &column.cells.header(), &[column.header.to_owned()])),
    );
}

/// `child` put in the place of `owner`'s one of its name.
fn put(owner: &mut Owned, child: Owned) {
    let name = child.local().to_owned();
    match owner.place(&name) {
        Some(at) => {
            owner.remove(at);
            owner.insert(at, child);
        }
        None => {
            owner.insert_ordered(Some(schema::SER), child);
        }
    }
}

fn build(view: &Element, make: &Make, start: u32, mut unseen: Unseen) -> Option<Element> {
    let plot = child(plot_area(view)?, "lineChart")?;
    let first = child(plot, "ser")?;
    let names = super::cells_of(first, "cat")?;
    let mut columns = helper_columns(view, start)?.into_iter().map(|c| Drawn::of(&c, &names));
    let beside = Beside {
        names: child(first, "cat")?.clone(),
        places: columns.next()?,
        line: columns.next().zip(columns.next()).map(|(from, length)| [from, length]),
    };
    let helpers = 1 + usize::from(beside.line.is_some());
    let mut out = Owned::open(view);
    let chart = out.child("chart")?;
    if let Some(legend) = chart.child("legend") {
        renumbered(legend, |at| Some(at + helpers));
        for at in (0..helpers).rev() {
            let gone = make.c("legendEntry").with(set(make, "idx", &at.to_string()));
            let place = legend.place("legendPos").map_or(0, |p| p + 1);
            legend.insert(place, gone.with(set(make, "delete", "1")));
        }
    }
    let area = chart.child("plotArea")?;
    let (names, values) = (child(plot_area(view)?, "catAx")?, child(plot_area(view)?, "valAx")?);
    let [bars_own, places] = unseen.axes.clone();
    bar_plot(&mut unseen, make, &beside, unused(plot), [names, &bars_own]);
    scatter_plot(&mut unseen, make, &beside, plot, [values, &places]);
    let mut shown = Owned::like(area.name(), "plotArea");
    for element in elements(plot_area(view)?) {
        match local(element) {
            "lineChart" => {
                shown.push(unseen.bars.clone());
                shown.push(unseen.scatter.clone());
            }
            "catAx" | "valAx" => axes(&mut shown, element, (names, values), &unseen, make),
            _ => shown.push(Owned::open(element)),
        }
    }
    *area = shown;
    Some(out.close())
}

fn set(make: &Make, name: &str, value: &str) -> Owned {
    make.c(name).with_attr("val", value)
}

/// An index for the first unseen series that no series of `plot` has.
fn unused(plot: &Element) -> usize {
    let taken = children(plot, "ser").filter_map(|s| val(s, "idx")?.parse::<usize>().ok());
    taken.max().unwrap_or(0).saturating_add(1).max(UNSEEN)
}

/// The axis ids of a plot.
fn on_axes(plot: &mut Owned, axes: [&Element; 2]) {
    for (at, axis) in plot.places("axId").into_iter().zip(axes) {
        if let Some(own) = plot.at(at) {
            own.set_attr("val", val(axis, "axId").unwrap_or_default());
        }
    }
}

/// The bar plot: the carrier's name, categories and places.
fn bar_plot(unseen: &mut Unseen, make: &Make, beside: &Beside, idx: usize, axes: [&Element; 2]) {
    on_axes(&mut unseen.bars, axes);
    let Some(carrier) = unseen.bars.child("ser") else {
        return;
    };
    titled(carrier, make, &beside.places, (idx, 0));
    put(carrier, Owned::open(&beside.names));
    put(carrier, make.c("val").with(beside.places.held(make)));
}

/// The scatter plot: the range line's series, then each series of dots.
fn scatter_plot(unseen: &mut Unseen, make: &Make, beside: &Beside, plot: &Element, axes: [&Element; 2]) {
    on_axes(&mut unseen.scatter, axes);
    let scatter = &mut unseen.scatter;
    if let Some(at) = scatter.place("dLbls") {
        scatter.remove(at);
    }
    let at = scatter.place("varyColors").map_or(1, |p| p + 1);
    let mut made = Vec::new();
    if let (Some([from, length]), Some(line)) = (&beside.line, &mut unseen.line) {
        titled(line, make, from, (unused(plot) + 1, 1));
        let mut bars = make
            .c("errBars")
            .with(set(make, "errDir", "x"))
            .with(set(make, "errBarType", "plus"))
            .with(set(make, "errValType", "cust"))
            .with(set(make, "noEndCap", "1"))
            .with(make.c("plus").with(length.held(make)));
        if let Some(shape) = child(plot, "hiLowLines").and_then(|l| child(l, "spPr")) {
            bars.push(Owned::open(shape));
        }
        put(line, bars);
        put(line, make.c("xVal").with(from.held(make)));
        put(line, make.c("yVal").with(beside.places.held(make)));
        made.push(line.clone());
    }
    let first = made.len() + 1;
    for (order, ser) in children(plot, "ser").enumerate() {
        made.push(dots(ser, make, beside, first + order));
    }
    if let Some(labels) = child(plot, "dLbls") {
        let mut labels = Owned::open(labels);
        turned(&mut labels, None, make);
        made.push(labels);
    }
    for (offset, element) in made.into_iter().enumerate() {
        scatter.insert(at + offset, element);
    }
}

/// The line plot's series `ser` as a scatter's.
fn dots(ser: &Element, make: &Make, beside: &Beside, order: usize) -> Owned {
    let mut out = Owned::open(ser);
    out.child_or_insert("order", Some(schema::SER), || make.c("order"))
        .set_attr("val", &order.to_string());
    if let Some(at) = out.place("cat") {
        out.remove(at);
    }
    if let Some(bars) = out.child("errBars") {
        bars.insert(0, set(make, "errDir", "x"));
    }
    let cache = Source::of(child(ser, "val")).cache();
    let code = cache.and_then(|c| child(c, "formatCode")).map(text);
    if let Some(labels) = out.child("dLbls") {
        turned(labels, Some(code.as_deref().unwrap_or("General")), make);
    }
    renamed(&mut out, "val", "xVal");
    put(&mut out, make.c("yVal").with(beside.places.held(make)));
    out
}

/// The axis `axis` of the view, and after it the unseen one of its plot.
fn axes(shown: &mut Owned, axis: &Element, (names, values): (&Element, &Element), unseen: &Unseen, make: &Make) {
    let [bars_own, places] = &unseen.axes;
    let runs = orientation(names);
    let kept = unseen.crosses.as_ref().filter(|(was, _)| Some(was) == runs.as_ref());
    let far = runs.as_deref() == Some("maxMin");
    let crosses = |at: usize, new: &'static str| {
        kept.and_then(|(_, own)| own.get(at))
            .map_or(new, String::as_str)
            .to_owned()
    };
    if local(axis) == "catAx" {
        // at the left whatever the values: the bars' own scale is not the one seen
        shown.push(crossing(axis, bars_own, &crosses(0, "min"), make));
        let own = val(bars_own, "crosses").unwrap_or("autoZero");
        shown.push(crossing(bars_own, names, own, make));
        return;
    }
    let mut own = crossing(axis, places, &crosses(1, if far { "max" } else { "autoZero" }), make);
    own.child_or_insert("crossBetween", Some(schema::VAL_AX), || make.c("crossBetween"))
        .set_attr("val", "midCat");
    shown.push(own);
    let mut side = crossing(places, values, val(places, "crosses").unwrap_or("max"), make);
    if let Some(scaling) = side.child("scaling") {
        let runs = runs.as_deref().unwrap_or("minMax");
        scaling
            .child_or_insert("orientation", Some(schema::SCALING), || make.c("orientation"))
            .set_attr("val", runs);
    }
    shown.push(side);
}
