# Eddy plugins

Novel-site extractors for [Eddy](https://github.com/eddy-dl/eddy),
written in Rust and compiled to WebAssembly. Eddy runs them in an
embedded wasmi interpreter: the plugin parses, Eddy fetches (through
its polite, bot-check-aware fetch layer). When a site changes its
markup, publish a new build here and Eddy updates on next launch —
no app release needed.

## Layout

- `<family>-core/` — the pure parser: HTML in, book/chapters out,
  behind a small synchronous `Fetch` trait. Shared by the app's
  built-in extractor and the WASM build.
- `<family>/` — the WASM entry crate: host imports
  `eddy_fetch_text` / `eddy_fetch_post` (module `env`), exports
  `alloc` / `dealloc` / `plugin_info` / `parse_book` / `parse_chapter`.
  Strings cross the boundary as (ptr, len) packed in a u64, JSON payloads.
- `dist/` — built plugins (`<id>.wasm`) plus `index.json`
  (`[{id, version, file, sha256}]`), which Eddy polls and verifies
  by checksum before swapping in a newer build.

Families: `madara` (the Madara WordPress theme, ~71 hosts),
`lightnovelwp` (Themesia, 29 hosts), `scribblehub`.

## Building a plugin

```
rustup target add wasm32-wasip1
cargo build --release --target wasm32-wasip1   # in <family>/
cp target/wasm32-wasip1/release/<family>_wasm.wasm dist/<family>.wasm
```

Then bump `version` and refresh `sha256` for the entry in
`dist/index.json`, commit, and push. Eddy picks it up on next launch.

Each wasm crate carries `.cargo/config.toml` with
`link-arg=--allow-undefined`, so the host functions become imports.
