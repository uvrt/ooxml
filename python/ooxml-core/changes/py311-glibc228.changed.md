- **Python 3.11 or later and, on Linux, glibc 2.28 or later are required** (they were 3.10 and
  2.17). The wheels are `cp311-abi3-manylinux_2_28` and `cp315-cp315t-manylinux_2_28`, for
  x86_64 and aarch64.
- On Linux with an older glibc, building ooxml-core from its sdist stops with a message that says so. Before, pip
  downloaded a Rust toolchain and compiled the core there without saying so.
