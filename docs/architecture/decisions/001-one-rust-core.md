# ADR-001: one Rust core, called from threads

**Decided.** All document work runs in one Rust core, in the caller's process. Python calls it with the interpreter lock
released. The core starts no worker processes, and a call that must stop is stopped cooperatively.

**Why.**
- Four Python threads on one document used 3.9 of 4 logical CPUs with the lock released, against 1.23 with it held.
- Porting only the hot paths left an edit at 0.16 to 0.5 s on a 2,988-page document, and 24 writers at 5.2 GB.
- Free-threaded Python alone would leave the edit work in Python.
- Without processes nothing is passed between them, and a caller that may not start children, such as a daemonic Celery
  worker, needs no special case.

Measured in November 2026 on an Intel i7-6567U, before the core was built.

**Rules out.**
- Worker processes in the core, and document state passed between processes.
- Relying on the interpreter lock for safety.
- A loop over input that neither checks `Cancel` nor is bounded by the limits: nothing can kill it from outside.

**Does not rule out** the Python toolbox's runners (`WorkerPool`, `SubprocessPool`, `InProcess`, `ThreadRunner`,
`Toolbox(runner=...)`). They are public API: applications run their own Python tools through them.
