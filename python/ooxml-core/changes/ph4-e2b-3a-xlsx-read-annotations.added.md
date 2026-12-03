- `xlsx_read` with `comments`, `hyperlinks` or `merges` reads them as xlsx-agent 0.1 did, in place of refusing
  as not supported: each cell gives its comment (`author`, `text`) and its link (`url` from its relationship, or
  `location`), their texts cut at the page's `text_chars` and counted in `cut.text`; `merges` lists the merged
  areas over the rows given. Comments, authors, links and places are redacted, and a link whose place names a
  sheet withheld from the model is left out.
