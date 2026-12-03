# rquint

Reads Quint's JSON IR (`quint compile --target json`) and writes standard
TLA+ with a TLC configuration, so rtlc (or TLC) checks Quint models without
Apalache or a JVM.

```rust
let ir = std::fs::read_to_string("Counter.json")?;
let translation = rquint::translate(
    &ir,
    &rquint::Options {
        invariants: vec!["safety".into()],
        ..rquint::Options::default()
    },
)?;
let program = idealis_core::compile_tla(&translation.source, &translation.config)?;
```

The output uses only `Integers`, `Sequences`, `FiniteSets` and `TLC`. Set
folds take elements in `CHOOSE` order, like Apalache's TLC definition of
`ApaFoldSet`; variants become `[tag |-> "Name", value |-> v]` records; Quint's
0-based list indices become TLA+'s 1-based ones. Unknown declarations,
operators and names are errors. See [SUPPORT.md](SUPPORT.md).

For entry-directed translation, pass the **bundle file** written by Quint,
not the single-module JSON printed to stdout:

```sh
quint compile Model.qnt --target json --flatten=false --main Model \
  --init init --step step --invariant 'not(bad)' --out bundle.json
cargo run --release --manifest-path crates/rquint/Cargo.toml --example emit_entry -- \
  bundle.json Model.tla Model.cfg q::init q::step check-deadlock q::inv
```

`rquint::translate_entry(&bundle, &options)` follows resolved references
from the chosen definitions. Pass `q::inv` for the **compiled expression**,
including negation, or name individual invariant definitions in `Options`.
Choose the same deadlock policy and checker bounds as the original command.
Quint still checks the whole input. Direct qualified imports are supported;
parameterized instances, wildcard imports and exports are not. The linker
shares a definition only within the same qualified import path. A reached
stateful import with a partially referenced state vector is refused. An
omitted import must be provably stateless, including its own imports. A
module source potentially masked by an alias from a different module is
refused rather than guessed. A direct `import M as M` does not itself change
that binding. Init, step and invariant names may be qualified, but must select
definitions that take no arguments. They can call parameterized definitions.
This API is opt-in; it does not change `translate`, `to_alloy` or Quint's CLI.
