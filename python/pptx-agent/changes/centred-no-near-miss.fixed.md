- `check`'s `misaligned` no longer lists the edges of shapes that are centred on each other, such as an icon and the title beside it or a
  dot and its label. Following such an entry moved the title off the middle. In our test decks these were three of every ten entries,
  and they hid real ones: of three cards with an icon and a title, the third 2 pt low, only the offset between icon and title was told.
  Boxes of nearly the same size on one middle, such as 100 and 94 pt high, are still listed, and so is a text whose letters are not at
  the middle of its frame.
- Where one title of three or more is off its icon's middle, `misaligned` says so (`edge: middle`, `off: 2.0`) and gives the `fix` that
  puts it back. It named the top edge before, off by what the two heights differ as well.
