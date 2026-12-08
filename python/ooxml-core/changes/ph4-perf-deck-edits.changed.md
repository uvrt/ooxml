- A deck's edits cost what they change, not the deck's size. An open deck keeps its embedded faces' measure tables
  across versions, by the font parts' contents, so an edit that writes no font part decodes no face again (EOT and
  MicroType were decoded on every edit). Its validation keeps each part's problems by the part's and its
  relationships part's contents, and the package's by its relationships parts, so a version is validated again only
  where it was written. A part's relationships are read once per relationships part's content, shared by the
  versions. The output is unchanged.
- An open deck keeps the decks read of its last versions (at most 8) within `Limits.version_cache_bytes` (Rust
  `ooxml_base::Limits`; 32 MiB where unset), oldest let go first, so one call stops reading the same version again
  for its edit, its checks and what it touched.
