//! `ooxml_tools::pyre`'s refusals against Python's own (`tests/golden/python_errors.json`,
//! written by `data/python_errors.py` with the Python the agents run on): a pattern
//! `re.compile` refuses is refused at `re.error`'s position (`Unsupported::python_pos`),
//! and one it compiles is never said to be refused by Python. A larger run may be named
//! in `OOXML_PYTHON_ERRORS`.

use ooxml_tools::pyre::{translate, PyRegex};
use serde_json::Value;

/// The translation's reasons that are not Python's refusals (a meaning that would differ
/// here): where Python refuses such a pattern later on, the parse of the whole pattern
/// still says so.
const OTHERWISE: [&str; 5] = [
    "two-digit and octal escapes",
    "reads otherwise here",
    "is not read here",
    "can match nothing",
    "not one this engine reads",
];

#[test]
fn a_pattern_python_refuses_is_refused_where_python_says() {
    // a larger run (data/python_errors.py --out) may be named in OOXML_PYTHON_ERRORS
    let text = std::env::var("OOXML_PYTHON_ERRORS").map_or_else(
        |_| include_str!("../golden/python_errors.json").to_owned(),
        |path| std::fs::read_to_string(path).expect("the file named"),
    );
    let rows: Vec<Value> = serde_json::from_str(&text).expect("the golden is JSON");
    let (mut wrong, mut untold, mut later) = (Vec::new(), 0, 0);
    for row in &rows {
        let pattern = row["pattern"].as_str().expect("a pattern");
        let want = row["pos"].as_u64().map(|p| usize::try_from(p).expect("a position"));
        let have = PyRegex::new(pattern, false).err().and_then(|e| e.python_pos);
        if want.is_some() {
            if let Err(why) = translate(pattern) {
                later += usize::from(OTHERWISE.iter().any(|o| why.why.contains(o)));
            }
        }
        if have == want {
            continue;
        }
        if have.is_none() && pattern.contains("\\N") {
            untold += 1; // a character's name: not told here
            continue;
        }
        wrong.push(format!("{pattern:?}: Python {want:?}, here {have:?}"));
    }
    eprintln!(
        "{} patterns: {} wrong, {untold} not told (\\N), {later} refused by Python past what the translation stops at",
        rows.len(),
        wrong.len()
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
