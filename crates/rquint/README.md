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
Lists use Quint's zero-based indices and exclusive upper bounds. Map `set`
requires an existing key; use `put` to insert a new one. String values preserve
form feed, tab, line feed, carriage return, quote and backslash using TLA+
escapes. Unsupported characters are reported by code point rather than
emitted with a Rust-only escape. Unknown declarations, operators and names
are errors. See [SUPPORT.md](SUPPORT.md).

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
change TLC's choice order. A declaration that would shadow an export of
`Apalache` (for example, `Guess`) also keeps the standard output. A main
module named `Apalache` cannot request Apalache folds. Multiple distinct
projected payloads keep the original recursive choice rather than guessing
the last element.

Pass `q::inv` for the **compiled expression**,
including negation, or name individual invariant definitions in `Options`.
Choose the same deadlock policy and checker bounds as the original command.
Quint still checks the whole input. Direct qualified imports keep separate
namespaces; wildcard imports of the same module in the same qualified scope
share their definitions and variables, including a common qualified alias
reached through either side of a wildcard diamond. An imported wildcard variable remains
part of the state even when no selected definition reads it. The main module
may re-export a unique preceding `import M.*` with `export M.*`, even with a
documentation comment or a separate `import M as Other`.

A named import such as `import Shapes.weight` exposes only the selected
declaration. Its dependencies resolve in the declaring module. Named
value imports require a source module with no state variables.

A single main-module `import M(k = literal, ...).*` must supply every
prototype constant. Use a matching literal for `int`, `bool` or `str`, or a
set of matching literals for `Set[int]`, `Set[bool]` or `Set[str]`. For
example, `import Proto(ITEMS = Set(1, 2)).*` supplies `ITEMS: Set[int]`.
A set element type can also name an alias declared in the prototype
that directly denotes `int`, `bool` or `str`. Scalar constants still
require a direct annotation. Quint 0.33.1 represents
`-1` as a unary application, which the literal check rejects. Aliased,
nested, partial and multiple reachable instances are unsupported.
The main import graph may contain no other import or re-export of
the prototype. An unrelated module may import the prototype if it does
not mask its name. Distinct wildcard definitions
that would emit the same name are refused. A reached qualified import with a
partially referenced state vector is refused. The linker can omit the
state of a single qualified leaf when no main definition reads that state.
It also handles a shared leaf when a module imports a type by name
alongside a qualified import of the same leaf. In this case it checks
definitions in the main and intermediate modules, including unselected
definitions, for reads of the leaf's state. Other omitted imports must
be provably stateless, including their own imports. The linker rejects
module sources that an alias in another module might mask.
A direct `import M as M` preserves the binding. Init, step and invariant
names may be qualified, but must select definitions that take no
arguments. They can call parameterized definitions.
Entry-directed linking is opt-in. Alloy translation and the Quint CLI are unchanged.
