- `refresh` answers `renumbered`, a list of `{"was", "now"}`: each address of a deck given before that
  names another editor's shape, slide or layout since their version came in, with the address of what it was
  given for (`now`; null where that is gone). One of a slide or a layout stands for every address on it.
  Empty for a Word document.
- A change of a deck sent to such an address is refused (`ambiguous`), naming both; `!` after it reaches
  theirs (`256.7!`). Refs (`$card`) made before their version came in follow what they named; one made
  after stays.
- `save` gives a deck with such addresses a `state`, which `open` takes.
