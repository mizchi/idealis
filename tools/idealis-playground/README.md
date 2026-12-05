# Idealis Language Playground

Use the Rust/Wasm engines from a browser. Each run executes in a Web Worker and can be stopped while it is running.

The result panel summarizes the verdict and shows counterexample states, Alloy relations, or parser details. Open **Raw JSON** for the full engine response.

Choose **Example** to load a source, its mode, and any settings. The note above the editor tells you what to look for and suggests an edit to try. **Reset example** reloads the selected preset.

1. Start with the **Counter** examples to compare an invariant violation, complete exploration, and a state limit.
2. Try **One-shot process** and **Stuttering** to compare a deadlock with a repeating liveness counterexample. Add weak fairness in the stuttering example and run it again.
3. Use **TLA+ syntax** to inspect a module, a Unicode expression, a syntax diagnostic, and a TLC config without running the model.
4. In **Alloy**, compare the same graph at different scopes and work budgets, then inspect the repeating trace in **Traffic light**.

- **rtla** checks a TLA+ module and its TLC configuration through the `idealis-core` Wasm checker. Edit the depth, state, and work limits to bound exploration. The default example finds a counterexample to `BelowThree`. Changing the invariant to `Nonnegative` completes exploration of all four reachable states. The parser modes also show JSON ASTs and diagnostics for modules, expressions, and TLC configs. [Supported syntax](../../crates/rtla/SUPPORT.md) · [Model checking support](../../docs/rust-frontend.md)
- **ralloy** executes a zero-based `run` or `check` command. The result includes the finite scope, search statistics, and any instance or counterexample. A temporal witness includes its trace and loop index. `unknown` indicates work-budget exhaustion. [Supported Alloy fragment](../../crates/ralloy/SUPPORT.md)
- **ralloy · Outline and lint** draws a dependency graph instead of running one command: commands (a check shares its node with the assertion it checks), the preds and funs they call in columns by call depth, and the signatures they use, with `one sig` atoms folded into their parent. Select a node to keep only what it depends on and what depends on it. Lint marks checks whose premise no structure satisfies (they hold without testing anything), premises the work budget left undecided, and unused assertions, signatures and fields. Try **Pixels · A check that tests nothing**. [Outline and lint rules](../../crates/ralloy/README.md#宣言の依存とlint)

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
