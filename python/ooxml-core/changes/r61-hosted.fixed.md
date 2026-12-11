- **Provenance and the application's datasets on the Rust host** (round 61, r61-hosted):
  - The host reads a document's records of placed values through its format
    (`HostSession.provenance`). A deck lists every frame's source record (a table's or a chart's,
    from its tags part, or a chart part's own record) and the text facts still true in its
    shapes and table cells, by shape address. A Word document lists its tables' and charts'
    records, as before. A workbook keeps none.
  - A dataset the application keeps that names an open document by handle alone takes that
    document's kind and name from the host, and its head now when no version is given.
