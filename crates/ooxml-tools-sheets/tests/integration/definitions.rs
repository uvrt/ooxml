use ooxml_tools::{EditFn, FormatTypes, ReadFn, ReadsWhen, Registrar, ToolArgs, ToolSpec, TrackingFn};
use ooxml_tools_sheets::register;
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
        if !spec.name.starts_with("xlsx_") {
            continue;
        }
        let path = golden.join(format!("{}.json", spec.name));
        let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let have = format!("{}\n", spec.export(Some(&["xlsx"])));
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
    assert_eq!(seen, 12);
}

#[test]
fn every_tool_xlsx_agent_offers_for_workbooks_is_registered() {
    let names: Vec<String> = specs().into_iter().map(|s| s.name).collect();
    assert_eq!(names.len(), 16);
    for shared in ["describe", "find_text", "save_document", "set_properties"] {
        assert!(names.iter().any(|n| n == shared), "{shared}");
    }
}
