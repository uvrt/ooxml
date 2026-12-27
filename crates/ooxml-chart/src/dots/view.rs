//! Owns: the plain dot chart a lying one stands for ([`view`]), as an upright one is
//! written: a line plot of the dots' series over the categories, the range line its high-low
//! lines, the two axes a reader sees, and a legend that knows the series alone.
//!
//! Must not: judge whether the chart is one ([`super::parts`] does).

use super::{parts, val, Parts};
use crate::edit::make::Make;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;

/// The dot chart the lying dot chart `root` stands for; `None` for any other chart.
#[must_use]
pub fn view(root: &Element) -> Option<Element> {
    let parts = parts(root)?.ok()?;
    let make = Make::of(root);
    let helpers = 1 + usize::from(parts.line.is_some());
    let mut out = Owned::open(root);
    let chart = out.child("chart")?;
    if let Some(legend) = chart.child("legend") {
        renumbered(legend, |at| at.checked_sub(helpers));
    }
    let area = chart.child("plotArea")?;
    let mut shown = Owned::like(area.name(), "plotArea");
    for element in elements(super::plot_area(root)?) {
        let [names, bars_own, values, places] = parts.axes;
        let axis = |own: &Element| val(own, "axId") == val(element, "axId") && val(own, "axId").is_some();
        match local(element) {
            "barChart" => shown.push(plot(&parts, &make)),
            "scatterChart" => {}
            "catAx" | "valAx" if axis(bars_own) || axis(places) => {}
            "catAx" => shown.push(crossing(element, values, "autoZero", &make)),
            "valAx" => {
                let far = child(names, "scaling").and_then(|s| val(s, "orientation")) == Some("maxMin");
                let mut own = crossing(element, names, if far { "max" } else { "autoZero" }, &make);
                own.child_or_insert("crossBetween", Some(schema::VAL_AX), || make.c("crossBetween"))
                    .set_attr("val", "between");
                shown.push(own);
            }
            _ => shown.push(Owned::open(element)),
        }
    }
    *area = shown;
    Some(out.close())
}

/// `axis` crossing `other`, where `crosses` says.
pub(super) fn crossing(axis: &Element, other: &Element, crosses: &str, make: &Make) -> Owned {
    let order = Some(crate::edit::axis_order(local(axis)));
    let mut out = Owned::open(axis);
    out.child_or_insert("crossAx", order, || make.c("crossAx"))
        .set_attr("val", val(other, "axId").unwrap_or_default());
    if let Some(at) = out.place("crossesAt") {
        out.remove(at);
    }
    out.child_or_insert("crosses", order, || make.c("crosses"))
        .set_attr("val", crosses);
    out
}

/// The legend's entries told by place, each place as `to` changes it (`None`: gone).
pub(super) fn renumbered(legend: &mut Owned, to: impl Fn(usize) -> Option<usize>) {
    for at in legend.places("legendEntry").into_iter().rev() {
        let Some(entry) = legend.at(at) else { continue };
        let place = entry.child("idx").and_then(|i| i.attr("val")?.parse().ok());
        match place.and_then(&to) {
            Some(place) => {
                if let Some(idx) = entry.child("idx") {
                    idx.set_attr("val", &place.to_string());
                }
            }
            None => {
                legend.remove(at);
            }
        }
    }
}

/// The line plot of the dots.
fn plot(parts: &Parts<'_>, make: &Make) -> Owned {
    let mut out = make
        .c("lineChart")
        .with(make.c("grouping").with_attr("val", "standard"));
    let own = |name: &str| child(parts.scatter, name).map(Owned::open);
    if let Some(varied) = own("varyColors") {
        out.push(varied);
    }
    let names = child(parts.carrier, "cat");
    for (order, dots) in parts.dots.iter().enumerate() {
        out.push(series(dots, names, order, make));
    }
    if let Some(mut labels) = own("dLbls") {
        turned(&mut labels, None, make);
        out.push(labels);
    }
    if let Some(line) = parts.line {
        let mut lines = make.c("hiLowLines");
        if let Some(shape) = child(line, "errBars").and_then(|b| child(b, "spPr")) {
            lines.push(Owned::open(shape));
        }
        out.push(lines);
    }
    out.push(make.c("marker").with_attr("val", "1"));
    out.push(make.c("smooth").with_attr("val", "0"));
    for axis in [parts.axes[0], parts.axes[2]] {
        out.push(make.c("axId").with_attr("val", val(axis, "axId").unwrap_or_default()));
    }
    out
}

/// The dots `ser` as a line plot's series over the categories `names`.
fn series(ser: &Element, names: Option<&Element>, order: usize, make: &Make) -> Owned {
    let mut out = Owned::open(ser);
    if let Some(at) = out.place("order") {
        if let Some(own) = out.at(at) {
            own.set_attr("val", &order.to_string());
        }
    }
    if let Some(bars) = out.child("errBars") {
        if let Some(at) = bars.place("errDir") {
            bars.remove(at);
        }
    }
    if let Some(labels) = out.child("dLbls") {
        turned(labels, None, make);
    }
    if let Some(at) = out.place("yVal") {
        out.remove(at);
    }
    renamed(&mut out, "xVal", "val");
    if let Some(names) = names {
        out.insert_ordered(Some(schema::SER), Owned::open(names));
    }
    out
}

/// `owner`'s child `from` named `to`, where it stands.
pub(super) fn renamed(owner: &mut Owned, from: &str, to: &str) {
    if let Some((at, mut old)) = owner.place(from).and_then(|at| owner.remove(at).map(|old| (at, old))) {
        let mut new = Owned::like(old.name(), to);
        new.take_elements(&mut old);
        owner.insert(at, new);
    }
}

/// Labels of a dot's value turned: a line plot's value is a scatter's x, which its labels
/// call the category name. A label that shows an x states its own format (`code`: the
/// values'), as the format it links to is the y's.
pub(super) fn turned(labels: &mut Owned, code: Option<&str>, make: &Make) {
    for at in labels.places("dLbl") {
        if let Some(own) = labels.at(at) {
            turned(own, code, make);
        }
    }
    let flag = |labels: &Owned, name: &str| labels.read_child(name).and_then(|e| attr(&e, "val").map(str::to_owned));
    let (value, name) = (flag(labels, "showVal"), flag(labels, "showCatName"));
    let order = Some(schema::DATA_LABELS);
    for (own, given) in [("showVal", &name), ("showCatName", &value)] {
        match given {
            Some(given) => labels
                .child_or_insert(own, order, || make.c(own))
                .set_attr("val", given),
            None => {
                if let Some(at) = labels.place(own) {
                    labels.remove(at);
                }
            }
        }
    }
    let shows = matches!(value.as_deref(), Some("1" | "true"));
    if let Some(code) = code.filter(|_| shows) {
        let format = labels.child_or_insert("numFmt", order, || make.c("numFmt"));
        if format.attr("sourceLinked") != Some("0") {
            format.set_attr("formatCode", code);
            format.set_attr("sourceLinked", "0");
        }
    }
}
