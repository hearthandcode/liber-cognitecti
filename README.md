# Agentic Kernel Slice

This is a neutral, standalone kernel compiler and bundle validator. It accepts
an explicit user-supplied kernel root and has no default location.

## Build

```bash
cargo build --release --locked
cargo test --locked
```

The toolchain is pinned in `rust-toolchain.toml`; with rustup installed, that
version is fetched automatically.

The crate ships no behaviour tests: `cargo test` compiles it and runs zero tests.

## Documentation

- `docs/BUILD.md` — how to build and test.
- `docs/INSTALL.md` — how to install the binary.
- `LICENSES.md` — which licence covers what, and what is still open.
- `RELEASE-NOTES.md` — what this release contains, what was measured, and what
  it does not claim.

## Initialize a kernel root

```bash
cargo run -p agentic-kernel-slice --bin kernel-build -- init starter-kernel
```

`init` writes the starter module, the catalog that names it and the selection
that compiles it. The catalog carries the module's digest, computed from the
file on disk: edit `starter-kernel/modules/core.md`, run `init` again, and the
digest follows your text. An existing module is preserved; the generated
catalog and selection are rewritten to match it.

## Compile and validate a kernel root

```bash
cargo run -p agentic-kernel-slice --bin kernel-build -- starter-kernel --check
cargo run -p agentic-kernel-slice --bin kernel-build -- starter-kernel --out build/user-bundle.json
```

To compile another root, name that directory instead of `starter-kernel`. If no
positional root is supplied, the CLI requires `PROJECTION_KERNEL_ROOT`.

## Boundary

The package has no checkout, kernel home, sibling repository or private
path dependency. The generated workspace names only the declared package and
four published dependencies. Cargo.lock is the neutral registry closure copied
from the existing locked versions, not a full workspace lock. The source
modules and every cut are recorded in MANIFEST.json and the projection report.

A build claim is valid only when the recorded build command has actually run.
The projection tool itself does not compile code or create a repository.

## License

This tree ships under the Hearth & Code Kernel License 1.0. `LICENSE` is the
full text, byte for byte - not a summary of it. `LICENSES.md` says in plain
words what it covers and what it asks of you, and `NOTICE` carries the
attribution the licence requires. It is the only licence in this tree.

The licence statement was corrected on 2026-12-29: this is the project's own
licence, and the earlier licence set and the attribution notice that travelled
with it were never intended.
