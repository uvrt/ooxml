- **Values styled by a scale on a deck** (lane ph4-t7, T7d): `style_by_value` and `check`'s
  `scale` serve decks as pptx-agent 0.1.27 does -- shapes, table cells, a table's column and
  values written by reference (`{{d:...}}`), by ranges, exact values or texts, `preview`, and
  `show: label` with the value kept beside its label. The host chooses each value's step for
  every format; the deck writes fill and text colour directly. A cell of a shape that is no
  table is skipped as not a table, where 0.1 failed.
