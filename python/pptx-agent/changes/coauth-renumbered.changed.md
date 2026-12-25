- An address given before another editor's version came in (`refresh`) is never acted on for that
  editor's shape, slide or layout. Where their version brought something new under an address this
  session had given (two editors each drew `256.7`), a change sent to it is refused (`ambiguous`)
  with the address of each: `256.8` for the one it was given for, `256.7!` for theirs. The same for a
  slide (`s:257!`, `257!.2` for a shape on it) and a layout (`L12!`), and for a slide numbered in a text
  (`{{slide:s:257}}`). It counts too where the first one is gone, and for a call that was running as their
  version came in. Before, the call changed or deleted theirs. Reads still answer for what the deck
  has under the address, with a warning that says whose it is.
- A deck that such a version came in to has a `state` when it is saved. Keep it beside the bytes and
  pass it as `state=` when you open the deck again, as for a Word document; without it, the addresses
  given before the save reach whatever the file has under them, as they did. A deck without such
  addresses still has no state (`None`).
- Shapes that PowerPoint adds do not clash: they have ids of their own. Its slides do, as it gives a new
  slide the next number.
