# Building

This tree is a standalone Rust workspace. The toolchain is pinned by
`rust-toolchain.toml` (Rust 1.99.1); with rustup installed, that version is
fetched automatically. The only network dependency is the crates.io registry.

## Requirements

- Rust with Cargo, at the version pinned in `rust-toolchain.toml`
- No other checkout, sibling repository or private path is needed

## Build and test

```bash
cargo build --release --locked
cargo test --locked
```

`--locked` is the point: the workspace ships a resolved `Cargo.lock`, so the
build uses the pinned versions rather than re-resolving them. If the lock file
needs updating, that is a change to this tree, not a side effect of building
it.

## Run the compiler

```bash
cargo run -p agentic-kernel-slice --bin kernel-build -- init starter-kernel
cargo run -p agentic-kernel-slice --bin kernel-build -- starter-kernel --check
```

The first command writes a starter kernel root — one module, a catalog that
names it, and a selection that compiles it. The second compiles that root and
validates the resulting bundle.

Edit `starter-kernel/modules/core.md` with your own text, then run `init`
again: the catalog digest is computed from the file on disk, so the catalog
follows your text instead of holding a stale value.

To compile a root other than the starter, name that directory in place of
`starter-kernel`. If no root is named on the command line, the compiler reads
the `PROJECTION_KERNEL_ROOT` environment variable.

## Write a bundle

```bash
cargo run -p agentic-kernel-slice --bin kernel-build -- starter-kernel \
  --out build/user-bundle.json
```

## What this tree does not do

The projection tool that produced this tree does not compile code, create a
repository, or publish anything. A build claim is only true when the command
above has actually run on the machine making the claim.
