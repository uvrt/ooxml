- `ppt_edit_table` has an action `fit_columns`: each column gets as wide as its widest text, so that a term stays on one
  line, and the column `rest` names takes what is left: `{"target": "256.7", "action": "fit_columns", "rest": 0}`. Where the
  table is too narrow a header breaks between two words first, then the widest columns give; a word is never cut. The reply
  tells the widths, and in `wraps` the columns whose text takes more than one line. `columns` fits some of them. Follow it with
  `fit_rows` in the same batch.
