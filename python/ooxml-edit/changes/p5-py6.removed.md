- The Python copies of the facts the Rust host computes are removed (phase 5, Python inventory PR 6). Each one's work runs on the host, and the definitions sent to a model are unchanged, byte for byte. The removed modules:
  - `ooxml_edit.tools.numbers`, with `NumberRules`, `NumberText`, `rules_of` and `DEFAULT_RULES`;
  - `ooxml_edit.tools.scales`, with `Scale`, `ScaleValue` and `Step`;
  - `ooxml_edit.tools.textfacts`;
  - `ooxml_edit.tools.sources`, with `Rows`;
  - `ooxml_edit.dates`;
  - `ooxml_edit.contrast`;
  - `ooxml_edit.provenance`.

  Also removed: `ooxml_edit.tools.row_range`, `datasets.rows_text`, `datasets.briefs`, `DatasetEntry.brief`, `Tool.value_reads` and `Spec(value_reads=)`.
- `Toolbox(numbers=)` and `session(numbers=)` take `None` or a mapping of the host's fields: `ignore`, `whole_numbers`, `texts` and `per_text`. The Rust host alone reads them. A toolbox given them makes its default host when it is made, so a field the host does not take is still refused there. A toolbox without a format is refused `numbers`, since `check` runs on the host.
- An application's own tool that declares `sources=` or `facts=` is refused when the toolbox is made (`ArgumentError`). The Rust host reads sources and text references for the format tools only, and the Python dispatcher no longer resolves them. `Call.source`, `Call.fact`, `Call.facts_at` and `Call.facts` are removed, and a result no longer carries `data.facts` from an own tool.
  Instead: pass `numbers` as a mapping (`{"ignore": ["ISO 9001"], "whole_numbers": true}`). In an own tool, declare the argument in `datasets=` and read the dataset in the handler with `call.dataset(value)`. Text references (`{{d:...}}`) are written by the format tools on the host. The records of placed values are the host's (`session.provenance(doc)`).
