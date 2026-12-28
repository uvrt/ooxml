A toolbox warns once (`UserWarning`) when an application sets a field of `Limits` that nothing reads (`soft_deadline`, `block_tries`, `block_redo_cpu`, `snapshot_workers`, `render_cache_size`, `check_cache_size`, `font_cache_bytes`). The field is still accepted.

`render`'s `fast` is no longer in its definition: it promised approximate pixels, and images are exact. A call that gives it is still answered.
