//! The Python module `ooxml_core`: the Rust session's API (ooxml-python-session), one native
//! module for every package that drives it.
use pyo3::prelude::*;

/// With the feature `alloc-count` (the nightly budgets build only): every Rust allocation of
/// the module goes through a counting wrapper of the system allocator.
#[cfg(feature = "alloc-count")]
#[global_allocator]
static COUNTED: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

/// The module's Rust allocations since the process started (feature `alloc-count` only):
/// `(allocations, deallocations, reallocations, bytes allocated, bytes freed)`; a reallocation's
/// growth counts as allocated and its shrinking as freed, so allocated less freed is the bytes
/// live now.  Read from several threads the counters are each exact but not one snapshot.
#[cfg(feature = "alloc-count")]
#[pyfunction]
fn _alloc_stats() -> (usize, usize, usize, usize, usize) {
    let s = COUNTED.stats();
    (
        s.allocations,
        s.deallocations,
        s.reallocations,
        s.bytes_allocated,
        s.bytes_deallocated,
    )
}

// Free-threading safe: ooxml-python-session's classes are frozen, shared state behind Arc and locks.
#[pymodule(gil_used = false)]
fn ooxml_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
    #[cfg(feature = "alloc-count")]
    m.add_function(wrap_pyfunction!(_alloc_stats, m)?)?;
    ooxml_python_session::register(m)
}
