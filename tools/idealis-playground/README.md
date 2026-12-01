# Idealis Language Playground

Use the Rust/Wasm engines from a browser. Each run executes in a Web Worker and can be stopped while it is running.

The result panel summarizes the verdict and shows counterexample states, Alloy relations, or parser details. Open **Raw JSON** for the full engine response.

- **rtla** checks a TLA+ module and its TLC configuration through the `idealis-core` Wasm checker. Edit the depth, state, and work limits to bound exploration. The default example finds a counterexample to `BelowThree`. Changing the invariant to `Nonnegative` completes exploration of all four reachable states. The parser modes also show JSON ASTs and diagnostics for modules, expressions, and TLC configs. [Supported syntax](../../crates/rtla/SUPPORT.md) · [Model checking support](../../docs/rust-frontend.md)
- **ralloy** executes a zero-based `run` or `check` command. The result includes the finite scope, search statistics, and any instance or counterexample. A temporal witness includes its trace and loop index. `unknown` indicates work-budget exhaustion. [Supported Alloy fragment](../../crates/ralloy/SUPPORT.md)

From the repository root, install the workspace dependencies and the Rust Wasm target once.

```sh
just install
rustup target add wasm32-unknown-unknown
just playground
```

Open the URL printed by the dev server. `just playground-build` emits a static bundle with the parser, model checker, and Alloy Wasm binaries under `tools/idealis-playground/dist/`. Serve the directory over HTTP.

```sh
just playground-test     # Vitest against the freshly built Wasm binaries
just wasm-test           # Includes the same playground tests
just playground-browser  # Playwright against the production bundle
```
