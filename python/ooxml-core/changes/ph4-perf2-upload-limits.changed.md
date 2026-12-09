- Big packages can be sent as blobs: one blob may be up to 200 MB (`max_blob_bytes`, was 50 MB), the session's
  blobs together 400 MB (`max_total_blob_bytes`, was 100 MB) and its open documents together 400 MB
  (`max_total_document_bytes`, was 200 MB), so two packages at the 200 MB package limit fit. User decision
  2026-12-09.
- A blob or an open the application makes that breaks a limit now reaches Python with that limit's numbers
  (`limit`, `given`, `setting`), as the tool's refusal has them.
