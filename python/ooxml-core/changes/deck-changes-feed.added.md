- **A deck's changes feed** (`HostedSession.changes` on a pptx document): the live view of a deck in the same
  shape as a Word document's. A slide is a page and names its `slide` (`sldId`) beside its place, also in
  `list`; a group is a top-level shape of the slide, its layout or its master by its address (`256.3`, `L1.2`,
  `M0.1`) or the background (`bg`); shapes are never offset (`moved` is `{}`, every `dy` 0); `blocks` lists the
  shapes changed, came and gone. A change to a layout or master sends every slide on it, only the groups that
  differ; pictures go by content address, their bytes once. Before, a deck's feed was refused `not_supported`.
