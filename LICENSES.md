# Licences

This tree carries one licence file. Read it for the material it covers.

| File | What it covers |
|---|---|
| `LICENSE` | The Hearth & Code Kernel License 1.0 — the whole of this tree: the six derived compiler and validator source modules, the generated workspace manifest, the generated library and CLI, the generated documentation and the CI definition. |
| `NOTICE` | The attribution the licence asks for, what the projection changed, and the scope and non-claims of this tree. |

## Why one licence

Everything in this tree is covered by the same licence, and it is the licence
that ships beside it: `LICENSE` is the sealed text, byte for byte — not a
summary of it, not a transformed copy of it. There is no second licence file
in the tree, and the only attribution that travels with it is the one the
licence asks for.

## What the licence asks of you

The licence is source-available rather than OSI-approved, and it is not a
warranty. Its authoritative text lives at
<https://hearthandcode.dev/kernel/license/>, and the house's own materials
live at <https://hearthandcode.dev/kernel/>. In plain terms the licence asks
three things of anyone who redistributes the work, or of anyone who builds a
system that incorporates it:

- **Attribution.** Give the credit named in `NOTICE`, link to the licence, and
  state what you changed.
- **Openness.** A system that incorporates the work is itself open source.
- **No warranty.** The work is offered as it stands, without warranty of any
  kind.

`LICENSE` is the authority for these terms. This page is a plain-language
reading of them; where the two differ, `LICENSE` governs.

## Third-party dependencies

The published dependencies this tree uses are distributed under their own
terms by their own authors, and are not relicensed here. The exact resolved
versions are pinned in `Cargo.lock`.

## Tracing the tree

The projection that produced this tree records the source path and digest of
every shipped file in `MANIFEST.json`, so any part of it can be traced back to
what it came from.
