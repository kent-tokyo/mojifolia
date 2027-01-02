# Contributing

Issues and pull requests are welcome in English or Japanese. Do not attach pages
that contain personal or confidential data, or that you may not redistribute.

## Build and test

You need Rust 1.94 or later. Tests with real models also need `curl` for the
download.

```sh
cargo test --workspace                                # no models needed
cargo run --release -- fetch-models models/local.toml models/local-v6.toml
cargo test --release --workspace --all-features -- --include-ignored   # with real models
```

CI also runs these:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo check --no-default-features
cargo check --no-default-features --features inference
```

The npm package in `web/` has its own workflow. It needs the
`wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.132:

```sh
cargo run --manifest-path tools/xtask/Cargo.toml -- web
node --test web/tests/web.test.mjs
```

The C, Python and MCP interfaces in `bindings/` are a workspace of their own,
checked by the `bindings` workflow:

```sh
cd bindings && cargo test --release && c/tests/run.sh
```

The `mcpb` workflow builds the bundles of the MCP server for macOS, Windows and
Linux, when the packaging changes or when started by hand. It publishes nothing.
For a release, start it on the tag and attach its files to the GitHub release.
To repeat it on your system:

```sh
cargo run --manifest-path tools/xtask/Cargo.toml -- mcpb
cargo run --manifest-path tools/xtask/Cargo.toml -- check-mcpb out/*.mcpb
```

The `coverage` workflow measures test coverage after a merge and sends it to
Codecov. It does not run on ordinary pull requests.

CI does not run for changes to Markdown files only. The Rust examples in
`README.md` are compiled by `cargo test --doc`, so run that after editing them.

## Rules for changes

- mojifolia is [pure Rust](docs/design.md#pure-rust). Write features in Rust, also
  when they are meant for Python, and do not add a dependency that builds or links
  C or C++. `tests/pure_rust.rs` checks this. Python is fine in `scripts/` for
  drawing test pages and measuring.
- Read the decisions in [docs/design.md](docs/design.md) first. In particular,
  recognized text is not corrected and failed lines are not hidden.
- For changes to recognition or layout, give numbers from before and after. See
  [docs/benchmarks.md](docs/benchmarks.md). Choose settings on `dev` pages only.
- Test images must be drawn by a script in `scripts/`, or be free to
  redistribute. Do not add models or fonts.
- A change to the JSON output needs a new `SCHEMA_VERSION` and an update of
  [docs/json.md](docs/json.md).

## Documentation

- English is the reference. `README.md` holds no Japanese text. When you change
  it, change `README.ja.md` too.
- crates.io shows `README.md` without the other files, so links in it must be
  absolute.
- Add user-visible changes to [CHANGELOG.md](CHANGELOG.md).
- When you add a kind of form or extend one, update
  [docs/supported-forms.md](docs/supported-forms.md) and the table in
  `README.ja.md`. Say what it was tested on.
- Files in `docs/history/` are old records. Do not update them.

## License

Contributions are licensed under MIT OR Apache-2.0, like the project.
