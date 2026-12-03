use super::{kind_of, Kind, TextEntry};

#[test]
fn keys_are_read_as_docx_agent_reads_them() {
    assert_eq!(kind_of("t:04C2BB95"), Some(Kind::Table));
    assert_eq!(kind_of("header1/t:04C2BB95"), Some(Kind::Table));
    assert_eq!(kind_of("t:04C2BB95#1"), None);
    assert_eq!(kind_of("t@body/2"), None);
    assert_eq!(kind_of("d:1"), Some(Kind::Chart));
    assert_eq!(kind_of("d:3#1"), None);
    assert_eq!(kind_of("p:3B212964"), Some(Kind::Text));
    assert_eq!(kind_of("footnotes/p:3B212964"), Some(Kind::Text));
    assert_eq!(kind_of("p:80000000"), None);
}

#[test]
fn a_text_entry_is_read_and_written_back() {
    let text = r#"{"v":1,"paragraph":"Got 12","facts":[{"text":"12","p":0,"at":4}]}"#;
    let entry = TextEntry::read(text).expect("a text record");
    assert_eq!(ooxml_provenance::dumps(&entry.record()), text);
    assert!(TextEntry::read(r#"{"v":0,"paragraph":"x","facts":[]}"#).is_none());
    assert!(TextEntry::read(r#"{"v":1,"paragraph":"x","facts":[],"labels":3}"#).is_none());
}
