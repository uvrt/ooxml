- Characters that show nothing (word joiner, zero width space and joiner, soft hyphen, U+FEFF) take no room on a slide, as in PowerPoint. They were
  measured half an em wide in many fonts, so `check` reported broken words and overflows that PowerPoint does not have. A no-break hyphen is as wide
  as the hyphen and is drawn as one.
