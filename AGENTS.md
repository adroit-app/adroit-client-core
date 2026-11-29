# Adroit client core

The state every Adroit client shows and the rules it changes by, free of any
UI. Adroit Desktop and Adroit Web draw it.

## How it is built

- **Test first.** Red → green → refactor. Write the failing test before the
  code that makes it pass.
- **Each layer holds one thing.** Put a fact in the one layer that owns it,
  and nowhere else.

  | Layer | Holds |
  | --- | --- |
  | `docs/concept.md` | what this is and for whom |
  | `docs/adr/` | one decision and why it was made |
  | `docs/spec/` | the behaviour users and other components can rely on |
  | Tests | the details that pin the behaviour down: rules, boundaries, tables |
  | Code | how it is done |
  | Commits | why a change was made |
  | Comments | why it is not done another way |

  Before writing, fixing or reviewing a record, read `docs/adr/README.md`;
  before writing, fixing or reviewing a spec, read `docs/spec/README.md`.
  Follow their writing order.
- **Dependencies are current.** Before adding or bumping one, look up its
  latest release in the registry. Do not copy a version from memory or from
  another repository.
- **The contract is adroit-link.** What goes on the wire, and the data it
  carries, is defined in `adroit-app/adroit-link`, pinned by revision in
  `Cargo.toml`. When it is wrong or missing something, change it there, never
  with a local copy here.
- **No UI, no programs.** Nothing here draws, waits, reads a clock, or touches
  the network or a file outside tests. A client does that and reports back as
  a message.
- **It builds for the browser.** `just check-wasm` builds it for
  `wasm32-unknown-unknown`; a dependency that does not build there does not
  come in.
- **The references are written from the code.** `docs/spec/reference/` is
  written by `just references`; a test fails when it differs from the code.

## Quality gate

Run `just ci` before reporting a change as done. CI runs the same recipe.

## Layout

| Path | What lives there |
| --- | --- |
| `crates/client-core/` | the clients' state and the rules it changes by |
| `assets/file-icons/` | the icon tables the file tree's glyphs are built from |
| `assets/fonts/` | the font the glyph test checks the tables against |
| `docs/` | concept, ADRs, specs; `docs/spec/reference/` is written from the code |

## Language

- README, docs and commit messages: English
- Code comments, log and error messages: English

## Commits

Scoped Commits:

```
<scope>: <description>

<why this change is needed>
```

- The scope names where the change is, from the table below. Several scopes
  are joined with `, `; a change across the whole tree uses `treewide`.
- The description starts in lower case, has no trailing period, and stays
  within 72 characters.
- The body explains why. The code shows how; the tests show what.
- A release commit is `release: vX.Y.Z`.
- A breaking change says so in the body and carries a `BREAKING CHANGE:`
  trailer.

| Scope | Covers |
| --- | --- |
| `client-core` | `crates/client-core/`, `assets/` |
| `docs` | `docs/concept.md`, `README.md`, `AGENTS.md` |
| `adr` | `docs/adr/` |
| `spec` | `docs/spec/` |
| `ci` | `.github/` |
| `nix` | `flake.nix`, `flake.lock` |
| `tooling` | `justfile`, `rust-toolchain.toml`, `Cargo.toml`, `.cargo/`, `.envrc.sample`, `.gitattributes` |
| `deps` | dependency updates |

Add a row when a new area appears.
