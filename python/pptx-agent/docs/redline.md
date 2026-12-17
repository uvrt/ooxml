# A deck's redline

A deck opened with a redline shows a reviewer what changed. Each time it is saved, every
slide changed since its base is written again as a hidden copy at the end of the deck, with
the changes marked: new words inserted (bold, green), removed words struck (red), and a label
that names what changed and links back to the slide. The deck the tools and the model work
on never has these copies.

```python
session = toolbox.session()
doc = session.open(data, "deck.pptx", redline="hidden-slides")   # the base: this version
...                                                             # the model edits the deck
saved = session.save(doc)          # saved.redline == RedlineSaved(copies=3, removed=0, kept_from_file=0)
```

- **Turning it on.** Pass `redline="hidden-slides"` to `HostedSession.open`, or make the toolbox
  with `Toolbox(..., redline="hidden-slides")` so that every deck opens with one. An open can
  still say `redline="off"`. A redline of a Word document or a workbook is refused.
- **The base.** By default, changes are shown against the version opened. Pass
  `redline_base=<bytes>` to compare against another file instead, such as the version a
  review started from. Only bytes are taken; a token is refused, and the refusal says to send
  the bytes.
- **The copies.** Copies come at the end, so they never change the numbers of the deck's own
  slides. They are hidden and carry the slide tag `UVRT_REDLINE`. A changed slide is shown
  marked against its base, a new slide with all its text inserted, and a removed slide (taken
  from the base) with all its text struck. A slide whose change was undone gets no copy, and
  neither does a slide that was only moved. Where the deck has sections, the copies get a
  section of their own, `Redline`. Both saves write the copies: the application's
  (`session.save`) and the agent's `save_document`. The agent's reply says nothing about them.
- **Opening a file with copies.** With a redline, a file's copies are taken out as it opens.
  `redline("list")` names them under `cleaned`, and `SavedDocument.redline.removed` counts
  them. A marked slide that a person has shown again is kept as a slide (`kept_from_file`).
  Without a redline, the file is held as it is.
- **Another editor's version** (`HostedSession.refresh`). Their file's copies are always
  taken out, with or without a redline. After a refresh, a slide that only they changed is
  compared with their version from then on, so their edits are not marked as ours. A slide
  both of you changed keeps its base, so both sets of changes show.
- **`session.redline(doc, action, of=None)`**, for the application only (no tool changes):
  - `list` returns what the next save would write (`copies`: `kind`, `slide`, `number`,
    `base`), the copies taken out of files (`cleaned`), and `kept_from_file`.
  - `accept` makes the deck as it is now the base: of every slide, or only of the slides in
    `of` (`["s:257"]`; a slide the deck lacks is refused with the ids it has).
  - `off` writes no more copies and forgets what was taken out.
- **What PowerPoint does.** PowerPoint opens a deck saved this way without a repair, with its
  slide count and hidden flags as written. It numbers slides by their place, hidden slides
  included (measured: `crates/ooxml-oracle/powerpoint/observations/redline-session.json`).
  That is why the copies go at the end.
