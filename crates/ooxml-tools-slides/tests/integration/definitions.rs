use ooxml_tools::{EditFn, FormatTypes, ReadFn, ReadsWhen, Registrar, ToolArgs, ToolSpec, TrackingFn};
use ooxml_tools_slides::register;
use std::path::Path;

/// The specs a registration makes, in its order.
#[derive(Default)]
struct Specs(Vec<ToolSpec>);

impl<F: FormatTypes> Registrar<F> for Specs {
    fn read<T: ToolArgs + Send + Sync + 'static>(&mut self, _: ReadFn<F, T>) {
        self.0.push(T::spec());
    }
    fn edit<T: ToolArgs + Send + Sync + 'static>(&mut self, _: EditFn<F, T>) {
        self.0.push(T::spec());
    }
    fn tracking<T: ToolArgs + Send + Sync + 'static>(&mut self, _: TrackingFn<F, T>) {
        self.0.push(T::spec());
    }
    fn reading_edit<T: ToolArgs + ReadsWhen + Send + Sync + 'static>(&mut self, _: ReadFn<F, T>, _: EditFn<F, T>) {
        self.0.push(T::spec());
    }
}

fn specs() -> Vec<ToolSpec> {
    let mut specs = Specs::default();
    register(&mut specs);
    specs.0
}

#[test]
fn every_own_tool_is_its_golden_export() {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut seen = 0;
    let mut differ: Vec<String> = Vec::new();
    for spec in specs() {
        if !spec.name.starts_with("ppt_") {
            continue;
        }
        let mut spec = spec;
        if spec.name == "ppt_add_picture" {
            ooxml_tools_slides::picture_with_assets(&mut spec, false);
        }
        let path = golden.join(format!("{}.json", spec.name));
        let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let have = format!("{}\n", spec.export(Some(&["pptx"])));
        if have != want {
            let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{}.json", spec.name));
            std::fs::write(&out, &have).unwrap();
            differ.push(spec.name.clone());
        }
        seen += 1;
    }
    assert!(
        differ.is_empty(),
        "differ (written to {}): {differ:?}",
        env!("CARGO_TARGET_TMPDIR")
    );
    assert_eq!(seen, 20);
}

/// The definitions' own checks hold for `ppt_add_shape`, whose `path` is an outline and no
/// file's (the one place `ooxml_tools::check::NOT_PATHS` names).
#[test]
fn a_shapes_path_is_not_a_files() {
    let specs = specs();
    let mut spec = specs.into_iter().find(|s| s.name == "ppt_add_shape").unwrap();
    assert_eq!(spec.problems(), [""; 0]);
    spec.name = "ppt_other".to_owned();
    assert!(spec.problems().iter().any(|p| p.contains("a path parameter")));
}

#[test]
fn every_tool_pptx_agent_offers_for_decks_is_registered() {
    let names: Vec<String> = specs().into_iter().map(|s| s.name).collect();
    assert_eq!(names.len(), 30);
    for shared in [
        "describe",
        "find_text",
        "replace_text",
        "render",
        "check",
        "save_document",
        "set_properties",
        "edit_chart",
        "edit_smartart",
        "style_by_value",
    ] {
        assert!(names.iter().any(|n| n == shared), "{shared}");
    }
}
