- `pptx_agent.liveview`: a deck's live view over the session's changes feed. `changes(session, doc, since=...)`
  gives the feed's answer, and `FeedClient` keeps the latest drawing of every slide, by its `sldId`, applying each
  answer by slide (a slide moved or one deleted before it keeps its drawing); `svg(slide)` writes the slide byte
  for byte as the session does. It replaces 0.1's pptx2svg live view. The protocol is in docs/liveview.md.
