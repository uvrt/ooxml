- Slide text in capitals (`All Caps` or `Small Caps` in PowerPoint's Font window, often set by a layout for
  its titles and footers) is laid out and drawn in capitals, small ones at four fifths of the size. Until now
  it was measured and drawn in the letters typed, which are narrower, so lines can now break elsewhere, a
  title can take a line more, and `check` can report an overflow it missed. Tools still read, find and
  return the text as typed. Slides without such text stay as they were. Limits: charts keep the
  letters typed; a diagram that has no stored drawing gets its text size for the letters typed, so its
  capitals can be too wide; a letter whose capital is several letters (`ß`, `ﬁ`) stays as typed, as
  PowerPoint does with `ß`; measured in PowerPoint for Mac only.
