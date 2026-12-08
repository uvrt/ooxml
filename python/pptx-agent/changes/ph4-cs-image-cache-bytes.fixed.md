- `Limits.image_cache_bytes` bounds the rendered images each open document keeps again (it had no effect), now per
  document rather than one budget for the whole toolbox as in 0.1 (sessions can live in separate worker processes):
  at most that many bytes, each image its PNG and 256 bytes as 0.1 counted, least recently used let go first; an
  image larger than the bound is returned but not kept.
