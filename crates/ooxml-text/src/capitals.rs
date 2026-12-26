//! Owns: the capital PowerPoint draws for a letter of a run shown in capitals (DrawingML's
//! `cap`), one for one, and which letters small capitals make smaller
//! (`powerpoint/observations/text-caps.json`, decision text-caps-2026-12-26).
//!
//! A letter whose capital is more than one letter (`ß`, `ﬁ`, `ŉ`) stays as typed: PowerPoint
//! keeps `ß` and loses letters of the others. So do Georgian letters, whose capitals
//! PowerPoint draws as empty boxes.
//!
//! Must not: know where `cap` is stated, or a small capital's size. Word's `w:caps` has its own
//! rule (`crate::pieces`).

use crate::script::takes_no_space;

/// The languages with capitals of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CapitalRules {
    /// Every other language, and none.
    #[default]
    Plain,
    /// Turkish and Azeri: `i` is `İ`.
    Turkic,
    /// Greek: capitals have no accent.
    Greek,
}

impl CapitalRules {
    /// The rules of a run in `lang` (`tr-TR`).
    #[must_use]
    pub fn of_language(lang: Option<&str>) -> Self {
        let primary = lang.and_then(|l| l.split(['-', '_']).next()).unwrap_or("");
        match primary.to_ascii_lowercase().as_str() {
            "tr" | "az" => Self::Turkic,
            "el" => Self::Greek,
            _ => Self::Plain,
        }
    }
}

/// The capital of `ch`, one character for one.
#[must_use]
pub fn capital(ch: char, rules: CapitalRules) -> char {
    match (rules, ch) {
        (_, '\u{10D0}'..='\u{10FF}') => return ch,
        (CapitalRules::Turkic, 'i') => return 'İ',
        (CapitalRules::Greek, 'ά') => return 'Α',
        (CapitalRules::Greek, 'έ') => return 'Ε',
        (CapitalRules::Greek, 'ή') => return 'Η',
        (CapitalRules::Greek, 'ί') => return 'Ι',
        (CapitalRules::Greek, 'ό') => return 'Ο',
        (CapitalRules::Greek, 'ύ') => return 'Υ',
        (CapitalRules::Greek, 'ώ') => return 'Ω',
        _ if takes_no_space(ch) => return ch,
        _ => {}
    }
    let mut capitals = ch.to_uppercase();
    match (capitals.next(), capitals.next()) {
        (Some(one), None) => one,
        _ => ch,
    }
}

/// Whether small capitals set `ch` smaller: a lower-case letter, `ª` and `º` too, but not a
/// small Roman numeral, a circled letter or a Georgian one.
#[must_use]
pub fn is_small(ch: char) -> bool {
    ch.is_lowercase()
        && !takes_no_space(ch)
        && !matches!(ch, '\u{10D0}'..='\u{10FF}' | '\u{2170}'..='\u{217F}' | '\u{24D0}'..='\u{24E9}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capitals(text: &str, lang: Option<&str>) -> String {
        let rules = CapitalRules::of_language(lang);
        text.chars().map(|ch| capital(ch, rules)).collect()
    }

    /// The letters of `letters-*` in text-caps.json; those PowerPoint loses stay as typed.
    #[test]
    fn capitals_are_powerpoints() {
        for (typed, lang, drawn) in [
            ("straße", Some("de-DE"), "STRAßE"),
            ("aǆbaǅbaĳb", None, "AǄBAǄBAĲB"),
            ("οδός άέήίω", None, "ΟΔΌΣ ΆΈΉΊΩ"),
            ("οδός άέήίω", Some("el-GR"), "ΟΔΟΣ ΑΕΗΙΩ"),
            ("ΐΰϊ", None, "ΐΰΪ"),
            ("iı İI", Some("tr-TR"), "İI İI"),
            ("iı İI", None, "II İI"),
            ("iı", Some("az-Latn-AZ"), "İI"),
            ("àéîõüÿñçøåæðþ", None, "ÀÉÎÕÜŸÑÇØÅÆÐÞ"),
            ("5µm aſb 1ª 2º aⅳb aⓐb", None, "5ΜM ASB 1ª 2º AⅣB AⒶB"),
            ("привёт aａｂ 日本ab語", None, "ПРИВЁТ AＡＢ 日本AB語"),
            ("ქარ aﬁb aŉb աևբ", None, "ქარ AﬁB AŉB ԱևԲ"),
            ("e\u{301}a\u{308}o", None, "E\u{301}A\u{308}O"),
        ] {
            assert_eq!(capitals(typed, lang), drawn, "{typed} {lang:?}");
        }
    }

    #[test]
    fn small_capitals_are_the_lower_case_letters() {
        let small = |text: &str| text.chars().filter(|&ch| is_small(ch)).collect::<String>();
        assert_eq!(small("McDonald 1ª, aⅳ-ⓐß ქ日e\u{301}ς"), "conaldªaßeς");
    }

    /// Every character of Unicode in every language: the text drawn is as long as the text typed,
    /// and capitals stay capitals.
    #[test]
    fn a_letter_is_one_letter() {
        let every: String = ('\0'..=char::MAX).collect();
        for lang in [None, Some("tr"), Some("el-GR"), Some("en-US")] {
            let drawn = capitals(&every, lang);
            assert_eq!(drawn.chars().count(), every.chars().count());
            assert_eq!(capitals(&drawn, lang), drawn);
        }
    }
}
