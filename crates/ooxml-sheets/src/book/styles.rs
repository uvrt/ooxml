//! Owns: number formats as xlsx-agent 0.1 reads a cell's style ([`Styles`], [`NumberFormat`]):
//! `cellXfs` entry `s`'s `numFmtId`, the workbook's own `formatCode` for it, else ECMA-376
//! Part 1 §18.8.30's built-in table -- for all languages, or for the caller's language when
//! it is one of the five the standard lists -- and what kind of value the code shows, read by
//! `ooxml-numfmt` from the code's first section.
//!
//! Built-in ids whose kind differs between the languages that list them are `ambiguous`
//! without a language; ids the standard does not list, with no code in the file, are
//! `unknown`. Measured (Excel 16.106 Mac, Dutch UI, 2026-10-13, xlsx-agent 0.1's notes): ids
//! 27 to 36 and 50 to 58 show as id 14 or 21 under both the nl-BE and en-US regions.
//!
//! Must not: write a value through a format (no display text before the reads need it).

use crate::items::local;
use ooxml_base::pystr::py_int;
use ooxml_numfmt::Kind as CodeKind;
use ooxml_xml::Element;
use std::collections::HashMap;

/// What a number format shows a number as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatKind {
    /// `General`.
    General,
    /// A number.
    Number,
    /// A percentage (the stored fraction).
    Percent,
    /// A date.
    Date,
    /// A time.
    Time,
    /// A date and time.
    DateTime,
    /// Text (`@`).
    Text,
    /// A built-in id without a code anywhere: its numbers stay numbers.
    Unknown,
    /// A built-in id whose kind depends on the UI language, none given.
    Ambiguous,
}

impl FormatKind {
    /// The kind as 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            FormatKind::General => "general",
            FormatKind::Number => "number",
            FormatKind::Percent => "percent",
            FormatKind::Date => "date",
            FormatKind::Time => "time",
            FormatKind::DateTime => "datetime",
            FormatKind::Text => "text",
            FormatKind::Unknown => "unknown",
            FormatKind::Ambiguous => "ambiguous",
        }
    }

    /// A date, a time or both.
    #[must_use]
    pub fn is_date(self) -> bool {
        matches!(self, FormatKind::Date | FormatKind::Time | FormatKind::DateTime)
    }
}

/// A number format as a cell's style gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberFormat {
    /// The `numFmtId`.
    pub id: i64,
    /// The code: the file's, or the built-in one's; `None` when neither gives one.
    pub code: Option<String>,
    /// What it shows a number as.
    pub kind: FormatKind,
    /// Whether its time is elapsed time (`[h]:mm:ss`).
    pub elapsed: bool,
    /// Whether the code is implied by the id rather than written in the file.
    pub builtin: bool,
}

/// ECMA-376 Part 1, §18.8.30: the built-in number formats for all languages.
const BUILTIN: [(i64, &str); 28] = [
    (0, "General"),
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (11, "0.00E+00"),
    (12, "# ?/?"),
    (13, "# ??/??"),
    (14, "mm-dd-yy"),
    (15, "d-mmm-yy"),
    (16, "d-mmm"),
    (17, "mmm-yy"),
    (18, "h:mm AM/PM"),
    (19, "h:mm:ss AM/PM"),
    (20, "h:mm"),
    (21, "h:mm:ss"),
    (22, "m/d/yy h:mm"),
    (37, "#,##0 ;(#,##0)"),
    (38, "#,##0 ;[Red](#,##0)"),
    (39, "#,##0.00;(#,##0.00)"),
    (40, "#,##0.00;[Red](#,##0.00)"),
    (45, "mm:ss"),
    (46, "[h]:mm:ss"),
    (47, "mmss.0"),
    (48, "##0.0E+0"),
    (49, "@"),
];

const ZH_TW: [(i64, &str); 19] = [
    (27, "[$-404]e/m/d"),
    (28, "[$-404]e\"年\"m\"月\"d\"日\""),
    (29, "[$-404]e\"年\"m\"月\"d\"日\""),
    (30, "m/d/yy"),
    (31, "yyyy\"年\"m\"月\"d\"日\""),
    (32, "hh\"時\"mm\"分\""),
    (33, "hh\"時\"mm\"分\"ss\"秒\""),
    (34, "上午/下午hh\"時\"mm\"分\""),
    (35, "上午/下午hh\"時\"mm\"分\"ss\"秒\""),
    (36, "[$-404]e/m/d"),
    (50, "[$-404]e/m/d"),
    (51, "[$-404]e\"年\"m\"月\"d\"日\""),
    (52, "上午/下午hh\"時\"mm\"分\""),
    (53, "上午/下午hh\"時\"mm\"分\"ss\"秒\""),
    (54, "[$-404]e\"年\"m\"月\"d\"日\""),
    (55, "上午/下午hh\"時\"mm\"分\""),
    (56, "上午/下午hh\"時\"mm\"分\"ss\"秒\""),
    (57, "[$-404]e/m/d"),
    (58, "[$-404]e\"年\"m\"月\"d\"日\""),
];

const ZH_CN: [(i64, &str); 19] = [
    (27, "yyyy\"年\"m\"月\""),
    (28, "m\"月\"d\"日\""),
    (29, "m\"月\"d\"日\""),
    (30, "m-d-yy"),
    (31, "yyyy\"年\"m\"月\"d\"日\""),
    (32, "h\"时\"mm\"分\""),
    (33, "h\"时\"mm\"分\"ss\"秒\""),
    (34, "上午/下午h\"时\"mm\"分\""),
    (35, "上午/下午h\"时\"mm\"分\"ss\"秒\""),
    (36, "yyyy\"年\"m\"月\""),
    (50, "yyyy\"年\"m\"月\""),
    (51, "m\"月\"d\"日\""),
    (52, "yyyy\"年\"m\"月\""),
    (53, "m\"月\"d\"日\""),
    (54, "m\"月\"d\"日\""),
    (55, "上午/下午h\"时\"mm\"分\""),
    (56, "上午/下午h\"时\"mm\"分\"ss\"秒\""),
    (57, "yyyy\"年\"m\"月\""),
    (58, "m\"月\"d\"日\""),
];

const JA_JP: [(i64, &str); 19] = [
    (27, "[$-411]ge.m.d"),
    (28, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (29, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (30, "m/d/yy"),
    (31, "yyyy\"年\"m\"月\"d\"日\""),
    (32, "h\"時\"mm\"分\""),
    (33, "h\"時\"mm\"分\"ss\"秒\""),
    (34, "yyyy\"年\"m\"月\""),
    (35, "m\"月\"d\"日\""),
    (36, "[$-411]ge.m.d"),
    (50, "[$-411]ge.m.d"),
    (51, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (52, "yyyy\"年\"m\"月\""),
    (53, "m\"月\"d\"日\""),
    (54, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (55, "yyyy\"年\"m\"月\""),
    (56, "m\"月\"d\"日\""),
    (57, "[$-411]ge.m.d"),
    (58, "[$-411]ggge\"年\"m\"月\"d\"日\""),
];

const KO_KR: [(i64, &str); 19] = [
    (27, "yyyy\"年\" mm\"月\" dd\"日\""),
    (28, "mm-dd"),
    (29, "mm-dd"),
    (30, "mm-dd-yy"),
    (31, "yyyy\"년\" mm\"월\" dd\"일\""),
    (32, "h\"시\" mm\"분\""),
    (33, "h\"시\" mm\"분\" ss\"초\""),
    (34, "yyyy-mm-dd"),
    (35, "yyyy-mm-dd"),
    (36, "yyyy\"年\" mm\"月\" dd\"日\""),
    (50, "yyyy\"年\" mm\"月\" dd\"日\""),
    (51, "mm-dd"),
    (52, "yyyy-mm-dd"),
    (53, "yyyy-mm-dd"),
    (54, "mm-dd"),
    (55, "yyyy-mm-dd"),
    (56, "yyyy-mm-dd"),
    (57, "yyyy\"年\" mm\"月\" dd\"日\""),
    (58, "mm-dd"),
];

const TH_TH: [(i64, &str); 19] = [
    (59, "t0"),
    (60, "t0.00"),
    (61, "t#,##0"),
    (62, "t#,##0.00"),
    (67, "t0%"),
    (68, "t0.00%"),
    (69, "t# ?/?"),
    (70, "t# ??/??"),
    (71, "ว/ด/ปปปป"),
    (72, "ว-ดดด-ปป"),
    (73, "ว-ดดด"),
    (74, "ดดด-ปป"),
    (75, "ช:นน"),
    (76, "ช:นน:ทท"),
    (77, "ว/ด/ปปปป ช:นน"),
    (78, "นน:ทท"),
    (79, "[ช]:นน:ทท"),
    (80, "นน:ทท.0"),
    (81, "d/m/bb"),
];

/// The languages whose built-in formats §18.8.30 lists, with their tables, in 0.1's order.
const LANGUAGES: [(&str, &[(i64, &str)]); 5] = [
    ("zh-TW", &ZH_TW),
    ("zh-CN", &ZH_CN),
    ("ja-JP", &JA_JP),
    ("ko-KR", &KO_KR),
    ("th-TH", &TH_TH),
];

/// The table a locale's language reads the language-dependent built-in formats with: that
/// tag when the language is one of the five (any case, `_` read as `-`), else `None`.
#[must_use]
pub fn format_language(language: &str) -> Option<&'static str> {
    let wanted = ooxml_base::pystr::casefold(&language.replace('_', "-"));
    LANGUAGES
        .iter()
        .map(|(tag, _)| *tag)
        .find(|tag| ooxml_base::pystr::casefold(tag) == wanted)
}

/// `(kind, elapsed)` for a format code: its first section, as `ooxml-numfmt` reads it.
#[must_use]
pub fn classify_format(code: &str) -> (FormatKind, bool) {
    let Some(found) = ooxml_numfmt::classify(code, None) else {
        return (FormatKind::General, false);
    };
    let kind = match found.kind {
        CodeKind::General => FormatKind::General,
        CodeKind::Number => FormatKind::Number,
        CodeKind::Percent => FormatKind::Percent,
        CodeKind::Date => FormatKind::Date,
        CodeKind::Time => FormatKind::Time,
        CodeKind::DateTime => FormatKind::DateTime,
        CodeKind::Text => FormatKind::Text,
    };
    (kind, found.elapsed)
}

fn of_code(id: i64, code: &str, builtin: bool) -> NumberFormat {
    let (kind, elapsed) = classify_format(code);
    NumberFormat {
        id,
        code: Some(code.to_owned()),
        kind,
        elapsed,
        builtin,
    }
}

fn without_code(id: i64, kind: FormatKind, elapsed: bool) -> NumberFormat {
    NumberFormat {
        id,
        code: None,
        kind,
        elapsed,
        builtin: true,
    }
}

/// The built-in format `id` (§18.8.30), read in `language` (one of the five tags, or `None`).
#[must_use]
pub fn builtin_format(id: i64, language: Option<&str>) -> NumberFormat {
    if let Some((_, code)) = BUILTIN.iter().find(|(k, _)| *k == id) {
        return of_code(id, code, true);
    }
    let lookup = |table: &[(i64, &'static str)]| table.iter().find(|(k, _)| *k == id).map(|(_, c)| *c);
    if let Some(language) = language {
        let own = LANGUAGES
            .iter()
            .find(|(tag, _)| *tag == language)
            .and_then(|(_, table)| lookup(table));
        return match own {
            Some(code) => of_code(id, code, true),
            None => without_code(id, FormatKind::Unknown, false),
        };
    }
    let found: Vec<(&str, (FormatKind, bool))> = LANGUAGES
        .iter()
        .filter_map(|(_, table)| lookup(table))
        .map(|code| (code, classify_format(code)))
        .collect();
    let Some(&(first_code, (kind, elapsed))) = found.first() else {
        return without_code(id, FormatKind::Unknown, false);
    };
    if found.iter().any(|(_, (k, _))| *k != kind) {
        return without_code(id, FormatKind::Ambiguous, false);
    }
    // The code differs by language even where the kind does not; none is chosen then.
    let one_code = found.iter().all(|(code, _)| *code == first_code);
    NumberFormat {
        id,
        code: one_code.then(|| first_code.to_owned()),
        kind,
        elapsed,
        builtin: true,
    }
}

/// `styles.xml`'s number formats: each `cellXfs` entry's format id, and the workbook's own
/// codes.
#[derive(Debug, Default)]
pub struct Styles {
    language: Option<&'static str>,
    codes: HashMap<i64, String>,
    xf_ids: Vec<i64>,
}

impl Styles {
    /// The style part's root (`None`: no style part, every cell `General`), with the
    /// language the language-dependent built-in ids are read in.
    pub(crate) fn new(root: Option<&Element>, language: Option<&'static str>) -> Styles {
        let mut styles = Styles {
            language,
            ..Styles::default()
        };
        let Some(root) = root else {
            return styles;
        };
        for node in root.child_elements() {
            match local(node) {
                "numFmts" => {
                    for format in node.child_elements() {
                        let id = format.attribute(None, "numFmtId").and_then(py_int);
                        if let (Some(id), Some(code)) = (id, format.attribute(None, "formatCode")) {
                            styles.codes.insert(id, code.to_owned());
                        }
                    }
                }
                "cellXfs" => {
                    for xf in node.child_elements().filter(|xf| local(xf) == "xf") {
                        styles
                            .xf_ids
                            .push(xf.attribute(None, "numFmtId").and_then(py_int).unwrap_or(0));
                    }
                }
                _ => {}
            }
        }
        styles
    }

    /// The `numFmtId` of `cellXfs[style]`; 0 (General) past the end of the list.
    #[must_use]
    pub fn format_id(&self, style: i64) -> i64 {
        usize::try_from(style)
            .ok()
            .and_then(|at| self.xf_ids.get(at))
            .copied()
            .unwrap_or(0)
    }

    /// The number format of a cell whose `s` is `style`.
    #[must_use]
    pub fn format(&self, style: i64) -> NumberFormat {
        self.format_by_id(self.format_id(style))
    }

    /// The format with `numFmtId` `id`: the file's code when it gives one, else the built-in.
    #[must_use]
    pub fn format_by_id(&self, id: i64) -> NumberFormat {
        match self.codes.get(&id) {
            Some(code) => of_code(id, code, false),
            None => builtin_format(id, self.language),
        }
    }
}
