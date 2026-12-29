- **`ppt_set_text` and `ppt_add_shape` are no longer sent in strict mode.** If you send a small set of tools to Claude, `ppt_set_text`
  was strict until now; on OpenAI both tools were. They now take formats by names of the model's own choosing, and a map of free names
  cannot be strict. The library checks every call instead, as it always did: it reads as meant what it can (a number given as text, the
  formats as a list, a run's format on its paragraph) and refuses the rest with the names, the fields or the call that works. Claude's
  strict places go to the next tool: with `ppt_set_text`, `ppt_format_text`, `ppt_add_shape`, `ppt_set_shape`, `ppt_edit_table` and
  `batch` alone, that is `ppt_set_shape`, whose 24 optional arguments are all that strict mode allows. With every tool sent, Claude's
  strict tools stay as they were.
- **Formats named once.** A call gives its formats in `styles`, and a paragraph or a run names one:
  `{"styles": {"head": {"bold": true, "size": 13, "space_after": 3}}, "items": [{"target": "256.7/cell1,0", "paragraphs": [{"style":
  "head", "text": "Late vans."}]}]}`. What a run or a paragraph says itself goes first. Styles last for one call, and nothing of them
  is written into the deck. A paragraph of one format takes `text` instead of `runs`.
- **A symbol repeated.** `{"symbol": "Wingdings F06E", "repeat": 14}` writes fourteen squares in one run; `repeat` works for text too
  (0 to 200 times, up to 20 characters).
