- `Limits.image_cache_bytes` bounds the rendered images each open document keeps again (it had no effect): at most
  that many bytes of PNG, least recently used let go first; an image larger than the bound is returned but not kept.
