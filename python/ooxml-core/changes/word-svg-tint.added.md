- **Tinted SVG pictures in Word** (lane word-tint): `word_drawings insert_picture` takes `color`
  on an SVG again, as docx-agent 0.1 did: a theme colour (`accent2`, `Text 1`, `tx2`...) or
  `RRGGBB`. Every shape of the SVG is filled with it, as PowerPoint's Graphics Fill does: a theme
  colour with the theme's value and PowerPoint's class (`MsftOfcThm_Accent2_Fill_v2`), which Word
  resolves against the document's theme. The PNG fallback is drawn from the tinted SVG. A bitmap,
  an unknown colour and a theme colour the document's theme does not give are refused with 0.1's
  messages. Calls without `color` are unchanged.
