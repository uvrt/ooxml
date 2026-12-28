- A filter that compares text keeps the rows Excel keeps. `gt` "n" no longer keeps Émile, and `stra?e` finds Straße. Letters with an
  accent stand with the plain letter, ß is ss, and spaces around a cell's text do not count. `ne` 5 keeps the text "5", and a pattern
  such as `5*` is not met by a number.
- `xlsx_format` refuses a text comparison that Excel for Windows and for Mac answer differently: where a hyphen or an apostrophe
  decides (`co-op` against `coop`), two different marks, or only the accents; and where an accented letter decides in a locale other
  than English, Dutch, German, French, Italian or Portuguese (in Danish and Norwegian also `aa`). The refusal says how many rows, names up to three cells and gives the
  call with `values` that works.
- Formulas that compare text in order are calculated where they were left as not measured: with accented letters, spaces and marks
  in the text. A workbook saved from here can hold values it did not hold before, for `<`, `>`, `<=` and `>=`, `COUNTIF`, `COUNTIFS`,
  `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` with such a comparison, `MATCH`, `LOOKUP`, `VLOOKUP` and `HLOOKUP`
  that look for the nearest, and `XLOOKUP` for the next smaller or larger. Patterns and `SEARCH` also take ß.
