- `check` with `contrast` no longer reports a coloured square or a check mark as text that is hard to read. A run of symbols alone is a
  graphic, held to 3:1 instead of 4.5:1. Its entry names the symbol (`"symbol": "Wingdings F06E", "as": "■"`) and the words `beside` it,
  and alike ones on a slide are one entry (`more: 17`), so a page with 18 squares no longer fills the list. Where the symbol is all its
  shape or cell holds, there is no `beside`: there it is the message. Emoji have their own colours and are no longer weighed. The same
  holds for the `contrast` a changing call reports and for a render's facts.
- A `contrast` entry quotes the words that are hard to read. It quoted the first words of the shape, cell or chart label, whatever
  colour they had, so an orange word at the end of a black sentence was reported with the black words.
