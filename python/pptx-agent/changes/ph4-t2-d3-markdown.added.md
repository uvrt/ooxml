- `ppt_set_text` and `replace_text` warn, as 0.1 does (`MarkdownEscapeWarning: <address>: the new text has
  Markdown from to_outline ...`), when the text written holds what the outline's escaper writes -- `\*`
  and the other escapes, `\#` or `1\.` at a line's start, `**bold**` -- and the text it replaces did not
  hold it already. Real text passes as in 0.1: a Windows path, `x**a**y`, `__a__`.
