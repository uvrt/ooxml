//! Owns: what Word and PowerPoint both read off a chart part and its package before laying it
//! out: whether the chart states Office's chart style (`c14:style`), the text size its
//! `c:txPr` states, which title paragraphs state their own defaults, and whether the package
//! was written by Office 2007 (`docProps/app.xml`'s `AppVersion`).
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

/// Whether `package` was written by Office 2007: its extended properties' `AppVersion`,
/// found through the package's own relationship, is 12.
#[must_use]
pub fn office_2007(package: &Package) -> bool {
    super::written_by_office_2007(app_version(package).as_deref())
}

/// `AppVersion` from the package's extended properties (`read_app_version`).
fn app_version(package: &Package) -> Option<String> {
    let rels = package.relationships("").ok()?;
    let part = rels
        .iter()
        .find(|r| r.rel_type == EXTENDED_PROPERTIES)?
        .target_part
        .clone()?;
    let tree = package.tree(&part).ok()??;
    let node = child(tree.root(), "AppVersion")?;
    Some(view::text(node).trim().to_owned()).filter(|t| !t.is_empty())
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
}
