//! The application's limits on a package, held for every way one comes into a session: what
//! it expands to (`max_uncompressed_bytes`) and how many times a part does
//! (`max_compression_ratio`), below the defaults and above them. Made-up parts of zeros or of
//! a repeated byte, a few KB each as files.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::toy::{call, empty_session, package_with};
use ooxml_host::{HostSession, HostSettings, OpenRefused, Opening};
use ooxml_session::RefreshFrom;
use ooxml_tools_data::{DataSettings, RegisterOptions};
use serde_json::{json, Value};
use std::sync::Arc;

const MB: usize = 1 << 20;

/// A session with `limits` (ooxml-edit's `Limits`, by its field names) set.
fn session(limits: &Value) -> HostSession {
    session_of(HostSettings::default(), limits)
}

fn session_of(mut settings: HostSettings, limits: &Value) -> HostSession {
    assert!(settings.take_limits(limits.as_object().unwrap()).unwrap().is_empty());
    empty_session(settings)
}

/// A toy package that expands to a little over 2 MB, its one large part about 1,000 times
/// its size in the file.
fn repetitive() -> Arc<[u8]> {
    package_with(&[("ppt/notes.txt", &"a".repeat(2 * MB))])
}

/// The same size expanded, at about 3 times its size in the file.
fn plain() -> Arc<[u8]> {
    let mut state = 7_u32;
    let text: String = (0..2 * MB)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            char::from(b'a' + u8::try_from((state >> 16) % 8).unwrap())
        })
        .collect();
    package_with(&[("ppt/notes.txt", &text)])
}

/// `(the setting, a value the package is within, one it is past, the package)`: the first of
/// each setting below the default, the second above it.
fn cases() -> [(&'static str, u64, u64, Arc<[u8]>); 3] {
    let mb = MB as u64;
    [
        ("max_uncompressed_bytes", 3 * mb, mb, plain()),
        ("max_compression_ratio", 10, 2, plain()),
        ("max_compression_ratio", 5_000, 300, repetitive()),
    ]
}

fn broken(error: &OpenRefused) -> &'static str {
    match error {
        OpenRefused::Limit(error) => error.bound.unwrap().setting,
        other => panic!("{other}"),
    }
}

#[test]
fn a_document_is_opened_within_them_and_refused_past_them() {
    for (setting, within, past, file) in cases() {
        let open = |value: u64| {
            session(&json!({setting: value})).open_with(Arc::clone(&file), "deck.pptx", &Opening::default())
        };
        assert!(open(within).is_ok(), "{setting} {within}: {:?}", open(within));
        assert_eq!(broken(&open(past).unwrap_err()), setting, "{past}");
    }
    // the defaults: 500 MB, 200 times
    assert_eq!(
        broken(
            &session(&json!({}))
                .open_with(repetitive(), "deck.pptx", &Opening::default())
                .unwrap_err()
        ),
        "max_compression_ratio"
    );
}

#[test]
fn a_blob_and_the_document_opened_from_it_are_held_to_them() {
    for (setting, within, past, file) in cases() {
        let s = session(&json!({setting: within}));
        let blob = s.add_blob(Arc::clone(&file), "deck.pptx", None).unwrap();
        let reply = call(&s, "open_document", json!({"blob": blob}));
        assert_eq!(reply["ok"], true, "{setting}: {reply}");
        let refused = session(&json!({setting: past}))
            .add_blob(Arc::clone(&file), "deck.pptx", None)
            .unwrap_err();
        assert_eq!(refused.bound.unwrap().setting, setting);
    }
}

#[test]
fn another_editors_version_and_its_base_are_held_to_them() {
    for (setting, within, past, file) in cases() {
        let refresh = |value: u64, large_base: bool| {
            let s = session(&json!({setting: value}));
            let small = package_with(&[("ppt/notes.txt", "short")]);
            let id = s
                .open_with(Arc::clone(&small), "deck.pptx", &Opening::default())
                .unwrap();
            let (base, theirs) = if large_base {
                (Arc::clone(&file), small)
            } else {
                (small, Arc::clone(&file))
            };
            let from = RefreshFrom {
                token: None,
                data: Some(base),
            };
            s.refresh(&id.to_string(), &from, theirs, "Editor B")
                .map_err(|error| error.details().get("setting").cloned())
        };
        for large_base in [false, true] {
            assert_eq!(refresh(past, large_base).unwrap_err(), Some(json!(setting)), "{past}");
            // (the toy format takes no other editor's versions: its own refusal, not a limit's)
            assert_eq!(refresh(within, large_base).err().flatten(), None, "{within}");
        }
    }
}

#[test]
fn a_redlines_base_is_held_to_them() {
    for (setting, within, past, file) in cases() {
        let open = |value: u64| {
            let small = package_with(&[("ppt/notes.txt", "short")]);
            let how = Opening {
                redline_base: Some(&file),
                ..Opening::default()
            };
            session(&json!({setting: value})).open_with(small, "deck.pptx", &how)
        };
        assert_eq!(broken(&open(past).unwrap_err()), setting);
        // (the toy format keeps no redline: its own refusal)
        assert!(!matches!(open(within), Err(OpenRefused::Limit(_))));
    }
}

#[test]
fn a_zip_of_data_exports_is_held_to_those_the_application_sets() {
    let dir = std::env::temp_dir().join(format!("ooxml-host-limits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let export = format!(
        "id,note\n{}",
        "1,aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n".repeat(30_000)
    );
    let path = dir.join("export.zip");
    std::fs::write(&path, package_with(&[("rows.csv", &export)])).unwrap();
    let open = |limits: Value| {
        let settings = HostSettings {
            data: Some(DataSettings::new(dir.join("cache"))),
            ..HostSettings::default()
        };
        let s = session_of(settings, &limits);
        s.register_data("export.zip", &path, RegisterOptions::default())
            .unwrap();
        call(&s, "data_open", json!({"export": "export.zip"}))
    };
    for (setting, within, past) in [
        ("max_uncompressed_bytes", 3 * MB as u64, MB as u64),
        ("max_compression_ratio", 900, 100),
    ] {
        assert_eq!(open(json!({setting: within}))["ok"], true, "{setting} {within}");
        let reply = open(json!({setting: past}));
        assert_eq!(reply["error"]["code"], "limit", "{reply}");
        assert_eq!(
            reply["error"]["details"],
            json!({"limit": past, "setting": setting}),
            "{reply}"
        );
    }
    // set by nobody: the data tools' own (an export is streamed), 2 GiB and 1,000 times
    assert_eq!(open(json!({}))["ok"], true);
    std::fs::remove_dir_all(&dir).unwrap();
}
