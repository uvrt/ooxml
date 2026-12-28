- A comma right before the decimal point of a number format divides by a thousand (`0,.0` shows 1234.5678 as 1.2), and commas
  elsewhere show, group or do nothing as in Excel; `General` writes very small numbers, and powers of ten of three digits, as Excel does.
- A column fitted to numbers with two commas between digits (`0,,0.0`) is wide enough for the number: it shows grouped
  (`1,234.6`), where its last three digits were divided away before.
- A number in a cell with a format of text shows without the format's words, as in Excel (12 in `"t:"@` is `12`), and its
  column is fitted to that.
- Charts write their numbers as PowerPoint and Word does: `General` in full in labels (1234.5678, not 1234.57) and in nine characters along an
  axis, dates in labels as dates, and an axis of shares in its own number format where it has one.
