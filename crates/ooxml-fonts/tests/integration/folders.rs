//! An application's own font folder measured as pptx-agent 0.1.27 measured it (pptx2svg
//! 0.3.10's `user_layout_metrics`): the tables and advances below are 0.1's, recorded by
//! `arch-review-2026-11/ph4-cs/cs1c/ref_folder_tables.py` over the same files laid out the
//! same way (the bundle's faces in `app/` and `app/sub/`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::faces::{Disk, FILES};
use ooxml_base::Style;
use ooxml_fonts::{has_own_table, with_subfolders, FolderTables};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A face's expected measures: key, units per em, default width, upright and bold advances.
type Expected = (&'static str, u32, u32, [u32; 5], Option<[u32; 4]>);

/// A fresh folder of the bundle's `top` files, with `nested` in a folder under it.
fn app_folder(name: &str, top: &[&str], nested: &[&str]) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("ooxml-fonts-{name}-{}", std::process::id()))
        .join("app");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sub")).expect("a temporary folder");
    for (folder, files) in [(root.clone(), top), (root.join("sub"), nested)] {
        for file in files {
            std::fs::copy(Path::new(FILES).join(file), folder.join(file)).expect("a bundled face copied");
        }
    }
    root
}

#[test]
fn an_application_folder_is_measured_as_0_1_measured_it() {
    let root = app_folder(
        "measured",
        &[
            "Lato-Regular.ttf",
            "Lato-Bold.ttf",
            "Cousine-Regular.ttf",
            "Raleway[wght].ttf",
            "Arimo[wght].ttf",
        ],
        &["Carlito-Regular.ttf", "Carlito-Bold.ttf", "Tinos-Italic.ttf"],
    );
    let tables = FolderTables::application(Arc::new(Disk), &[root.to_string_lossy().into_owned()]);
    let families = [
        "Lato",
        "Cousine",
        "Raleway",
        "Arimo",
        "Carlito",
        "Tinos",
        "Calibri",
        "Missing Face",
        "+mn-lt",
    ];
    // every family here is one the Office tables or the font bundle measure as itself, and
    // the bundle's copy wins over a folder's (decision from-file-faces-2026-12-17); a missing
    // face and a theme pointer find nothing
    assert!(tables.layout_tables(families).is_empty());
    // a family's table as the folder's faces give it, as 0.1 built it
    let found: std::collections::BTreeMap<&str, _> = ["carlito", "cousine", "lato", "tinos"]
        .into_iter()
        .map(|key| (key, tables.table(key).expect("a face in the folder")))
        .collect();
    // (units per em, default width, upright A a W i space, bold A a W i): 0.1's
    let expected: [Expected; 4] = [
        (
            "carlito",
            2048,
            934,
            [1185, 981, 1822, 470, 463],
            Some([1241, 1011, 1856, 503]),
        ),
        ("cousine", 2048, 1229, [1229; 5], None),
        (
            "lato",
            2000,
            986,
            [1354, 994, 2071, 480, 512],
            Some([1389, 1015, 2102, 508]),
        ),
        // the italic alone, nested a folder down: the upright table read from it
        ("tinos", 2048, 914, [1251, 1024, 1706, 569, 512], None),
    ];
    for (key, units, default, upright, bold) in expected {
        let table = &found[key];
        assert_eq!(
            (table.units_per_em, table.default_width(Style::REGULAR)),
            (units, default),
            "{key}"
        );
        let advances = |bold: bool| -> Vec<Option<u32>> {
            "AaWi "
                .chars()
                .map(|c| (!bold || table.has_bold_widths()).then(|| table.advance(c, Style::new(bold, false)))?)
                .collect()
        };
        assert_eq!(advances(false), upright.map(Some), "{key}");
        let bold: Vec<Option<u32>> = bold.map_or(vec![None; 4], |b| b.map(Some).to_vec());
        assert_eq!(advances(true)[..4], bold[..], "{key} bold");
    }
    // built once per family, whatever its spelling
    assert!(Arc::ptr_eq(&tables.table("LATO").unwrap(), &found["lato"]));
    // were the folder's Lato a source, the bundle's would still win
    let office = ooxml_fonts::testing::repo_office_tables();
    let sources = ooxml_fonts::SourceTables {
        bundle: office.bundle_faces().clone(),
        user_folders: std::collections::BTreeMap::from([("lato".to_owned(), Arc::clone(&found["lato"]))]),
        ..ooxml_fonts::SourceTables::default()
    };
    let lato = &ooxml_fonts::layered_tables(&ooxml_fonts::POWERPOINT_LOOKUP, &sources)["lato"];
    assert!(Arc::ptr_eq(lato, &office.bundle_faces()["lato"]));
    assert!(lato.has_cut(Style::ITALIC) && !found["lato"].has_cut(Style::ITALIC));
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn a_folder_is_walked_as_a_rasteriser_walks_it() {
    let root = app_folder("walked", &[], &[]);
    std::fs::create_dir_all(root.join("sub").join("deeper")).unwrap();
    std::fs::create_dir_all(root.join("a-b")).unwrap();
    let name = |p: &Path| p.to_string_lossy().into_owned();
    let walked = with_subfolders(&Disk, &[name(&root), name(&root.join("sub")), name(&root.join("none"))]);
    let want = [
        name(&root),
        name(&root.join("a-b")),
        name(&root.join("sub")),
        name(&root.join("sub/deeper")),
    ];
    assert_eq!(
        walked, want,
        "the root, then each folder under it sorted; each once; no missing folder"
    );
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn the_office_tables_own_a_family_measured_as_itself() {
    assert!(has_own_table("Calibri") && has_own_table("Calibri Light") && has_own_table("Aptos"));
    assert!(!has_own_table("Fontdirs Probe Mono") && !has_own_table("Courier New Bold"));
}
