- The data tools run on the host: `data_open`, `data_query`, `data_profile`, `data_distinct`, `data_search`,
  `data_group`, `data_join` and `data_close` query CSV, TSV, JSON
  and NDJSON exports, alone or in a zip, without loading them into a workbook. They are offered when the host is
  given a data folder (`Host` settings `data: {"dir": ...}`), and `tool_specs("data")` gives their definitions.
  Without the folder, a call of one is refused, and the refusal names the `data_dir` setting.
- `HostSession.register_data(name, path)` registers an export under the name the tools take. The model never sees
  the path. `describe` lists the registered exports and the open ones, with their kind, tables and rows.
- `Host.session(data_locale=...)` sets the user's locale for the data tools. It decides a column that reads both
  ways, and only when it is given. `HostSession.stop()` stops an export's import at its next chunk.
