"""The build backend of ooxml-core's sdist: maturin's, but it stops on a Linux older than the wheels.

There pip finds no wheel and takes the sdist, and maturin's backend, finding no cargo, downloads a
Rust toolchain and compiles the core for minutes, without a word.  So every hook that leads to a
wheel first checks the C library.  Making an sdist is harmless and is not checked; nor is a system
whose C library cannot be told (musl, macOS, Windows).
"""

from __future__ import annotations

import platform
import sys

import maturin
from maturin import build_sdist, get_requires_for_build_sdist

__all__ = ["build_editable", "build_sdist", "build_wheel", "get_requires_for_build_editable",
           "get_requires_for_build_sdist", "get_requires_for_build_wheel",
           "prepare_metadata_for_build_editable", "prepare_metadata_for_build_wheel"]

#: The oldest glibc the wheels run on: .github/workflows/rust-wheels.yml's `manylinux`
#: (tools/test_core_build_backend.py holds the two equal).
GLIBC = (2, 28)


def _check() -> None:
    """Stops where glibc is older than GLIBC, before anything is downloaded."""
    if sys.platform != "linux":
        return
    name, version = platform.libc_ver()
    try:
        found = tuple(int(part) for part in version.split(".")[:2])
    except ValueError:
        return
    if name == "glibc" and found < GLIBC:
        raise SystemExit(
            f"ooxml-core needs glibc {'.'.join(map(str, GLIBC))} or later, and this system has glibc {version}.\n"
            "The README (https://github.com/uvrt/ooxml#installing) tells which release is the last for older "
            "systems, and how to install it.")


def _checked(hook: str):
    def run(*args, **kwargs):
        _check()
        return getattr(maturin, hook)(*args, **kwargs)
    run.__name__ = hook
    return run


get_requires_for_build_wheel = _checked("get_requires_for_build_wheel")
prepare_metadata_for_build_wheel = _checked("prepare_metadata_for_build_wheel")
build_wheel = _checked("build_wheel")
get_requires_for_build_editable = _checked("get_requires_for_build_editable")
prepare_metadata_for_build_editable = _checked("prepare_metadata_for_build_editable")
build_editable = _checked("build_editable")
