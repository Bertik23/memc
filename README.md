# memc

C/C++ memory visualizer backend built on top of `liblldb` (Rust + thin C++20 `cxx` bridge) with an `LD_PRELOAD` `malloc` interposition library stub.

## Layout

- `memc/` — Main Rust crate (CLI driver, library root, build integration for C targets, integration tests & C test fixture).
- `memc-lldb/` — Isolated LLDB communication crate (safe Rust wrapper over a thin C++20 `cxx` bridge to `liblldb`).
- `memc-alloc/` — C shared library stub (`libmemc_alloc.so`) built for `LD_PRELOAD` `malloc` interposition.

## Prerequisites

Install LLDB development headers and `liblldb.so`.

On Arch Linux:

```bash
sudo pacman -S lldb
```

If LLDB is installed in a non-standard location, you can override discovery via `LLDB_INCLUDE_DIR` and `LLDB_LIB_DIR`.

## Build, Test & Run

```bash
# Build both crates + libmemc_alloc.so + sample_target
cargo build

# Run unit and integration tests
cargo test

# Print memc and linked liblldb version
cargo run -- --version

# Launch the built sample C target with libmemc_alloc.so preloaded
cargo run -- --sample

# Launch an arbitrary target binary (with optional LD_PRELOAD)
cargo run -- [--preload /path/to/lib.so] /path/to/binary [args...]
```

## Git Pre-Commit Formatting Hook

A pre-commit hook in `.githooks/pre-commit` automatically formats staged Rust (`rustfmt --edition 2024`) and C/C++ (`clang-format`) files before each commit. Enable it in a fresh clone with:

```bash
git config --local core.hooksPath .githooks
```
