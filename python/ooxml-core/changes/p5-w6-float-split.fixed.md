- **Floating tables (`w:tblpPr`) at the page's foot break where Word breaks them** (measured in Word, 26 made-up
  cases in compatibility modes 15, 14 and none):
  - A floating table taller than the room left is split at the page's foot as a table in the flow is: the rows (and
    lines of a tall row) that fit stay where it is positioned, the rest go on at the next page's top, and the text
    after the table goes with them, below or beside that part. It is no longer moved whole to the next page, drawn
    past the page's foot, or followed by a blank page.
  - Positioned against the margin or the page, a floating table never reaches past the page's bottom edge: it is
    moved up until it ends there.
  - Below compatibility mode 15, a floating table against the margin or the page keeps on its page as many rows as
    fit in the room below the paragraph after it, drawn where it is positioned; when all fit it is drawn whole,
    even past the bottom margin.
  - In compatibility mode 15, a floating table's row is split at the page's foot even when it may not split
    (`w:cantSplit`), as Word splits it.
- `render` no longer reports the `pagination` approximation "a floating table ... that reaches below the bottom
  margin ... is drawn whole where it is positioned": such a table is now laid out as Word lays it out.
