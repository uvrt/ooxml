- **ooxml-core depends on ooxml-fonts**, the open fonts (OFL) slides are drawn with: pptx2svg-fonts' files under a
  new name. The module finds its files folder when it is imported (`ooxml_core.FONT_BUNDLE`, `None` where it is not
  installed as files), and every `Host` draws decks with it after the application's own folders: a host no longer
  needs to be handed the bundle.
