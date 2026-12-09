- **`xlsx_format` formats cells** (lane ph4-xf, PR1): number formats, fonts, fills, borders
  (an outline by the range's edges), alignment, protection, a named cell style (by its stored
  or English name) and another cell's format, on cell ranges, as xlsx-agent 0.1 did, with every
  problem of a call refused together and nothing changed. A number format code Excel does not
  open (an unclosed quote or bracket, five sections, a `\`, `_` or `*` with nothing after it)
  is refused as `bad_format` on `number_format`. Whole columns and rows, widths, AutoFit,
  heights, frozen panes and gridlines are still refused as not supported.
