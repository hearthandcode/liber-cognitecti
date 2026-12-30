# Installing

## From a checkout

```bash
git clone <your-remote>
cd <your-remote>
cargo build --release --locked
cargo install --path crates/agentic-kernel-slice --locked
```

`cargo install --path` builds the binary from this checkout and places it on
your `PATH`. The binary is named `kernel-build`.

## Without installing

Every command in [BUILD.md](BUILD.md) works without installing anything:

```bash
cargo run -p agentic-kernel-slice --bin kernel-build -- --help
```

## Requirements

- Rust with Cargo, at the version pinned in `rust-toolchain.toml`
- Nothing else: no sibling checkout, no private path, no environment variable
  beyond the optional `PROJECTION_KERNEL_ROOT`

## Check the install

```bash
kernel-build --help
cargo run -p agentic-kernel-slice --bin kernel-build -- init starter-kernel
cargo run -p agentic-kernel-slice --bin kernel-build -- starter-kernel --check
```

If the last command reports a valid bundle, the install is good.

## Licensing

Read [LICENSES.md](../LICENSES.md) before redistributing. The whole of this tree
is covered by one licence — the Hearth & Code Kernel License 1.0 — and it asks
for attribution.
