//! Owns: the diffs set_text writes by -- Python's `difflib` opcodes and docx-agent's
//! [`coarse`] folding of them (`ooxml_base::difflib`, shared with the chart text edits; its
//! matching blocks bounded there for long unlike texts); and [`ratio`], how alike two texts
//! are. A tracked replacement's word folding is `ooxml_base::difflib::words::by_words` with
//! `Tokenizer::PyWords`, its one home; the guard below holds it to docx-agent's answers.
//!
//! Must not: be used to find what a change touched (the change set says that); this is the
//! edit's own rule for where new characters go.

pub(crate) use ooxml_base::difflib::{coarse, ratio, Tag};

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_base::difflib::words::{by_words as words, Tokenizer};
    use ooxml_base::difflib::Opcode;

    fn by_words(old: &[char], new: &[char]) -> Vec<Opcode> {
        words(old, new, Tokenizer::PyWords)
    }

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn ops(found: Vec<Opcode>) -> Vec<(bool, usize, usize, usize, usize)> {
        found
            .into_iter()
            .map(|o| (o.tag == Tag::Equal, o.i1, o.i2, o.j1, o.j2))
            .collect()
    }

    #[test]
    fn coarse_and_word_foldings() {
        // text.coarse_opcodes("Sample Document", "Changed Document more")
        assert_eq!(
            ops(coarse(&chars("Sample Document"), &chars("Changed Document more"))),
            vec![(false, 0, 6, 0, 7), (true, 6, 15, 7, 16), (false, 15, 15, 16, 21)]
        );
        // text.word_opcodes("Quarterly report", "Half-yearly report")
        assert_eq!(
            ops(by_words(&chars("Quarterly report"), &chars("Half-yearly report"))),
            vec![(false, 0, 9, 0, 11), (true, 9, 16, 11, 18)]
        );
    }

    /// One case of `data/difflib-cases.json`: old, new, docx-agent's `coarse_opcodes` and
    /// `word_opcodes` (equal?, i1, i2, j1, j2), as `data/difflib_cases.py` wrote them.
    type Case = (
        String,
        String,
        Vec<(bool, usize, usize, usize, usize)>,
        Vec<(bool, usize, usize, usize, usize)>,
    );

    #[test]
    fn as_python_difflib_on_random_texts() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("../../data/difflib-cases.json")).unwrap_or_default();
        assert!(cases.len() >= 200);
        for (old, new, want_coarse, want_words) in cases {
            let (a, b) = (chars(&old), chars(&new));
            assert_eq!(ops(coarse(&a, &b)), want_coarse, "coarse {old:?} {new:?}");
            assert_eq!(ops(by_words(&a, &b)), want_words, "by_words {old:?} {new:?}");
        }
    }

    /// The bench for long texts (lane D3): `PROBE_MAX=<chars> cargo test --release -p
    /// ooxml-word-edit --lib timing -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing probe"]
    fn timing_probe() {
        for n in [1000usize, 5000, 20000, 100_000] {
            let unlike_a: Vec<char> = "before text ".repeat(n / 12 + 1).chars().take(n).collect();
            let unlike_b: Vec<char> = "after text ".repeat(n / 11 + 1).chars().take(n).collect();
            let mut alike_b = unlike_a.clone();
            alike_b.splice(n / 2..n / 2, "XYZ".chars());
            // many distinct words, the second text in another order: a large vocabulary
            let words: Vec<String> = (0..n / 6).map(|k| format!("w{k} ")).collect();
            let words_a: Vec<char> = words.concat().chars().collect();
            let words_b: Vec<char> = words.iter().rev().cloned().collect::<String>().chars().collect();
            for (name, a, b) in [
                ("unlike", &unlike_a, &unlike_b),
                ("alike", &unlike_a, &alike_b),
                ("words", &words_a, &words_b),
            ] {
                let limit = std::env::var("PROBE_MAX")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(usize::MAX);
                if n > limit {
                    continue;
                }
                let t = std::time::Instant::now();
                let found = coarse(a, b).len();
                let chars = t.elapsed();
                let t = std::time::Instant::now();
                let by_word = by_words(a, b).len();
                eprintln!(
                    "PROBE {name} {n}: coarse {chars:?} ({found} opcodes), by_words {:?} ({by_word})",
                    t.elapsed()
                );
            }
        }
    }
}
