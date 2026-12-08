- The host takes `Limits.image_cache_bytes` (it was ignored): `HostSettings` reads it and each session's context
  (`ooxml_base::Limits::image_cache_bytes`) gives it to every document's `ImageStore`, Word's pages and a deck's
  slides alike. The bound is per document, not one budget for the host as in 0.1 (sessions can live in separate
  worker processes); each image counts its PNG and 256 bytes, as 0.1 did, least recently used let go first. An image
  larger than the whole bound is still drawn and returned, but not kept, as 0.1's toolbox store did.
- `Package` shares its limits instead of copying them into every version and change.
