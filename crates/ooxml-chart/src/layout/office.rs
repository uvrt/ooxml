//! Owns: what Word and PowerPoint both read off a chart part and its package before laying it
//! out: whether the chart states Office's chart style (`c14:style`), its number, the text size its
//! `c:txPr` states, which title paragraphs state their own defaults, and whether the package
//! was written by Office 2007 or older (`docProps/app.xml`'s `Application` and `AppVersion`).
//!
//! Must not: resolve colours or faces, or lay anything out.

use crate::model::Chart;
use ooxml_opc::Package;
use ooxml_xml::view::{self, child, children, elements, local};
use ooxml_xml::Element;

/// `c14:style`'s namespace.
const C14: &str = "http://schemas.microsoft.com/office/drawing/2007/8/2/chart";
/// The package relationship naming `docProps/app.xml`.
const EXTENDED_PROPERTIES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";

/// Whether the chart part `root` states Office's chart style (`c14:style`, anywhere under it).
#[must_use]
pub fn has_chart_style(root: &Element) -> bool {
    fn any(e: &Element) -> bool {
        (local(e) == "style" && e.name().namespace() == Some(C14)) || elements(e).any(any)
    }
    any(root)
}

/// The number of the chart part `root`'s style, 1 to 48: `c14:style` less 100, which PowerPoint
/// takes before `c:style` (chart-line-widths-2026-12-30), else `c:style`; `None` for neither.
#[must_use]
pub fn style_number(root: &Element) -> Option<i64> {
    fn stated(e: &Element, namespace: Option<&str>) -> Option<i64> {
        if local(e) == "style" && e.name().namespace() == namespace {
            return view::attr(e, "val")?.trim().parse().ok();
        }
        elements(e).find_map(|inner| stated(inner, namespace))
    }
    // stated under the root, both of them as the choices of one mc:AlternateContent
    let find = |namespace| {
        let mut places = elements(root).filter(|e| matches!(local(e), "style" | "AlternateContent"));
        places.find_map(|e| stated(e, namespace))
    };
    let known = |number: &i64| (1..=48).contains(number);
    find(Some(C14))
        .map(|number| number - 100)
        .filter(known)
        .or_else(|| find(root.name().namespace()).filter(known))
}

/// `c:txPr`'s first `a:defRPr` size, where a paragraph states one (not 0).
#[must_use]
pub fn stated_text_size(chart: &Chart) -> Option<f64> {
    let body = chart.text_properties.as_ref()?;
    body.paragraphs
        .iter()
        .find_map(|p| p.properties.as_ref().and_then(|p| p.default_run.as_ref()))
        .and_then(|d| d.size.filter(|s| *s != 0.0))
}

/// Per paragraph of the `c:title` that is `owner` or under it, whether it states an
/// `a:defRPr` at all.
#[must_use]
pub fn title_defaults(owner: Option<&Element>) -> Vec<bool> {
    let title = owner.and_then(|o| {
        if local(o) == "title" {
            Some(o)
        } else {
            child(o, "title")
        }
    });
    let rich = title.and_then(|t| child(t, "tx")).and_then(|t| child(t, "rich"));
    rich.map(|r| {
        children(r, "p")
            .map(|p| child(p, "pPr").and_then(|p| child(p, "defRPr")).is_some())
            .collect()
    })
    .unwrap_or_default()
}

/// Whether `package` was written by Office 2007 or older, by its extended properties, found
/// through the package's own relationship.
#[must_use]
pub fn office_2007(package: &Package) -> bool {
    let (application, version) = written_by(package).unwrap_or_default();
    super::written_by_office_2007(application.as_deref(), version.as_deref())
}

/// `Application` and `AppVersion` from the package's extended properties.
fn written_by(package: &Package) -> Option<(Option<String>, Option<String>)> {
    let rels = package.relationships("").ok()?;
    let part = rels
        .iter()
        .find(|r| r.rel_type == EXTENDED_PROPERTIES)?
        .target_part
        .clone()?;
    let tree = package.tree(&part).ok()??;
    let said = |name: &str| child(tree.root(), name).map(|node| view::text(node).trim().to_owned());
    Some((said("Application"), said("AppVersion")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(xml: &str) -> ooxml_xml::Tree {
        ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e:?}"))
    }

    #[test]
    fn a_chart_style_is_c14_style_and_a_title_paragraph_states_its_defaults() {
        let styled = root(
            r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"><mc:AlternateContent><mc:Choice Requires="c14"><c14:style val="102"/></mc:Choice><mc:Fallback><c:style val="2"/></mc:Fallback></mc:AlternateContent><c:chart><c:title><c:tx><c:rich><a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:pPr><a:defRPr/></a:pPr></a:p><a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/></c:rich></c:tx></c:title></c:chart></c:chartSpace>"#,
        );
        assert!(has_chart_style(styled.root()));
        let chart = child(styled.root(), "chart");
        assert_eq!(title_defaults(chart), vec![true, false]);
        let plain = root(
            r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:style val="2"/></c:chartSpace>"#,
        );
        assert!(!has_chart_style(plain.root()));
        assert!(title_defaults(Some(plain.root())).is_empty());
    }

    #[test]
    fn a_style_s_number_is_c14_s_less_100_before_c_s() {
        let number = |inner: &str| {
            let xml = format!(
                r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart">{inner}<c:chart/></c:chartSpace>"#
            );
            style_number(root(&xml).root())
        };
        let both = |new: &str, old: &str| {
            number(&format!(
                r#"<mc:AlternateContent><mc:Choice Requires="c14"><c14:style val="{new}"/></mc:Choice><mc:Fallback><c:style val="{old}"/></mc:Fallback></mc:AlternateContent>"#
            ))
        };
        assert_eq!(number(""), None);
        assert_eq!(number(r#"<c:style val="26"/>"#), Some(26));
        assert_eq!(both("110", "10"), Some(10));
        assert_eq!(both("126", "2"), Some(26));
        // out of the gallery: the other, or none
        assert_eq!(both("7", "34"), Some(34));
        assert_eq!(number(r#"<c:style val="49"/>"#), None);
    }

    #[test]
    fn who_wrote_a_package_is_read_from_its_own_properties() {
        const PROPERTIES: &str = "docProps/app.xml";
        let data: &[u8] = include_bytes!("../../../ooxml-oracle/fixtures/generated/charts/charts.docx");
        let package = Package::open(data.into(), &ooxml_base::Limits::default()).unwrap_or_else(|e| panic!("{e:?}"));
        let says = |properties: &str| {
            let xml = format!(
                r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties">{properties}</Properties>"#
            );
            office_2007(&package.with_bytes(PROPERTIES, xml.as_bytes().into()))
        };
        let word = "<Application>Microsoft Office Word</Application>";
        assert!(!office_2007(&package), "Word 16 wrote it");
        assert!(says(&format!("{word}<AppVersion>12.0000</AppVersion>")));
        assert!(!says(&format!("{word}<AppVersion>14.0000</AppVersion>")));
        // nothing said, a program that is not Office's, or no such part: as a later Office's
        assert!(!says(word));
        assert!(!says(
            "<Application>Impress</Application><AppVersion>12.0000</AppVersion>"
        ));
        let without = package.without(PROPERTIES).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!office_2007(&without));
    }
}
