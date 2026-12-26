# memc

C/C++ memory visualizer backend built on top of `liblldb` (Rust + thin C++20 `cxx` bridge) with an `LD_PRELOAD` `malloc` interposition library stub.

## Demo

![memc demo](demo/memc_demo.gif)

- Full-resolution video: [demo/memc_demo.mp4](demo/memc_demo.mp4)
- Screenshots: [overview](demo/memc_demo_overview.png) · [hover highlight](demo/memc_demo_hover.png)

## Layout

- `memc/` — Main Rust crate (JSON-RPC backend, `memc-client` CLI REPL, `memc-ws` WebSocket bridge, build integration for C targets, and integration tests).
- `memc-lldb/` — Isolated LLDB communication crate (safe Rust wrapper over a thin C++20 `cxx` bridge to `liblldb`).
- `memc-protocol/` — Shared JSON-RPC wire types (compiled for both native Linux and `wasm32`).
- `memc-web/` — Leptos (Rust/WASM + Trunk) web frontend boilerplate.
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

## Web Frontend (Leptos + Trunk)

Start the WebSocket bridge in terminal 1 (spawns `memc` per client on `127.0.0.1:9001`):

```bash
cargo build && cargo run --bin memc-ws
```

Start the Leptos dev server in terminal 2 (`127.0.0.1:8080`, proxies `/ws` and `/api` to `memc-ws`):

```bash
cd memc-web && trunk serve
```

## Git Pre-Commit Formatting Hook

A pre-commit hook in `.githooks/pre-commit` automatically formats staged Rust (`rustfmt --edition 2024`) and C/C++ (`clang-format`) files before each commit. Enable it in a fresh clone with:

```bash
git config --local core.hooksPath .githooks
```

## AI Usage Disclosure

An AI coding assistant (Google Antigravity) was used during the initial prototyping phase of this repository (commits `70b3944` through `cad4438`). Its role was:

- **Scaffolding & tooling:** initial workspace structure, `cxx` FFI boilerplate, build scripts, `clangd`/formatting configuration, and the git pre-commit hook.
- **Plumbing & UI boilerplate:** the `memc-protocol` wire types, `memc-client` test REPL, `memc-ws` WebSocket bridge, test fixtures, and initial Leptos web UI views/styling (`memc-web`).
- **Reference & debugging:** looking up LLDB APIs, troubleshooting build/FFI/WASM issues, and profiling LLDB startup performance.

Architecture decisions, core LLDB/backend logic, and custom algorithms (such as the orthogonal pointer-arrow routing) were driven and written by the author.
