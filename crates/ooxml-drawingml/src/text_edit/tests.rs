//! Made-up texts over made-up texts, written with their format: `**bold**`, `^raised^`,
//! `__underlined__`, `~yellow~`, `°white°`, `@12:` what follows is 12 pt (14 where nothing says),
//! `|` a line break; before a paragraph `[- 6 L1]`: a bullet, 6 pt after it, level 1.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::text_format::{BulletFormat, ParagraphFormat, RunFormat};
use ooxml_xml::Limits;

/// A mark, and the attribute or the fill it is.
const MARKS: [(&str, &str, &str); 5] = [
    ("**", "b", "1"),
    ("^", "baseline", "30000"),
    ("__", "u", "sng"),
    ("~", "", "FFC000"),
    ("°", "", "FFFFFF"),
];
const DASH: &str = r#"marL="171450" indent="-171450""#;

type Runs = Vec<(String, [bool; MARKS.len()], u32)>;

/// `marked`'s paragraph properties and its runs: text, marks, size.
fn runs(marked: &str, mut size: u32) -> (Vec<&str>, Runs) {
    let (before, mut rest) = marked
        .strip_prefix('[')
        .and_then(|m| m.split_once("] "))
        .unwrap_or(("", marked));
    let (mut out, mut on) = (Runs::new(), [false; MARKS.len()]);
    while !rest.is_empty() {
        if let Some(k) = MARKS.iter().position(|(mark, ..)| rest.starts_with(mark)) {
            (on[k], rest) = (!on[k], &rest[MARKS[k].0.len()..]);
        } else if let Some((points, after)) = rest.strip_prefix('@').and_then(|r| r.split_once(':')) {
            (size, rest) = (points.parse().unwrap(), after);
        } else {
            let ends = MARKS
                .iter()
                .map(|m| m.0)
                .chain(["@", "|"])
                .filter_map(|mark| rest.find(mark));
            let end = ends.min().unwrap_or(rest.len()).max(usize::from(rest.starts_with('|')));
            out.push((rest[..end].to_owned(), on, size));
            rest = &rest[end..];
        }
    }
    (before.split_whitespace().collect(), out)
}

/// The body of the paragraphs `marked`.
fn body(marked: &[&str]) -> Element {
    let mut xml = format!(r#"<a:txBody xmlns:a="{A}"><a:bodyPr/>"#);
    for (before, runs) in marked.iter().map(|m| runs(m, 14)) {
        let level = before
            .iter()
            .find_map(|p| p.strip_prefix('L'))
            .map(|l| format!(r#" lvl="{l}""#));
        let bullet = before.contains(&"-");
        let after = before.iter().find_map(|p| p.parse::<u32>().ok());
        let after = after.map(|p| format!(r#"<a:spcAft><a:spcPts val="{p}00"/></a:spcAft>"#));
        xml += &format!(
            "<a:p><a:pPr{} {}>",
            level.unwrap_or_default(),
            if bullet { DASH } else { "" }
        );
        xml += &(after.unwrap_or_default() + if bullet { r#"<a:buChar char="–"/>"# } else { "" } + "</a:pPr>");
        for (text, on, size) in runs {
            let set = |fill: bool| {
                MARKS
                    .iter()
                    .zip(on)
                    .filter(move |(m, on)| *on && m.1.is_empty() == fill)
            };
            let marks: String = set(false)
                .map(|((_, name, v), _)| format!(r#" {name}="{v}""#))
                .collect();
            let fill = |v: &str| format!(r#"<a:solidFill><a:srgbClr val="{v}"/></a:solidFill>"#);
            let fill: String = set(true).map(|((.., v), _)| fill(v)).collect();
            let properties = format!(r#"<a:rPr sz="{size}00"{marks}>{fill}</a:rPr>"#);
            xml += &match text.as_str() {
                "|" => format!("<a:br>{properties}</a:br>"),
                text => format!("<a:r>{properties}<a:t>{text}</a:t></a:r>"),
            };
        }
        xml += "</a:p>";
    }
    let tree = ooxml_xml::parse((xml + "</a:txBody>").as_bytes(), &Limits::default()).unwrap();
    Element::clone(tree.root())
}

/// How each paragraph of `body` looks: its properties, and its characters with their looks.
type Shown = Vec<(Option<Arc<Element>>, Vec<(char, Look)>)>;

fn shown(body: &Element) -> Shown {
    let paragraph = |p: &Arc<Element>| {
        let own = a_child(p, "pPr").filter(|p| !p.attributes().is_empty() || !p.children().is_empty());
        let line = Inline::read(p);
        let looks = line.looks();
        let look = |of: &usize| looks.all[*of].clone();
        (
            own.cloned(),
            line.chars.iter().copied().zip(looks.of.iter().map(look)).collect(),
        )
    };
    body.child_elements().filter(|e| is_a(e, "p")).map(paragraph).collect()
}

/// The paragraphs of `text`, ` / ` between them.
fn lines(text: &str) -> Vec<&str> {
    text.split(" / ").collect()
}

/// `new` written over `old` is `want`: what is told.
fn over(old: &str, new: &str, want: &str) -> Vec<Told> {
    let new = new.replace(" / ", "\n").replace('|', "\u{b}");
    let made = rewrite_body(&body(&lines(old)), &NewText::Plain(&new));
    assert_eq!(
        shown(&made.body),
        shown(&body(&lines(want))),
        "{new:?} over {old}: not {want}"
    );
    made.told
}

/// `old => new => what is written`, a case a line.
const TEXTS: &str = "\
**Open points:** two keys => Open points today: Two locks => **Open points today:** Two locks
**Gate A:** opens at nine => Gate B: closes at five => **Gate B:** closes at five
**Mon:** 9–17 · **Sat:** 10–14 => Tue: 8–16 · Sun: closed => **Tue:** 8–16 · **Sun:** closed
Sales grew by **12%** => Sales grew by 12% in May => Sales grew by **12%** in May
**Storage** – two rooms => Garden house – one room => **Garden house** – one room
**Ann Lee** (shop) => Bob Moss (van) => **Bob Moss** (van)
**Open points**: two keys => Open points today: two keys => **Open points today**: two keys
**Points:** two keys => All points: two keys => **All points:** two keys
Contact: **Ann Lee** => Contact: Ann Lee and Bob => Contact: **Ann Lee and Bob**
Contact: **Ann Lee** => Phone: 012 34 56 => Phone: **012 34 56**
**Ann Lee** opens the shop => Ann Lee has keys => **Ann Lee** has keys
The **blue** door is the shop => The dark green door is the shop => The **dark green** door is the shop
Open from **9:00** to **17:00** => Open from 10:00 to 18:30 => Open from **10:00** to **18:30**
Send an **e-mail** to Ann => Send an sms to Ann => Send an **sms** to Ann
**Storage**|Two rooms, one key => Garage|One room|No key => **Garage**|One room|No key
**开放问题：**两把钥匙 => 下一步：订购灯 => **下一步：**订购灯
CO^2^ per van => NO2 per van => NO^2^ per van
Revenue^1)^ => Net revenue1) => Net revenue^1)^
**All of it** => Nothing else: here => **Nothing else: here**
**Mon:** nine to five / **Tue:** ten to two => Thu: eight to four / Fri: closed / Sun: ask => **Thu:** eight to four / **Fri:** closed / **Sun:** ask
Heading / @4: @14: / Body => Heading two / Body two => Heading two / Body two
[6] One / [6] Two / Three => One / Two / Four / Five => [6] One / [6] Two / [6] Four / Five
@12:one|two => one|three|four => @12:one|three|four";

#[test]
fn a_format_ends_where_it_did() {
    for case in TEXTS.lines() {
        let [old, new, want] = case.split(" => ").collect::<Vec<_>>()[..] else {
            panic!("{case}")
        };
        assert_eq!(over(old, new, want), Vec::new(), "{old}");
    }
}

/// `old => new => what is written => the words told of`; a label is no whole sentence.
const GUESSES: &str = "\
**Open points:** two keys => Everything is ready => Everything is ready => Open points:
**Monday** 9–17 => Tuesday 8–16 => **Tuesday** 8–16 => Monday => Tuesday
**Q1** Order the lamps => Q2 Hang the lamps => **Q2** Hang the lamps => Q1 => Q2
The **blue** door is the shop => Please ring twice for the lamps => Please ring twice for the lamps => blue
CO^2^ of **Ann Lee** in May => Vans at the gate => Vans at the gate => Ann Lee
**Note:** a key => Bring the key Ann gave you last week: it is the only one => Bring the key Ann gave you last week: it is the only one => Note:";

#[test]
fn a_guess_is_told() {
    for case in GUESSES.lines() {
        let case: Vec<&str> = case.split(" => ").collect();
        let told = Told::Guessed(vec!["bold"], case[3].into(), case.get(4).map(|now| (*now).to_owned()));
        assert_eq!(over(case[0], case[1], case[2]), [told], "{case:?}");
    }
}

fn written(body: &Element) -> String {
    let tree = ooxml_xml::Tree::from_root(Arc::new(body.clone()));
    String::from_utf8(tree.write()).unwrap()
}

#[test]
fn a_line_without_text_keeps_its_format() {
    let end = r#"<a:endParaRPr sz="1400""#;
    let blank = written(&replace_body_text(&body(&["One"]), "Two\n\nThree"));
    assert_eq!(blank.matches(end).count(), 1, "{blank}");
    let emptied = replace_body_text(&body(&["**One**"]), "");
    assert!(written(&emptied).contains(&format!(r#"{end} b="1"/>"#)));
    assert_eq!(shown(&replace_body_text(&emptied, "Two")), shown(&body(&["**Two**"])));
    // a break with no size of its own, over text that has one
    let low = written(&body(&["@12:one|two"])).replace(r#"<a:br><a:rPr sz="1200"/>"#, "<a:br><a:rPr/>");
    let low = ooxml_xml::parse(low.as_bytes(), &Limits::default()).unwrap();
    let made = replace_body_text(low.root(), "one\u{b}three");
    assert_eq!(shown(&made), shown(&body(&["@12:one|three"])));
}

/// The 0.1 cases: against ooxml-edit's `replace_body_text` on the same body (worked out with it,
/// 2026-11-21); all text replaced it wrote in the first words' bold.
#[test]
fn text_is_written_with_its_formatting_kept() {
    const FIRST: &str = r#"<a:p><a:pPr/><a:r><a:rPr b="1"/><a:t>Sales </a:t></a:r><a:r><a:rPr i="1"/><a:t>by region</a:t></a:r><a:br><a:rPr/></a:br><a:fld id="{1}" type="x"><a:rPr/><a:t>2024</a:t></a:fld><a:endParaRPr lang="en-GB"/></a:p>"#;
    const SECOND: &str = "<a:p><a:r><a:t>Second</a:t></a:r></a:p>";
    let whole = |inner: &str| format!(r#"<a:txBody xmlns:a="{A}"><a:bodyPr/><a:lstStyle/>{inner}</a:txBody>"#);
    let old = ooxml_xml::parse(whole(&format!("{FIRST}{SECOND}")).as_bytes(), &Limits::default()).unwrap();
    let third = SECOND.replace("Second", "Third");
    let end = r#"<a:endParaRPr lang="en-GB"/></a:p>"#;
    for (new, want) in [
        ("Sales by region\u{b}2024\nSecond", format!("{FIRST}{SECOND}")),
        ("Revenue by region\u{b}2024", FIRST.replace("Sales ", "Revenue ")),
        (
            "Sales by country\u{b}2024\nSecond\nThird",
            FIRST.replace("region", "country") + SECOND + &third,
        ),
        ("New", format!("<a:p><a:pPr/><a:r><a:rPr/><a:t>New</a:t></a:r>{end}")),
        ("", format!("<a:p><a:pPr/>{end}")),
    ] {
        let made = written(&replace_body_text(old.root(), new));
        assert!(made.ends_with(&whole(&want)), "{new}: {made}");
    }
}

/// The paragraphs of a spec that states the marks and sizes (`@0:`: none) of `marked`, and what
/// stands before each paragraph.
fn spec(marked: &[&str]) -> Vec<SpecParagraph> {
    let run = |on: [bool; MARKS.len()], size: u32| RunFormat {
        bold: on[0].then_some(true),
        underline: on[2].then_some(true),
        size: (size > 0).then_some(f64::from(size)),
        ..RunFormat::default()
    };
    let paragraph = |(before, runs): (Vec<&str>, Runs)| SpecParagraph {
        pieces: runs
            .into_iter()
            .map(|(text, on, size)| (text.replace('|', "\u{b}"), run(on, size)))
            .collect(),
        format: ParagraphFormat {
            level: before.iter().find_map(|p| p.strip_prefix('L')?.parse().ok()),
            space_after: before.iter().find_map(|p| p.parse().ok()),
            bullet: before.contains(&"-").then_some(BulletFormat::Char { hanging: None }),
            ..ParagraphFormat::default()
        },
    };
    marked.iter().map(|m| paragraph(runs(m, 0))).collect()
}

/// `old => the spec => what is written`: a run or paragraph without a mark states nothing.
const SPECS: &str = "\
**Gate A:** opens at nine, **closes at six** in winter. => **Gate B:** closes at five. => **Gate B:** closes at five.
[6] Alpha / Beta / Gamma => Delta / Epsilon / Zeta => Delta / Epsilon / Zeta
[6] **Storage** / [- 3] Two rooms / [- 3] One key / [-] No lift => **Garage** / One room / No key / A lift => [6] **Garage** / [- 3] One room / [- 3] No key / [- 3] A lift
[-] One / [-] Two / [-] Three => **Heading** / [-] Four / [-] Five => **Heading** / [-] Four / [-] Five
~**Open points:**~° two keys° => **Next steps:** order the lamps => **°Next steps:** order the lamps°
@40:**12**@14: lamps => @40:**15**@0: new vans => @40:**15**@14: new vans
**All of it is bold** => **Only this** and not this => **Only this** and not this
**All of it is bold** => A new heading => **A new heading**
Heading / @4: @14: / Body => Heading two / Body two => Heading two / Body two
@12:one => @9:uno|dos@5:|@0:tres => @9:uno|dos@5:|@12:tres
Revenue^1)^ of the shop => Revenue@6:1)@0: of Ann => Revenue@6:^1)^@14: of Ann";

#[test]
fn silence_is_the_place_s_but_for_what_all_of_the_old_text_has() {
    for case in SPECS.lines() {
        let [old, new, want] = case.split(" => ").collect::<Vec<_>>()[..] else {
            panic!("{case}")
        };
        let made = rewrite_body(&body(&lines(old)), &NewText::Spec(&spec(&lines(new))));
        assert_eq!(shown(&made.body), shown(&body(&lines(want))), "{case}");
        let bullets = want.contains("Garage").then(|| Told::Bulleted(vec![1, 2, 3]));
        assert_eq!(
            (made.told, made.bullets),
            (Vec::from_iter(bullets), Vec::new()),
            "{case}"
        );
    }
    let mut empty = spec(&["@6:x"]);
    empty[0].pieces[0].0.clear();
    let made = written(&rewrite_body(&body(&["Old"]), &NewText::Spec(&empty)).body);
    assert!(made.contains(r#"<a:endParaRPr sz="600"/>"#), "{made}");
}

/// Numbers from a fixed seed.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }

    /// `1` to `most` words.
    fn words(&mut self, most: usize) -> String {
        const WORDS: &str = "lamp lamps key door gate shop two three nine open opens closes at the a of to in and \
                             van vans red blue order 12 14 2026 Q1/Q2 e-mail 0–3 Ann Lee it is we they";
        let all: Vec<&str> = WORDS.split_whitespace().collect();
        let count = 1 + self.below(most);
        (0..count)
            .map(|_| all[self.below(all.len())])
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Words with one to four stretches of them marked or not.
    fn marked(&mut self) -> String {
        let mut out = String::new();
        for k in 0..1 + self.below(4) {
            let mark = ["**", "", "__", ""][(k + self.below(2)) % 4];
            let end = [":", "", " –", ",", "."][self.below(5)];
            out += &format!("{mark}{}{end}{mark} ", self.words(4));
        }
        out.trim_end().to_owned()
    }
}

/// The characters of `body`'s one paragraph with their looks.
fn line(body: &Element) -> Vec<(char, Look)> {
    shown(body).remove(0).1
}

#[test]
fn over_random_texts_no_word_is_cut_and_one_format_stays_whole() {
    let mut dice = Dice(84);
    for _ in 0..1500 {
        let marked = dice.marked();
        let old = body(&[&marked]);
        let was = line(&old);
        let text: String = was.iter().map(|(c, _)| *c).collect();
        assert_eq!(replace_body_text(&old, &text), old);
        let new = [dice.words(9), format!("{} {text}", dice.words(3))][dice.below(2)].clone();
        let made = line(&replace_body_text(&old, &new));
        let cut = |pair: &[(char, Look)]| pair.iter().all(|(c, _)| c.is_alphanumeric()) && pair[0].1 != pair[1].1;
        assert!(!made.windows(2).any(cut), "{new:?} over {marked}");
        let one = |all: &[(char, Look)]| all.iter().all(|(c, look)| *c == ' ' || *look == was[0].1);
        assert!(!one(&was) || one(&made), "{new:?} over {marked}");
    }
}

#[test]
fn only_what_matched_is_replaced() {
    let mut dice = Dice(42);
    for _ in 0..1500 {
        let marked = dice.marked();
        let old = body(&[&marked]);
        let was = line(&old);
        let chars: Vec<char> = was.iter().map(|(c, _)| *c).collect();
        let start = dice.below(chars.len());
        let find = &chars[start..(start + 1 + dice.below(6)).min(chars.len())];
        let with = [String::new(), dice.words(2), "s".to_owned()][dice.below(3)].clone();
        let (mut edits, mut want, mut at) = (Vec::new(), Vec::new(), 0);
        while at < chars.len() {
            if chars[at..].starts_with(find) {
                want.extend(with.chars().map(|c| (c, was[at].1.clone())));
                let (from, with) = (at, with.clone());
                at += find.len();
                edits.push(Replacement { at: from..at, with });
            } else {
                want.push(was[at].clone());
                at += 1;
            }
        }
        let text: String = want.iter().map(|(c, _)| *c).collect();
        let made = rewrite_body(&old, &NewText::Replaced(&text, &edits)).body;
        assert_eq!(line(&made), want, "{find:?}: {with:?} in {marked}");
        // a run no match touched is the one it was
        let [before, after] = [&old, &made].map(|body| Inline::read(body.child_elements().last().unwrap()));
        let touched = |item: &Item<'_>| {
            edits
                .iter()
                .any(|e| e.at.start < item.at.end && item.at.start < e.at.end)
        };
        for item in before.items.iter().filter(|item| !touched(item)) {
            assert!(
                after.items.iter().any(|new| new.element == item.element),
                "{find:?} in {marked}"
            );
        }
    }
}

#[test]
fn a_text_sent_back_with_all_it_has_stated_is_as_it_was() {
    let mut dice = Dice(7);
    for _ in 0..500 {
        // (a spec has no word for the raised figure)
        let mut one = || {
            let before = ["", "[-] ", "[6] ", "[- 6] ", "[L1] ", "[- 6 L1] "][dice.below(6)];
            let (size, figure) = (12 + dice.below(2), ["", "^1)^"][dice.below(2)]);
            format!("{before}@{size}:{}{figure}", dice.marked())
        };
        let all: Vec<String> = (0..5).map(|_| one()).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).take(1 + dice.below(5)).collect();
        let old = body(&all);
        let made = rewrite_body(&old, &NewText::Spec(&spec(&all)));
        assert_eq!(shown(&made.body), shown(&old), "{all:?}");
        assert_eq!((made.told, made.bullets), (Vec::new(), Vec::new()), "{all:?}");
    }
}

/// `body` as it is read, given back as a spec: each line break apart, in its run's format.
fn sent(body: &Element) -> Vec<SpecParagraph> {
    let pieces = |piece: StatedPiece| -> Vec<(String, RunFormat)> {
        let bare = RunFormat {
            hyperlink: None,
            symbol: None,
            ..piece.format.clone()
        };
        let mut out = Vec::new();
        for (n, text) in piece.text.split(LINE_BREAK).enumerate() {
            out.extend((n > 0).then(|| (LINE_BREAK.to_string(), bare.clone())));
            out.extend((!text.is_empty()).then(|| (text.to_owned(), piece.format.clone())));
        }
        out
    };
    let paragraph = |read: Stated| SpecParagraph {
        pieces: read.pieces.into_iter().flat_map(pieces).collect(),
        format: read.format,
    };
    stated(body).into_iter().map(paragraph).collect()
}

/// The read is what the writing needs: every mark here, a break, raised figures, colours.
#[test]
fn a_text_read_and_sent_back_is_as_it_was() {
    let mut dice = Dice(2026);
    for _ in 0..1000 {
        let mut one = || {
            let before = ["", "[-] ", "[6] ", "[- 6] ", "[L1] ", "[- 6 L1] "][dice.below(6)];
            let mut text = format!("{before}@{}:", 12 + dice.below(2));
            for _ in 0..1 + dice.below(4) {
                let mark = ["", "**", "__", "~", "°", "^"][dice.below(6)];
                let end = ["", ":", "|", " –"][dice.below(4)];
                text += &format!("{mark}{}{mark}{end}", dice.words(3));
                text += ["", " ", "@9:", "@16:"][dice.below(4)];
            }
            text + "a"
        };
        let all: Vec<String> = (0..4).map(|_| one()).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).take(1 + dice.below(4)).collect();
        let old = body(&all);
        let made = rewrite_body(&old, &NewText::Spec(&sent(&old)));
        assert_eq!(shown(&made.body), shown(&old), "{all:?}");
        assert_eq!((made.told, made.bullets), (Vec::new(), Vec::new()), "{all:?}");
    }
}

/// `<a:p>`s `inner` as a body.
fn parsed(inner: &str) -> Element {
    let r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let xml = format!(r#"<a:txBody xmlns:a="{A}" xmlns:r="{r}"><a:bodyPr/>{inner}</a:txBody>"#);
    let tree = ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap();
    Element::clone(tree.root())
}

#[test]
fn what_a_spec_has_no_word_for_is_named() {
    let run = |properties: &str, text: &str| format!("<a:r><a:rPr{properties}</a:rPr><a:t>{text}</a:t></a:r>");
    let square = r#" sz="1000"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill><a:sym typeface="Wingdings" charset="2"/>"#;
    let read = stated(&parsed(&format!(
        r#"<a:p><a:pPr algn="dist"><a:lnSpc><a:spcPts val="1200"/></a:lnSpc><a:spcAft><a:spcPct val="0"/></a:spcAft><a:buAutoNum type="alphaLcPeriod"/></a:pPr>{}{}{}{}{}{}</a:p>"#,
        run(r#" b="0" cap="all">"#, "Depot"),
        run(r#" baseline="30000" lang="en-GB">"#, "2"),
        run(square, "Lamp \u{f06e}\u{f06e}"),
        run(square, "\u{f06e}\u{f0fc}"),
        r#"<a:fld id="{1}" type="slidenum"><a:rPr lang="nl-NL"/><a:t>3</a:t></a:fld>"#,
        r#"<a:r><a:rPr sz="50000"><a:gradFill/></a:rPr><a:t>Shop</a:t></a:r>"#,
    )));
    let [line] = &read[..] else { panic!("{read:?}") };
    assert_eq!(
        line.kept,
        [
            "another alignment",
            "line spacing in points",
            "numbers of the kind alphaLcPeriod"
        ]
    );
    assert_eq!((line.format.space_after, line.format.line_spacing), (Some(0.0), None));
    let told: Vec<(&str, String)> = line.pieces.iter().map(|p| (&*p.text, p.kept.join(", "))).collect();
    let want = [
        ("Depot", "in capitals"),
        ("2", "raised"),
        ("Lamp ", ""),
        ("\u{f06e}\u{f06e}\u{f06e}", ""),
        ("\u{f0fc}", ""),
        ("3", "a field"),
        ("Shop", "500 pt, a gradient for its colour"),
    ];
    assert_eq!(told, want.map(|(text, kept)| (text, kept.to_owned())));
    assert_eq!(line.pieces[0].format.bold, Some(false));
    let symbols: Vec<bool> = line.pieces.iter().map(|p| p.format.symbol.is_some()).collect();
    assert_eq!(symbols, [false, false, false, true, true, false, false]);
    let colour = line.pieces[3].format.colour.as_ref().unwrap();
    assert_eq!(
        (colour.value(), colour.modifiers()),
        ("tx1", &[("lumMod", Some(75_000))][..])
    );
}

/// A link to a slide, which a spec cannot state, stays on words that all stay, also beside a stated
/// address; not on new ones.
#[test]
fn a_link_within_the_deck_stays_on_its_words() {
    let old = parsed(
        r#"<a:p><a:r><a:rPr/><a:t>See </a:t></a:r><a:r><a:rPr><a:hlinkClick r:id="rId4" action="ppaction://hlinksldjump"/></a:rPr><a:t>the depots</a:t></a:r><a:r><a:rPr/><a:t> or </a:t></a:r><a:r><a:rPr><a:hlinkClick r:id="rId5"/></a:rPr><a:t>the site</a:t></a:r></a:p>"#,
    );
    let mut spec = sent(&old);
    let made = rewrite_body(&old, &NewText::Spec(&spec));
    assert_eq!((shown(&made.body), made.told), (shown(&old), Vec::new()));
    let depots = spec[0].pieces.iter_mut().find(|(text, _)| text == "the depots");
    depots.unwrap().0 = "the shops".to_owned();
    let made = written(&rewrite_body(&old, &NewText::Spec(&spec)).body);
    assert!(!made.contains("rId4") && made.contains("rId5"), "{made}");
}
