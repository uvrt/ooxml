- `describe` of a workbook takes `max_tokens`, its token target: 3,000 by default, at most 60,000, where every region
  and column comes back when it fits (0.1's `catalogue(max_tokens=60000)`). A cut catalogue names it in `cut.next`.
- `describe` lists the tables first, Excel's and then the declared ones, and never cuts them: a tight catalogue leaves
  out detected regions only. Declared tables came last before and went to `cut` first.
- Each sheet in `describe` gives `widths`, the widths its columns are given, by run (`{"B:B": 42}`), in characters as
  `xlsx_format`'s `width` takes them (the width given back gives the column the same width).
- `xlsx_format` with `like` on whole columns gives them the width of the cell's column too (or the default width,
  where that column has none of its own).
