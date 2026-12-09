- **pptx2svg is gone** (Phase 4): the Python renderer of slides to SVG and PNG, its `pptx2svg`
  command, its Python API and its extras are deleted, and no release publishes it again. Its last
  version, 0.3.10, stays on the package index. Slides are drawn by the Rust core (ooxml-core)
  with the open fonts of ooxml-fonts, which ooxml-core installs itself.

  Instead: pptx-agent's `render` tool, through `ooxml_edit.tools.Toolbox` with `pptx_agent.tools`'
  `TOOLS` and `FORMAT` (`pip install pptx-agent` brings ooxml-core and ooxml-fonts): open the deck
  with `open_document`, then call `render` with its `slides` (`["1"]`); each slide comes back as a
  PNG.
