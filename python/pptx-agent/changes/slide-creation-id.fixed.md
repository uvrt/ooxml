- A slide pasted into another deck is no longer taken for a copy of the slide that has the
  sample's id there: a copy's record names the slide it is on. The records made before do not, so
  each copy made with 0.2.12 or 0.2.13 keeps its colours, sizes and places the first time it
  follows, listed, and has a new record from then on.
- A slide's `p14:creationId` is read and written where PowerPoint has it (in `p:cSld`), so a
  redline and a copy of a deck saved by PowerPoint use its ids; a slide duplicated or imported
  always has one.
