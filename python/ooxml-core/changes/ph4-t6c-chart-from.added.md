- The Rust core serves `edit_chart` `from` on deck and Word charts (rows of a `d:` dataset or an open workbook's
  `t:` table, saved values only, with the placement's source record), reads a source as one value only where its
  argument takes one (`word_insert_markdown` `from`, `word_edit_table` `cells[].from`), writes nothing for a deck
  chart edit that changes no byte, and writes a new deck chart's text in the deck's default language.
