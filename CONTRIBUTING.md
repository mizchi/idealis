# Contributing to idealis

File an issue to discuss changes to the grammar or the public APIs. For a fix or a focused addition, open a pull request with a reproducible example and the checks you ran.

## Development

Install the current stable Rust toolchain, Node.js 24+, pnpm 12+, and [just](https://just.systems/). The workspace declares the exact pnpm version in `package.json`.

```sh
rustup target add wasm32-unknown-unknown wasm32-wasip1
just install
just check
just wasm-test
```

Use observable behavior in tests. For Rust crates, keep the crate's `SUPPORT.md` in sync with the change. Use Conventional Commits so release changes can be generated from the history. See [AGENTS.md](AGENTS.md) for checks by area and the [crate support index](docs/crate-checklists.md) for current capabilities.

## Release preparation

Run `just package` to build and verify distributable archives with isolated consumers. The [release guide](docs/releasing.md) describes local first publication, Trusted Publisher registration, and later tag releases.
