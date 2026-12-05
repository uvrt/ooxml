//! Owns: where a new chart's parts go and how they are declared, whichever document holds
//! the chart (ooxml-edit's `add_chart`, `_charts_folder`): the chart part beside its holder's
//! top folder (`word/charts/chart{n}.xml`, `ppt/charts/chart{n}.xml`) and its embedded
//! workbook in the `embeddings` folder beside that (`Microsoft_Excel_Worksheet{n}.xlsx`), each
//! the lowest number no part has ([`new_part_names`]); the content types and relationship
//! types they are declared and related with.
//!
//! Must not: write a part (each format's edit does, in its own step).

use ooxml_opc::Package;

/// A holder's relationship to its chart.
pub const CHART_RELATIONSHIP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
/// A chart's relationship to its embedded workbook.
pub const WORKBOOK_RELATIONSHIP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/package";
/// A chart part's content type.
pub const CHART_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
/// An embedded workbook's.
pub const WORKBOOK_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// The names of a new chart part and its workbook, for the chart the part `holder` shows (a
/// Word story, a slide), each the lowest number free in `package`.
#[must_use]
pub fn new_part_names(package: &Package, holder: &str) -> (String, String) {
    let folder = charts_folder(holder);
    let chart = unused(package, &format!("{folder}/chart{{n}}.xml"));
    let above = folder.rsplit_once('/').map_or("", |(top, _)| top);
    let embeddings = if above.is_empty() {
        "embeddings".to_owned()
    } else {
        format!("{above}/embeddings")
    };
    let book = unused(package, &format!("{embeddings}/Microsoft_Excel_Worksheet{{n}}.xlsx"));
    (chart, book)
}

/// Where a holder keeps its charts (`_charts_folder`): `charts` in its top folder.
fn charts_folder(part: &str) -> String {
    let part = part.trim_matches('/');
    match part.split_once('/') {
        Some((top, _)) => format!("{top}/charts"),
        None => "charts".to_owned(),
    }
}

/// `template` with `{n}` the lowest number from 1 no part has (`unused_part_name`).
fn unused(package: &Package, template: &str) -> String {
    (1u32..)
        .map(|n| template.replace("{n}", &n.to_string()))
        .find(|name| !package.has_part(name))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::charts_folder;

    #[test]
    fn charts_kept_beside_the_holder() {
        assert_eq!(charts_folder("word/document.xml"), "word/charts");
        assert_eq!(charts_folder("/word/header1.xml"), "word/charts");
        assert_eq!(charts_folder("ppt/slides/slide3.xml"), "ppt/charts");
        assert_eq!(charts_folder("document.xml"), "charts");
    }
}
