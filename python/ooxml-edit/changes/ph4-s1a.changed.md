- **Decks are held by the Rust host** (Phase 4, S1). A toolbox with pptx-agent's format runs on the
  Rust host as one with docx-agent's does; `pptx` is no longer a kind the Python host holds beside
  it, so a toolbox of decks and Word documents holds both in Rust.
- **One Rust host per toolbox, made from every hosted format's settings**
  (`ooxml_edit.tools.hosted.HostMakers`). A format's `DocumentFormat.host` gives its `kind`, its own
  `settings()` and `pages()` (`None` where it lays nothing out), its `catalogue()` and `opened()`;
  its `make`, `held_kinds` and `refused` are no longer read. One asset catalogue serves every format
  that offers one; two different catalogues in one toolbox are refused (`ValueError`).
- `ooxml_edit.tools.hosted.tool_of`, `aliases_of`, `refused_as` and `on_host`: a format's tool
  definition made from the Rust host's spec (moved from docx-agent's `tools.specs`; a format's place
  aliases through `place=`).
