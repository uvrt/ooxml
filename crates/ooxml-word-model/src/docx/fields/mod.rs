//! Owns: a part's fields as docx-agent scans them (`edit/fields.py`, `scan`): complex
//! fields (`w:fldChar` begin, separate, end, with the `w:instrText` before the separator)
//! and simple ones (`w:fldSimple`), nested ones after their outer, in document order, those
//! inside a deletion left out; and a field's keyword.
//!
//! The one field grammar both readers read a part's fields by ([`field_mark`]): which
//! element is a complex field's `begin`, `separate` or `end`, its instruction text, or a
//! simple field, in exactly its namespace (`Ns::W`); and a field's keyword ([`keyword`]).
//! The layout's threading of fields through a part (open, computed, cached) is
//! [`layout`]'s.
//!
//! Must not: compute a field's value or change a field.

pub mod layout;

use crate::view::View;
use crate::w;
use crate::xmlread::Ns;
use ooxml_xml::{Element, Node};

/// What an element is to a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldMark<'a> {
    /// A complex field's start (`w:fldChar w:fldCharType="begin"`).
    Begin,
    /// Its separator: its result follows.
    Separate,
    /// Its end.
    End,
    /// A `w:fldChar` of no type these name.
    Other,
    /// A piece of a complex field's instruction (`w:instrText`).
    Instruction(&'a Element),
    /// A simple field (`w:fldSimple`), its instruction.
    Simple(&'a str),
}

/// What `element` is to a field: `None` for an element that is none of its marks.
#[must_use]
pub fn field_mark(element: &Element) -> Option<FieldMark<'_>> {
    if let Some(mark) = w::FldChar::of(element) {
        return Some(match mark.kind() {
            Some("begin") => FieldMark::Begin,
            Some("separate") => FieldMark::Separate,
            Some("end") => FieldMark::End,
            _ => FieldMark::Other,
        });
    }
    if Ns::W.named(element, "instrText") {
        return Some(FieldMark::Instruction(element));
    }
    w::FldSimple::of(element).map(|f| FieldMark::Simple(f.instruction().unwrap_or("")))
}

/// A `w:instrText`'s text (the text before its first child element, as ElementTree's
/// `.text` holds it).
#[must_use]
pub fn instruction_text(element: &Element) -> String {
    crate::xmlread::text(element)
}

/// A field instruction's keyword: its first word, upper case (`PAGE` of ` page \* roman`;
/// `""` for none).
#[must_use]
pub fn keyword(instruction: &str) -> String {
    instruction
        .split_whitespace()
        .next()
        .map(str::to_uppercase)
        .unwrap_or_default()
}

/// A field found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Its instruction (`" PAGE "`).
    pub instruction: String,
    /// Whether it is a `w:fldSimple`.
    pub simple: bool,
}

impl Field {
    /// Its kind: the instruction's first word, upper case (`PAGE`, `REF`); `""` for none.
    #[must_use]
    pub fn keyword(&self) -> String {
        keyword(&self.instruction)
    }
}

/// Every field of a part whose root is `root`, in document order.
#[must_use]
pub fn scan(root: &Element) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    // The open complex fields: their place in `out` and whether they reached a separator.
    let mut stack: Vec<(usize, bool)> = Vec::new();
    visit(root, false, &mut |node, deleted| {
        if deleted {
            return;
        }
        match field_mark(node) {
            Some(FieldMark::Simple(instruction)) => out.push(Field {
                instruction: instruction.to_owned(),
                simple: true,
            }),
            Some(FieldMark::Instruction(element)) => {
                if let Some((at, false)) = stack.last() {
                    if let Some(field) = out.get_mut(*at) {
                        field.instruction.push_str(&instruction_text(element));
                    }
                }
            }
            Some(FieldMark::Begin) => {
                stack.push((out.len(), false));
                out.push(Field {
                    instruction: String::new(),
                    simple: false,
                });
            }
            Some(FieldMark::Separate) => {
                if let Some(top) = stack.last_mut() {
                    top.1 = true;
                }
            }
            Some(FieldMark::End) => {
                stack.pop();
            }
            Some(FieldMark::Other) | None => {}
        }
    });
    out
}

/// Call `f` on every element below `element` in document order, with whether it is inside
/// a `w:del` or `w:moveFrom`.
fn visit(element: &Element, deleted: bool, f: &mut impl FnMut(&Element, bool)) {
    for node in element.children().iter() {
        let Node::Element(child) = node else { continue };
        f(child, deleted);
        let inside = deleted || View::Final.shows(child) == Some(false);
        visit(child, inside, f);
    }
}

#[cfg(test)]
mod tests {
    //! The field grammar reads a field's marks in WordprocessingML, transitional or strict,
    //! and nothing of another namespace.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

    use super::{field_mark, instruction_text, scan, FieldMark};
    use ooxml_base::XmlLimits;

    fn run(namespace: &str) -> std::sync::Arc<ooxml_xml::Element> {
        let xml = format!(
            r#"<w:p xmlns:w="{namespace}" xmlns:x="urn:other"><w:r><w:fldChar w:fldCharType="begin"/><w:instrText> PAGE </w:instrText><x:instrText>no</x:instrText><w:fldChar w:fldCharType="separate"/><w:t>1</w:t><w:fldChar w:fldCharType="end"/></w:r><w:fldSimple w:instr=" NUMPAGES "/><x:fldSimple x:instr="no"/></w:p>"#
        );
        let tree = ooxml_xml::parse(xml.as_bytes(), &XmlLimits::default()).unwrap();
        std::sync::Arc::clone(tree.root())
    }

    #[test]
    fn a_field_s_marks_are_read_alike_in_either_namespace_and_none_of_another() {
        for namespace in [
            "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            "http://purl.oclc.org/ooxml/wordprocessingml/main",
        ] {
            let paragraph = run(namespace);
            let r = paragraph.child_elements().next().unwrap();
            let marks: Vec<_> = r
                .child_elements()
                .map(|e| match field_mark(e) {
                    Some(FieldMark::Instruction(i)) => format!("instr {}", instruction_text(i)),
                    other => format!("{other:?}"),
                })
                .collect();
            assert_eq!(
                marks,
                [
                    "Some(Begin)",
                    "instr  PAGE ",
                    "None",
                    "Some(Separate)",
                    "None",
                    "Some(End)"
                ],
                "{namespace}"
            );
            let found: Vec<(String, bool)> = scan(&paragraph).into_iter().map(|f| (f.keyword(), f.simple)).collect();
            assert_eq!(
                found,
                [("PAGE".to_owned(), false), ("NUMPAGES".to_owned(), true)],
                "{namespace}"
            );
        }
    }
}
