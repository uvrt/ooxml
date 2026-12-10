- A workbook's saved formula values that Excel recalculates on open are refused as `stale_saved_values`
  (with the reason, the first cells and their count), where 0.1 served them as `cached_unverified`. Instead:
  open and save the workbook in Excel, then try again. [stale-saved-values-refused-2026-12-02]
