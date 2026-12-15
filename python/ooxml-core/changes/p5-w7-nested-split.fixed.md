- **Tables nested in a cell break at the page's foot where Word breaks them** (measured in Word, 29 made-up cases in
  compatibility modes 15, 14 and none, all drawn alike):
  - A nested table taller than the room left is split as a table in the flow is: the rows that fit stay on the
    page, a tall row keeps the lines of each of its cells that fit, and the rest goes on in the outer row's part on
    the next page (over as many pages as it takes), with two levels of nesting and with text before or after it in
    its cell. The whole outer row is no longer moved to the next page.
  - The nested table's own rows keep their rules: a row that may not split (`w:cantSplit`) or has an exact height
    moves whole to the next page, and so does one whose lines fit but whose at-least height does not. Its header
    rows are not repeated on the next page (the outer table's still are). Where nothing of the cell fits, the outer
    row moves whole, as before.
- **A table row whose at-least height (`w:trHeight`) does not fit in the room left on the page moves to the next page
  whole** instead of being split, as Word moves it; a row whose at-least height fits is still split.
- Not measured, unchanged: a nested table in a cell merged down across rows is still moved whole with its row.
