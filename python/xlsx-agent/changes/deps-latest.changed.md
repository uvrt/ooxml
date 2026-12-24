- The `arrow` extra asks for `pyarrow>=23.0.1` (it was `>=21`): older versions have a known
  vulnerability, a use after free when an Arrow IPC file is read with pre-buffering
  (PYSEC-2026-113). An application that holds pyarrow at an older version raises it.
