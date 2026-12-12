//! The importer, tested where a host cannot reach: a small chunk budget.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use crate::{CacheDir, Format, Import, Limits, Store, Table};
use arrow_array::cast::AsArray;
use arrow_array::types::{Int32Type, Int64Type};
use arrow_array::{Array, StringArray};
use arrow_schema::DataType;

/// Every value of `table`, column by column, as text, read across its chunks.
fn values(table: &Table) -> Vec<Vec<String>> {
    (0..table.schema().fields().len())
        .map(|column| {
            let mut out = Vec::new();
            for chunk in 0..table.chunk_rows().len() {
                let array = table.read_column_chunk(column, chunk).unwrap();
                assert_eq!(array.len(), table.chunk_rows()[chunk] as usize);
                for row in 0..array.len() {
                    out.push(match array.data_type() {
                        _ if array.is_null(row) => String::new(),
                        DataType::Int64 => array.as_primitive::<Int64Type>().value(row).to_string(),
                        DataType::Dictionary(..) => {
                            let dict = array.as_dictionary::<Int32Type>();
                            let words = dict.values().as_any().downcast_ref::<StringArray>().unwrap();
                            words.value(dict.keys().value(row) as usize).to_owned()
                        }
                        other => panic!("{other}"),
                    });
                }
            }
            out
        })
        .collect()
}

fn tables(store: &Store) -> Vec<(String, Vec<Vec<String>>)> {
    store.tables().map(|t| (t.name().to_owned(), values(t))).collect()
}

#[test]
fn a_full_budget_writes_the_largest_tables_chunk_early_and_every_table_reads_back_equal() {
    let dir = std::env::temp_dir().join(format!("ooxml-data-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let export: String = (0..3000)
        .map(|i| {
            format!(
                "{{\"id\": {i}, \"name\": \"group {i}\", \"rules\": [{{\"n\": \"rule {i} a\", \"ports\": [{i}, 1]}}, \
                 {{\"n\": \"rule {i} b\", \"ports\": []}}], \"tags\": [\"t{}\"]}}\n",
                i % 7
            )
        })
        .collect();
    let json = Import::new(Format::Json);
    let whole = CacheDir::new(dir.join("whole"), Limits::default()).unwrap();
    let mut small = CacheDir::new(dir.join("small"), Limits::default()).unwrap();
    small.chunk_bytes = 16 << 10;
    let a = whole.import_reader(export.as_bytes(), &json).unwrap();
    let b = small.import_reader(export.as_bytes(), &json).unwrap();
    assert_eq!(a.key, b.key);
    let names: Vec<&str> = b.store.tables().map(Table::name).collect();
    // In the order their arrays are first met, depth first.
    assert_eq!(names, ["root", "root.rules", "root.rules.ports", "root.tags"]);
    // One chunk per table with the whole budget; several, each table's own row boundary
    // across its columns, with the small one.
    assert!(a.store.tables().all(|t| t.chunk_rows().len() == 1));
    for table in b.store.tables() {
        assert!(
            table.chunk_rows().len() > 1,
            "{}: {:?}",
            table.name(),
            table.chunk_rows()
        );
        assert_eq!(
            table.chunk_rows().iter().map(|&n| u64::from(n)).sum::<u64>(),
            table.rows()
        );
    }
    assert_eq!(tables(&a.store), tables(&b.store));
    let _ = std::fs::remove_dir_all(&dir);
}
