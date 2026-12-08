- An SVG picture's PNG fallback draws its text again, with the faces 0.1 drew it with: the session's `font_dirs`
  (else `OOXML_FONT_DIRS`; `font_dirs=[]` reads neither), then the font bundle (ooxml-fonts, which ooxml-core installs),
  and the system's fonts only without one. Before, the fallback drew no text.
