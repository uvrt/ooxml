- **Table rows at the page's foot break where Word breaks them** (measured in Word, 44 made-up cases in compatibility
  modes 15, 14 and none):
  - A page or column break inside a table cell takes no room and breaks no line, as in Word: the text before and
    after it stays on one line. A repeated header row holding page breaks no longer draws empty lines on every page.
  - The first line of a split row's part on the next page no longer keeps the space after of the paragraph above
    it; only what of its own space before goes past that space stays.
  - A row of exact height is never split; it moves to the next page whole. A row whose lines all fit but whose
    at-least height does not moves to the next page whole, and a split at-least row's part on the next page is at
    least that height.
  - In compatibility mode 15, a cell paragraph that keeps its lines together (`w:keepLines`) is not split by the
    page's foot; it moves with its row's part to the next page.
- Not yet as Word: a table nested in a cell is not split between its rows at the page's foot (the outer row moves
  to the next page whole).
