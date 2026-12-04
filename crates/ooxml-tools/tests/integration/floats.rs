//! A number in a tool's arguments arrives as the number written: JSON text read with
//! `float_roundtrip`, so the shortest text of a float (Python's `repr`, JavaScript's) reads
//! back as that float, never one unit in the last place off.

use serde_json::{json, Value};

/// Floats whose shortest text a parser without `float_roundtrip` reads one ULP off, and some
/// that any parser reads right.
const SHORTEST: [&str; 8] = [
    "0.09930555555555555",
    "0.1",
    "1.7976931348623157e308",
    "5e-324",
    "2.2250738585072014e-308",
    "0.30000000000000004",
    "123456.78901234567",
    "9007199254740993.0",
];

#[test]
fn a_number_in_the_arguments_reads_back_as_written() {
    for text in SHORTEST {
        let expected: f64 = text.parse().unwrap();
        let arguments: Value = serde_json::from_str(&format!(r#"{{"value": {text}}}"#)).unwrap();
        let read = arguments["value"].as_f64().unwrap();
        assert_eq!(read.to_bits(), expected.to_bits(), "{text} read as {read:?}");
        assert_eq!(
            serde_json::from_str::<Value>(&arguments.to_string()).unwrap(),
            arguments,
            "{text} written and read again"
        );
    }
    assert_eq!(json!(0.099_305_555_555_555_55).to_string(), "0.09930555555555555");
}
