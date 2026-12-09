- **A deck's embedded faces draw its text again** (lane ph4-wf): `render` draws a family the deck
  embeds with the deck's own face, ahead of the host's font folders, as PowerPoint and pptx2svg 0.3.10
  draw it. Since the move to Rust such text was measured with the embedded face but drawn in the
  bundle's default (Arimo). A slide loads only the embedded families its text names; the faces it
  draws with are kept within the document's cache budget, and drawn without keeping where the
  budget cannot hold them.
