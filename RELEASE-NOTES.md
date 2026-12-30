# early-2026-12-30 — the early release

The first public release of this repository. It is small on purpose: one crate, one
binary, one job — compile a kernel root you wrote, and check that the bundle it
produces is valid.

**Source revision:** derived from `liber-cognitecti-harness` at `f7e4a9b5` (main,
2026-12-30). The derivation commit is recorded in the slice configuration
(`scripts/projection.vertical-slice.v1` → `source_provenance_commit`); the cockpit
re-derives and re-pins at the merge commit after this lands (T-ORCH-563.03, P9).

## What is here

- `agentic-kernel-slice` — one Rust crate: a library, plus the `kernel-build`
  binary.
- `kernel-build init <dir>` — write a starter kernel root (one module and its
  catalog) into `<dir>`.
- `kernel-build <dir> --check` — compile the root and validate the resulting
  bundle.
- Six composer modules: canonicalisation, contracts, validation, module
  interfaces, compilation and bundle validation.
- A pinned dependency closure — 22 registry packages in `Cargo.lock`, four of
  them published dependencies (`serde`, `serde_json`, `sha2`, `base64`) and the
  rest their transitive closure.
- `rust-toolchain.toml` — the toolchain pin (Rust 1.99.1). With `rustup`
  installed, that version is fetched for you.
- `.github/workflows/build.yml` — CI: format, build, test, and the starter-kernel
  round trip, on the same pinned toolchain.

## What is not here

- No other crates, services, applications or examples.
- **No behaviour test suite.** The crate ships zero tests: `cargo test`
  compiles it and runs zero tests. Treat this crate as a working starting point,
  not as a proven library.
- No network service, no daemon, no configuration file to install.

## Licences

- This repository is covered by one licence: the Hearth & Code Kernel License
  1.0 — see `LICENSE`. It ships byte for byte, as the sealed text.
- The licence statement was corrected on 2026-12-29: this is the project's own
  licence, and the earlier licence set and the attribution notice that
  travelled with it were never intended. Everything in the tree — the six
  derived composer modules and the content written for this distribution — is
  covered by that one licence now.
- `LICENSES.md` says in plain words what the licence asks of you and what it
  does not promise; `NOTICE` carries the attribution it requires.

## Verified for this release

Measured on Rust 1.99.1 (`x86_64-unknown-linux-gnu`), offline against the pinned
lock:

| command | result |
|---|---|
| `cargo build --release --locked` | succeeds |
| `cargo test --locked` | succeeds; 0 tests run |
| `cargo run -p agentic-kernel-slice --bin kernel-build -- init starter-kernel` | writes a starter root |
| `cargo run -p agentic-kernel-slice --bin kernel-build -- starter-kernel --check` | reports a valid bundle |
| `cargo install --path crates/agentic-kernel-slice --locked` | installs the `kernel-build` binary |

The install check was made into a scratch prefix, so nothing was written to a
personal `bin` directory.

`cargo install` prints a warning: three pinned versions — `serde 1.0.229`,
`serde_core 1.0.229` and `serde_derive 1.0.229` — have been yanked from
crates.io. The build works from the lock; a fresh resolve would pick a newer
patch release.

## How to read it

- `docs/BUILD.md` — how to build and test.
- `docs/INSTALL.md` — how to install the binary.
- `MANIFEST.json` — every file in this tree, with the origin of each derived
  file and the record of what was excluded from the source project.

Then: write your own kernel root, run `kernel-build init`, replace the starter
module, and run `kernel-build <dir> --check`.
