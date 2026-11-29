# Adroit client core

The state every Adroit client shows and the rules it changes by — windows,
the tree, the console's conversation, the prompt, overlays and the keys —
free of any UI. Adroit Desktop and Adroit Web draw it.

```rust
use adroit_client_core::conversation::Conversation;
use adroit_protocol::SessionEvent;

let mut conversation = Conversation::default();
for event in events {
    conversation.apply(&event);
}
// conversation.parts() is what the console draws, and what its motions move over.
```

## Install

A library for Adroit's own clients. Depend on a pinned revision or a tagged
release:

```toml
adroit-client-core = { git = "https://github.com/adroit-app/adroit-client-core", tag = "v0.1.0" }
```

It builds for `wasm32-unknown-unknown` too. Such a build sets
`--cfg getrandom_backend="wasm_js"`, as `.cargo/config.toml` does here.

## Development

Enter the development shell with `nix develop` (or copy `.envrc.sample` to
`.envrc` and `direnv allow`), then:

```sh
just fmt          # format every source
just references   # write docs/spec/reference/ from the code
just ci           # everything CI runs: format check, lint, tests, the wasm build
```

The design lives in [docs/concept.md](docs/concept.md), the decisions behind it
in [docs/adr/](docs/adr/), and the behaviour it promises in
[docs/spec/](docs/spec/).

## License

MIT. See [LICENSE](LICENSE). The bundled font and icon tables under
`assets/` keep their own licenses, beside them.
