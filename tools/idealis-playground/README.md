# Idealis Language Playground

Use the Rust/Wasm engines from a browser. Each run executes in a Web Worker and can be stopped while it is running.

- **rtla** parses TLA+ modules, expressions, and TLC configuration. The result is a JSON AST or a diagnostic with a source location. [Supported syntax](../../crates/rtla/SUPPORT.md)
- **ralloy** executes a zero-based `run` or `check` command. The result includes the finite scope, search statistics, and any instance or counterexample. A temporal witness includes its trace and loop index. `unknown` indicates work-budget exhaustion. [Supported Alloy fragment](../../crates/ralloy/SUPPORT.md)

From the repository root, install the workspace dependencies and the Rust Wasm target once.

```sh
just install
rustup target add wasm32-unknown-unknown
just playground
```

Open the URL printed by the dev server. `just playground-build` emits a static bundle, including both Wasm binaries, under `tools/idealis-playground/dist/`. Serve the directory over HTTP.

```sh
just playground-test     # Vitest against both freshly built Wasm binaries
just wasm-test           # Includes the same playground tests
just playground-browser  # Playwright against the production bundle
```
