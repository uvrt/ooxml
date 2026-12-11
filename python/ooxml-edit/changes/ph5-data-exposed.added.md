- `ooxml_edit.tools.data.TOOLS`: the data tools, run on the Rust host. They query CSV, TSV, JSON and NDJSON exports,
  alone or in a zip among other documents, without loading them into a workbook. Offer them with
  `Toolbox(..., data_dir=folder)`, the folder their stores are built in; a toolbox given them without one is
  refused. Register each export with `session.register_data(name, path)`: the model names it, never the path.
  `describe` lists the session's exports.
- The user's locale decides a column of the data tools that reads both ways only when the application gave one
  (`Toolbox(locale=...)` or `session(locale=...)`), never by default.
