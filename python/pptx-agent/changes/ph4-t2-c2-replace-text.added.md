- `replace_text` answers on a deck again (on the Rust core): the text as written or a Python regular
  expression, on the slides (narrowed by `slides`), the layouts, the masters or all, `expect` one or all,
  each shape's surviving formatting kept, with its checks. A match in a table cell, a SmartArt node or the
  speaker notes, on a slide holding a table or a chart, and values written by reference are still refused as
  not supported. An empty `find` is refused.
