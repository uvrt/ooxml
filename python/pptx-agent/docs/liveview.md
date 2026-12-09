# The live view of a deck: the changes feed

An application that shows a deck as agents edit it asks the session's changes feed
(`pptx_agent.liveview.changes`, `FeedClient`; `HostedSession.changes` in ooxml-edit). It sends
only what changed:
- on each changed slide, the shapes whose drawing changed or that came;
- the ids of the shapes removed;
- the slide list when it changed;
- each picture once per session, by content address.

A client keeps the latest drawing of every slide, by its `sldId`, and applies each answer in
order. It replaces 0.1's pptx2svg live view.

The answer's shape is the Word feed's, a slide being a page: docx-agent's
[docs/liveview.md](../../docx-agent/docs/liveview.md) describes its keys, a stale `since` and
the threads. This page says what differs for a deck.

## Asking

```python
from pptx_agent.liveview import FeedClient, changes

answer = changes(session, "d1")                          # everything
answer = changes(session, "d1", since=answer["token"])   # what changed since
parts = changes(session, "d1", since=token, pages=False) # version, parts and shapes; never paints

client = FeedClient()
client.update(session, "d1")                             # first call: every slide
for slide in client.slides:                              # sldIds, in slide order
    put(slide, client.svg(slide))
answer = client.update(session, "d1")                    # after edits
for slide in client.changed(answer):
    put(slide, client.svg(slide))
```

## What a deck's answer holds

- `pages["list"]` is the slides' frames in slide order. Each entry names its `slide` (its
  `sldId`) beside `width`, `height`, `width_px` and `height_px`.
- Each entry of `pages["changed"]` names its `slide` beside its 1-based `page` (its place now).
- A group is a top-level shape of the slide, its layout or its master, by its address:
  `<sldId>.<local>`, `L<n>.<local>`, `M<n>.<local>`. A group shape is one group. The slide's
  background is `bg`.
- A shape is never offset: every `dy` is 0, and `moved` is always `{}`.
- `blocks` lists the shapes changed, came and gone by their addresses, and a slide, layout or
  master that came or went by its own (`s:256`, `L2`).
- A change to a layout or master sends every slide it shows on (only the groups that differ).
  So does a change to the deck itself that they show (order, size, text styles).
- Date and time fields are written as `render` draws them: at the call's date (else the
  session's clock), in the call's locale's language, else the session's, else en-US's. A
  field whose run names a language with its own formats is written in that one.
- A deck's `token` is written `<session nonce>-<seq>~<key>`: `key` names what the date fields
  of the client's drawing show (a short hash of each field's text there). When a call's date
  or language makes them show something else, the answer adds, on each slide that may show a
  date field, the groups that differ from the client's drawing, as the call draws them
  (every group of those slides where the key is not known, as with a token of no key). A
  clock that moved without changing what they show sends nothing more. Two clients in
  different languages each get their own.

## Applying an answer

Apply it by `slide`, never by place: a slide moved, or one deleted before it, keeps its
drawing.
1. **A full answer** (`full: true`): drop every slide's groups and order, then apply it as
   below. Every slide is in it, every group is in `groups`, and `list` is given.
2. **`list`**, where given: set the slides and their frames, in its order. Drop the slides
   it does not name, and add an empty one for each it names that is new.
3. **For each entry of `changed`**, on its `slide`:
   - remove the groups in `removed`;
   - put each group in `groups` (its `svg` and its `defs` entry, or none);
   - where `order` is given, take it as the slide's order.
4. **Pictures:** keep the answer's `pictures`.
5. **Keep `token`** as the next `since`.

`FeedClient.svg(slide)` then writes the slide, byte for byte what the session's own writer
writes for it (the page form in docx-agent's docs/liveview.md). `FeedClient.svg(slide,
embed=True)` and `embed_pictures(svg, client.pictures)` put the pictures in as `data:` URIs.
