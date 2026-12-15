- **HTML-style autospacing in table cells**: a cell paragraph with automatic space before or after
  (`w:beforeAutospacing`, `w:afterAutospacing`, as documents saved from web pages and some exporters write it) no
  longer keeps 14 pt at the cell's top and bottom. As measured in Word, the cell's first block gets no autospaced
  space before and its last block none after; every other autospaced side keeps 14 pt, beside nested tables and
  top-level tables too. Rows are as tall as Word's, so such documents no longer lay out pages longer than Word does;
  drawings, page breaks and layout facts follow. The paragraph's stated spacing (`word_format`, `describe`) is
  unchanged.
