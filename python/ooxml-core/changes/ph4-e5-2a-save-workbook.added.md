`save_document` saves a workbook as xlsx, xlsm or xltx, checked before it is handed over: a VBA project is refused
for a kind that cannot carry it (`vba_project`, with the xlsm save as the way out), and the saved file is reopened
and every cell the session changed (the net change since the open: added, changed or removed) must read back as it
is now (`readback`, the cells listed). The reply's `saved` gives the cells verified and the calculation status.
