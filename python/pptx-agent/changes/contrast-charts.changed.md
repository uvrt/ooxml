- `check` with `contrast`, `render`'s facts, and every changing call where the application sets `min_contrast`, measure
  the text of charts too: title, axis titles, axis labels, data labels and legend, each against the bar, slice or area
  drawn behind it (`"shape": "258.9", "part": "label:0/3"`). Alike texts of one chart are one entry with `count`, and
  `fix` is the `edit_chart` call that makes them read. A SmartArt's text is measured against its stored drawing. A chart
  that cannot be laid out, or a SmartArt without a drawing, is listed once under `contrast_unknown`, by `check` too. They
  were left out without a word.
