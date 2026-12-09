//! Owns: a new workbook's package, as xlsx-agent 0.1's `new_document` makes one -- from
//! nothing ([`blank`]: the parts Excel writes for a new blank workbook, `data/blank`, with the
//! title, author and date asked) or from a template ([`from_template`]: a template's content
//! saved as a workbook, as Excel makes a workbook from a template; any other workbook as it
//! is).
//!
//! Must not: open the workbook in a session (the host does), or word a refusal (the tool
//! does).

use crate::{SheetsError, Workbook};
use ooxml_opc::write::with_retyped;
use ooxml_opc::{Limits, OpcError};
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

/// `(name, its data file's text)` for each part name.
macro_rules! blank_parts {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!("../../data/blank/", $name)))),*]
    };
}

/// The parts of a new workbook before its core properties, then those after them (`data/blank`,
/// written by its `generate.py` from the frozen 0.1 reference), in the order 0.1's
/// `blank.build` zips them.
const BEFORE_CORE: [(&str, &str); 3] = blank_parts!("[Content_Types].xml", "_rels/.rels", "docProps/app.xml");
const AFTER_CORE: [(&str, &str); 5] = blank_parts!(
    "xl/_rels/workbook.xml.rels",
    "xl/styles.xml",
    "xl/theme/theme1.xml",
    "xl/workbook.xml",
    "xl/worksheets/sheet1.xml",
);
const CORE_PART: &str = "docProps/core.xml";
/// The core properties' root, with the namespaces 0.1 declares.
const CORE_OPEN: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    "\n",
    r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" "#,
    r#"xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" "#,
    r#"xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#,
);
/// MS-DOS date of 1 January 1980 (zipfile's `date_time=(1980, 1, 1, 0, 0, 0)`).
const DOS_1980: u16 = (1 << 5) | 1;
/// Unix as the creating system (`create_system = 3`).
const UNIX: u8 = 3;
/// The main part's content type of the workbook a template makes, by the template's kind.
const MADE_FROM: [(&str, &str); 2] = [
    (
        "xltx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    ),
    ("xltm", "application/vnd.ms-excel.sheet.macroEnabled.main+xml"),
];

/// A new workbook of one sheet, `Sheet1`, as Excel for Windows writes a new blank one (0.1's
/// `blank.build`): `title` and `author` (creator and last modifier) where given, made and
/// modified `created` (W3CDTF to the second, `2026-01-05T09:00:00Z`).
///
/// # Errors
/// The package's, writing it.
pub fn blank(title: Option<&str>, author: Option<&str>, created: &str) -> Result<Vec<u8>, SheetsError> {
    let core = core_xml(title, author, created);
    let parts = BEFORE_CORE
        .iter()
        .map(|(name, text)| (*name, text.as_bytes()))
        .chain([(CORE_PART, core.as_bytes())])
        .chain(AFTER_CORE.iter().map(|(name, text)| (*name, text.as_bytes())));
    let mut w = Writer::new();
    for (name, data) in parts {
        // as `build` zips them: deflated, dated 1980-01-01, made on Unix
        let entry = NewEntry {
            name: name.to_owned(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: DOS_1980,
            external_attr: 0,
            create_system: UNIX,
        };
        w.add(&entry, data).map_err(OpcError::from)?;
    }
    Ok(w.finish(b"").map_err(OpcError::from)?)
}

/// 0.1's `core_xml`: the title, the creator and last modifier where given, the dates.
fn core_xml(title: Option<&str>, author: Option<&str>, created: &str) -> String {
    let mut out = String::from(CORE_OPEN);
    if let Some(title) = title {
        out.push_str(&format!("<dc:title>{}</dc:title>", escape(title)));
    }
    if let Some(author) = author {
        let author = escape(author);
        out.push_str(&format!(
            "<dc:creator>{author}</dc:creator><cp:lastModifiedBy>{author}</cp:lastModifiedBy>"
        ));
    }
    let created = escape(created);
    out.push_str(&format!(
        r#"<dcterms:created xsi:type="dcterms:W3CDTF">{created}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{created}</dcterms:modified></cp:coreProperties>"#
    ));
    out
}

/// Python's `xml.sax.saxutils.escape`: `&`, `<` and `>`.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A new workbook from `template`'s bytes, as 0.1's `new_document` makes one: a template
/// (`.xltx`, `.xltm`) saved as the workbook it makes (`.xlsx`, `.xlsm`: the main part's
/// content type changed, every other part as it is); any other workbook as it is. Its
/// properties are the template's.
///
/// # Errors
/// [`SheetsError::Refused`] (with 0.1's code) or a part's error for bytes that are no
/// workbook within `limits`; the package's, writing it.
pub fn from_template(template: Arc<[u8]>, limits: &Limits) -> Result<Vec<u8>, SheetsError> {
    let book = Workbook::open_checked(Arc::clone(&template), limits)?;
    let main = book.part();
    let made = book.kind().and_then(|kind| MADE_FROM.iter().find(|(k, _)| *k == kind));
    let Some((_, content_type)) = made else {
        return Ok(template.to_vec());
    };
    Ok(with_retyped(book.package(), main, content_type)?.save()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0.1's `core_xml` of a title and an author with characters to escape (frozen reference).
    const CORE_0_1: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\n",
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#,
        r#"<dc:title>Q"1 &gt; plan</dc:title><dc:creator>Ann &amp; &lt;Bo&gt;</dc:creator><cp:lastModifiedBy>Ann &amp; &lt;Bo&gt;</cp:lastModifiedBy>"#,
        r#"<dcterms:created xsi:type="dcterms:W3CDTF">2026-01-05T09:00:00Z</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">2026-01-05T09:00:00Z</dcterms:modified></cp:coreProperties>"#,
    );

    #[test]
    fn core_properties_are_written_as_0_1_writes_them() {
        assert_eq!(
            core_xml(Some("Q\"1 > plan"), Some("Ann & <Bo>"), "2026-01-05T09:00:00Z"),
            CORE_0_1
        );
        let bare = core_xml(None, None, "2026-01-05T09:00:00Z");
        assert!(bare.contains("<dcterms:created") && !bare.contains("dc:title") && !bare.contains("dc:creator"));
    }
}
