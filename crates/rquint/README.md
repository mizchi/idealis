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

By default the output uses only `Integers`, `Sequences`, `FiniteSets` and
`TLC`. Set folds take elements in `CHOOSE` order, like Apalache's TLC
definition of `ApaFoldSet`. Order-independent unions and single-result
constructor projections can avoid selecting a traversal order. Entry-directed variants use one injectively encoded record field
per constructor, so different constructors need not compare their payloads.
Flattened modules using only unit variants retain the `tag`/`value` layout.
`tuples(A, B, ...)` forms a flat Cartesian product (two or more factors).
Lists use Quint's zero-based indices and exclusive upper bounds. Unknown declarations,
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
from the chosen definitions. For long folds, `translate_entry_with_folds`
with `FoldOperators::Apalache` (example flag `--apalache-folds` before the
bundle) can emit `ApaFoldSet` and `ApaFoldSeqLeft` instead of local recursion.
The native checker implements these operators; running that output with TLC
requires the `Apalache` module on its module path. A string literal beginning
with `q_`, or equal to `Apalache`, `ApaFoldSet` or `ApaFoldSeqLeft`, keeps the
standard module unchanged: emitting an identifier with the same spelling can
change TLC's choice order. Multiple distinct projected payloads also keep the
original recursive choice rather than guessing the last element.

Pass `q::inv` for the **compiled expression**,
including negation, or name individual invariant definitions in `Options`.
Choose the same deadlock policy and checker bounds as the original command.
Quint still checks the whole input. Direct qualified imports keep separate
namespaces; wildcard imports of the same module in the same qualified scope
share their definitions and variables. An imported wildcard variable remains
part of the state even when no selected definition reads it. The main module
may re-export its own matching `import M.*` with `export M.*`.

A single main-module `import M(k = literal, ...).*` may supply all prototype
constants with integer, boolean or string literal IR nodes. Quint 0.33.1
represents `-1` as a unary application, not a literal node. Aliased, nested,
partial and multiple instances are not supported. Distinct wildcard definitions
that would emit the same name are refused. A reached qualified import with a
partially referenced state vector is refused. When the bundle contains only
main and a qualified leaf, and that leaf contributes no variables, the linker verifies this against **all** main
definitions, including unselected ones, before omitting its declared state. An
omitted import must be provably stateless, including its own imports. A
module source potentially masked by an alias from a different module is
refused rather than guessed. A direct `import M as M` does not itself change
that binding. Init, step and invariant names may be qualified, but must select
definitions that take no arguments. They can call parameterized definitions.
Entry-directed linking is opt-in. Alloy translation and the Quint CLI are unchanged.
