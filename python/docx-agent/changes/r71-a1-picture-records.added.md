- `docx_agent.convert`: each picture's record now says what it shows and where it sits. New fields:
  - `caption`: the caption paragraph directly after the picture (else the one directly before it, in the same story or table cell). A caption paragraph has the Caption style, under any localised style id, or holds a `SEQ` field. For a floating picture, a caption in a text box anchored beside it counts first.
  - `heading`: the text of the body heading the picture comes under.
  - `sha256`: the digest of the picture part's bytes. The same picture gives the same key in any document.
  - `pixels`, `format` and `content_type` of the picture part.

  Embedded objects gain `sha256` and `heading`; `media()` gains `sha256`. `pictures()`, `embedded()` and `media()` take `hash=False` to skip the digests. Otherwise each part is hashed once, on the first call, and the digest is kept. A picture in a table written as HTML now has an `offset`, where its `<img` starts. The records are now `ooxml_edit.convert`'s, shared by every format's converter.
