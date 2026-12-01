- `Host` holds decks itself: its formats are Word's, the deck format and the package format of
  workbooks; `Host.held_kinds()` is `["xlsx"]`, and `settings.held` names `xlsx` only. `Host(...)`
  takes `deck_min_text_size` (JSON text: points, or points by `body`, `table`, `chart`) and
  `asset_kinds` (the kinds whose format offers the asset catalogue; `None`: every format) and
  `kinds` (the kinds whose tools the toolbox offers; a format of another kind holds its documents
  as packages, with no tools, so a toolbox of one kind's tools hears of no other kind's).
