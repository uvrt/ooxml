# ADR-017: a second wheel for free-threaded Python

**Decided.** `ooxml-core` is built as one abi3 wheel for every ordinary CPython it supports, and as a wheel of its own for
free-threaded CPython 3.15 (`cp315t`). Free-threaded Python is a supported target and is tested in CI
([`freethreading.yml`](../../../.github/workflows/freethreading.yml)). Which platforms get wheels is in
[Installing](../../../README.md#installing).

**Why.** An abi3 wheel does not load on 3.15t. Production runs CPython 3.15 and decided to move to 3.15t, with several
writers on one document (November 2026).

**Rules out.** Anything in the core that is safe only because the interpreter lock is held.
