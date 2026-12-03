- `xlsx_read` with `markdown` gives each text value no column rule changed as Markdown, as xlsx-agent 0.1 did, in
  place of refusing as not supported: its bold, italic and struck runs (shared and inline rich strings) as `**`,
  `*` and `~~`, the lines a cell shows as list items (`•`, `1.`, `1)`, indented by four per level) as list
  items, every other character escaped. The Markdown subset is read and written by `ooxml-markdown`'s new
  `runs` module, on markdown-it's inline rules.
