Round 61 close (r61-close, PR 1):
- The ooxml-data benchmark and the append benchmark now limit CPU time for imports and appends, instead of wall time. Query limits are 2.5 times the slower of two CI runs, with a floor of 5 ms.
- One base64 encoder and decoder (ooxml-base) replaces the copies in ooxml-scene, ooxml-raster and ooxml-render.
