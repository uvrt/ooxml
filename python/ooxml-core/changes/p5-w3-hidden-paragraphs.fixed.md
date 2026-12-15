- **Hidden paragraphs take no room**: a paragraph whose mark and text are all hidden (`w:vanish`, written or through
  a paragraph or character style) no longer keeps an empty line and its spacing on the page. As measured in Word, it
  takes no room at all when hidden text is not printed: no line, no space before or after, no page break before,
  no break of its own. A list still counts it, the paragraphs beside it still read it for their contextual spacing,
  and a table cell's last paragraph stays an empty line. Documents with many hidden paragraphs no longer lay out
  pages longer than Word does; drawings, page breaks and layout facts follow. Hidden text before a shown paragraph
  mark still draws an empty line, as in Word.
- **`check`'s `empty_paragraphs` reports what the page shows**: a paragraph that is hidden and shows nothing is
  passed over (it is no blank line and does not split one run of blank lines); a paragraph holding only hidden text
  before a shown mark is now an empty paragraph, since the page draws a blank line there.
- Not yet as Word: shown text before a hidden paragraph mark (Word joins it to the next paragraph's first line), and
  a hidden paragraph holding a section break (Word starts no page there); both lay out as before.
