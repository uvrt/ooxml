- `Limits` defaults: `max_blob_bytes` 200 MB (was 50 MB), `max_total_blob_bytes` 400 MB (was 100 MB) and
  `max_total_document_bytes` 400 MB (was 200 MB), so a package at the 200 MB limit can be sent as a blob and two
  fit at once. User decision 2026-12-09.
- `LimitError` carries the numbers of the limit it broke, as a tool's `limit` refusal does: the attributes
  `limit`, `given` and `setting`, and `details`, a dict of the three (empty for bytes that are not what they
  claim). Its message is unchanged. `limit_details` reads them from a refused open.
