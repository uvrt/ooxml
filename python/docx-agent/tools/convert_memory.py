"""One document read as Markdown through ``docx_agent.convert`` (comments listed), in this
process: the reading's wall time, the characters it gave and the process's peak resident
memory.  The Python leg of the streamed reading's nightly memory benchmark
(crates/ooxml-word-model/tests/integration/stream_bench.rs runs it, each document in a
process of its own).

    python tools/convert_memory.py made-up.docx

Prints ``SECONDS s``, ``CHARS n`` and ``PEAK_KIB n``, one a line.
"""

from __future__ import annotations

import resource
import sys
import time

from docx_agent.convert import open_docx


def main(path: str) -> None:
    start = time.perf_counter()
    chars = 0
    with open_docx(path, comments=True) as doc:
        for chunk in doc.markdown():
            chars += len(chunk)
    seconds = time.perf_counter() - start
    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    if sys.platform == "darwin":  # bytes there, KiB on Linux
        peak //= 1024
    print(f"SECONDS {seconds:.3f}")
    print(f"CHARS {chars}")
    print(f"PEAK_KIB {peak}")


if __name__ == "__main__":
    main(sys.argv[1])
