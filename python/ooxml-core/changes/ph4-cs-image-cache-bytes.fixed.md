- The host takes `Limits.image_cache_bytes` (it was ignored): `HostSettings` reads it and each session's context
  (`ooxml_base::Limits::image_cache_bytes`) gives it to every document's `ImageStore`, Word's pages and a deck's
  slides alike, which then keeps at most that many bytes of PNG, least recently used let go first. An image larger
  than the whole bound is still drawn and returned, but not kept, as 0.1's toolbox store did.
