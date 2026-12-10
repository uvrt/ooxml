#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::*;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main""#;
const P_NS: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn parse(xml: &str) -> Tree {
    ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap()
}

fn body(text: &str) -> String {
    format!("<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p188:txBody>")
}

fn reply(id: &str, author: &str, created: &str, text: &str) -> String {
    format!(
        r#"<p188:reply id="{id}" authorId="{author}" created="{created}">{}</p188:reply>"#,
        body(text)
    )
}

/// A thread `id` by `author` at `created` saying `text`, with `replies` (none: no list), resolved
/// where `done`.
fn thread(id: &str, author: &str, created: &str, text: &str, replies: &[String], done: bool) -> String {
    let status = if done { r#" status="resolved""# } else { "" };
    let list = if replies.is_empty() {
        String::new()
    } else {
        format!("<p188:replyLst>{}</p188:replyLst>", replies.concat())
    };
    format!(
        r#"<p188:cm id="{id}" authorId="{author}"{status} created="{created}">{list}{}</p188:cm>"#,
        body(text)
    )
}

fn threads(cms: &[String]) -> Tree {
    parse(&format!("<p188:cmLst {NS}>{}</p188:cmLst>", cms.concat()))
}

/// Each thread's id, then its replies' ids.
fn ids(tree: &Tree) -> Vec<Vec<String>> {
    units(Kind::Threads, Some(tree.root()))
        .iter()
        .map(|(id, cm)| {
            std::iter::once(id.clone())
                .chain(replies(cm).into_iter().map(|(r, _)| r))
                .collect()
        })
        .collect()
}

fn texts(tree: &Tree) -> String {
    tree.root().text_content()
}

fn changed(kind: Kind, before: &Tree, after: &Tree) -> Changes {
    changes(kind, Some(before.root()), Some(after.root()))
}

#[test]
fn threads_both_added_are_both_kept_in_created_order_theirs_first_at_one_moment() {
    let base = threads(&[thread("{B}", "a", "2026-01-01T00:00:00Z", "base", &[], false)]);
    let ours = threads(&[
        thread("{B}", "a", "2026-01-01T00:00:00Z", "base", &[], false),
        thread("{O1}", "a", "2026-01-02T00:00:00Z", "ours early", &[], false),
        thread("{O2}", "a", "2026-01-03T00:00:00Z", "ours at their moment", &[], false),
    ]);
    let theirs = threads(&[
        thread("{B}", "a", "2026-01-01T00:00:00Z", "base", &[], false),
        thread("{T}", "b", "2026-01-03T00:00:00Z", "theirs", &[], false),
    ]);
    let made = merged(Kind::Threads, Some(&base), Some(&ours), Some(&theirs), &Renames::new()).unwrap();
    let order: Vec<String> = ids(&made).into_iter().map(|t| t[0].clone()).collect();
    assert_eq!(order, ["{B}", "{O1}", "{T}", "{O2}"]);
    assert!(!changed(Kind::Threads, &base, &ours).meets(&changed(Kind::Threads, &base, &theirs)));
}

#[test]
fn one_thread_replied_on_both_sides_keeps_both_replies_in_time_order_theirs_first_at_one_moment() {
    let at = |d: u32| format!("2026-01-0{d}T00:00:00Z");
    let base = threads(&[thread(
        "{T}",
        "a",
        &at(1),
        "q",
        &[reply("{R0}", "a", &at(2), "r0")],
        false,
    )]);
    let ours = threads(&[thread(
        "{T}",
        "a",
        &at(1),
        "q",
        &[
            reply("{R0}", "a", &at(2), "r0"),
            reply("{O1}", "a", &at(3), "ours"),
            reply("{O2}", "a", &at(5), "ours, at their moment"),
        ],
        false,
    )]);
    // theirs also resolved the thread
    let theirs = threads(&[thread(
        "{T}",
        "a",
        &at(1),
        "q",
        &[reply("{R0}", "a", &at(2), "r0"), reply("{T1}", "b", &at(5), "theirs")],
        true,
    )]);
    let made = merged(Kind::Threads, Some(&base), Some(&ours), Some(&theirs), &Renames::new()).unwrap();
    assert_eq!(ids(&made), [["{T}", "{R0}", "{O1}", "{T1}", "{O2}"]]);
    assert!(texts(&made).contains("theirs") && texts(&made).contains("ours"));
    assert_eq!(
        attr(units(Kind::Threads, Some(made.root()))[0].1.as_ref(), "status"),
        Some("resolved")
    );
    assert!(!changed(Kind::Threads, &base, &ours).meets(&changed(Kind::Threads, &base, &theirs)));
}

#[test]
fn a_comment_both_changed_or_a_thread_removed_against_a_reply_meets() {
    let at = "2026-01-01T00:00:00Z";
    let base = threads(&[
        thread("{T}", "a", at, "q", &[reply("{R}", "a", at, "r")], false),
        thread("{U}", "a", at, "u", &[], false),
    ]);
    let edited = |reply_text: &str, u_text: &str| {
        threads(&[
            thread("{T}", "a", at, "q", &[reply("{R}", "a", at, reply_text)], false),
            thread("{U}", "a", at, u_text, &[], false),
        ])
    };
    let ours = changed(Kind::Threads, &base, &edited("ours", "u"));
    assert!(ours.meets(&changed(Kind::Threads, &base, &edited("theirs", "u"))));
    assert!(!ours.meets(&changed(Kind::Threads, &base, &edited("r", "their u"))));
    // theirs removed the thread whose reply ours changed, and the other way round
    let removed = changed(
        Kind::Threads,
        &base,
        &threads(&[thread("{U}", "a", at, "u", &[], false)]),
    );
    assert!(ours.meets(&removed) && removed.meets(&ours));
    // a reply added on one side to a thread the other removed
    let replied = threads(&[
        thread(
            "{T}",
            "a",
            at,
            "q",
            &[reply("{R}", "a", at, "r"), reply("{N}", "a", at, "n")],
            false,
        ),
        thread("{U}", "a", at, "u", &[], false),
    ]);
    assert!(changed(Kind::Threads, &base, &replied).meets(&removed));
    // the merge keeps theirs: the thread gone
    let made = merged(
        Kind::Threads,
        Some(&base),
        Some(&replied),
        Some(&threads(&[thread("{U}", "a", at, "u", &[], false)])),
        &Renames::new(),
    )
    .unwrap();
    assert_eq!(ids(&made), [["{U}"]]);
    // authors never meet
    let authors = parse(&format!(
        r#"<p188:authorLst {NS}><p188:author id="x" name="X"/></p188:authorLst>"#
    ));
    let none = parse(&format!("<p188:authorLst {NS}/>"));
    assert!(changes(Kind::Authors, Some(none.root()), Some(authors.root())).is_empty());
}

#[test]
fn an_author_of_ours_theirs_holds_by_name_takes_their_id_in_our_threads_and_replies() {
    let author = |id: &str, name: &str| {
        format!(r#"<p188:author id="{id}" name="{name}" initials="X" userId="{name}" providerId="None"/>"#)
    };
    let list = |authors: &[String]| parse(&format!("<p188:authorLst {NS}>{}</p188:authorLst>", authors.concat()));
    let here = list(&[author("{A}", "Ann"), author("{OURS}", "Dana"), author("{OWN}", "Lee")]);
    let theirs = list(&[author("{A}", "Ann"), author("{THEIRS}", "Dana"), author("{SAM}", "Sam")]);
    let (made, renames) = authors_merged(Kind::Authors, &here, Some(&theirs));
    let names: Vec<(String, String)> = units(Kind::Authors, Some(made.root()))
        .iter()
        .map(|(id, e)| (id.clone(), attr(e, "name").unwrap().to_owned()))
        .collect();
    assert_eq!(
        names,
        [("{A}", "Ann"), ("{THEIRS}", "Dana"), ("{SAM}", "Sam"), ("{OWN}", "Lee")]
            .map(|(i, n)| (i.to_owned(), n.to_owned()))
    );
    assert_eq!(renames, Renames::from([("{OURS}".to_owned(), "{THEIRS}".to_owned())]));
    let at = "2026-01-01T00:00:00Z";
    let ours = threads(&[thread(
        "{O}",
        "{OURS}",
        at,
        "q",
        &[reply("{R}", "{OURS}", at, "r")],
        false,
    )]);
    let made = merged(Kind::Threads, None, Some(&ours), Some(&threads(&[])), &renames).unwrap();
    let xml = String::from_utf8(made.write()).unwrap();
    assert!(
        !xml.contains("{OURS}") && xml.matches(r#"authorId="{THEIRS}""#).count() == 2,
        "{xml}"
    );
}

#[test]
fn a_legacy_author_of_ours_under_an_id_theirs_gives_another_takes_a_new_one() {
    let list = |authors: &str| parse(&format!("<p:cmAuthorLst {P_NS}>{authors}</p:cmAuthorLst>"));
    let here = list(
        r#"<p:cmAuthor id="1" name="Ann" initials="A" lastIdx="1" clrIdx="0"/><p:cmAuthor id="2" name="Dana" initials="D" lastIdx="1" clrIdx="1"/>"#,
    );
    let theirs = list(
        r#"<p:cmAuthor id="1" name="Ann" initials="A" lastIdx="1" clrIdx="0"/><p:cmAuthor id="2" name="Sam" initials="S" lastIdx="1" clrIdx="1"/>"#,
    );
    let (made, renames) = authors_merged(Kind::LegacyAuthors, &here, Some(&theirs));
    assert_eq!(renames, Renames::from([("2".to_owned(), "3".to_owned())]));
    let names: Vec<(String, String)> = units(Kind::LegacyAuthors, Some(made.root()))
        .iter()
        .map(|(id, e)| (id.clone(), attr(e, "name").unwrap().to_owned()))
        .collect();
    assert_eq!(
        names,
        [("1", "Ann"), ("2", "Sam"), ("3", "Dana")].map(|(i, n)| (i.to_owned(), n.to_owned()))
    );
    let comments = |cms: &str| parse(&format!("<p:cmLst {P_NS}>{cms}</p:cmLst>"));
    let ours = comments(
        r#"<p:cm authorId="2" dt="2026-06-01T12:30:00.000" idx="1"><p:pos x="10" y="10"/><p:text>ours</p:text></p:cm>"#,
    );
    let made = merged(Kind::Legacy, None, Some(&ours), Some(&comments("")), &renames).unwrap();
    assert_eq!(units(Kind::Legacy, Some(made.root()))[0].0, "3.1");
}
