#!/bin/bash
W=<after>
E=$W/target/0129-eval
B=$E/before
mise_exec="mise exec --"
$E/R.sh build-before-core $B $mise_exec cargo build --release --locked -j 8 --manifest-path crates/idealis-core/Cargo.toml
$E/R.sh build-before-wasm $B $mise_exec cargo build --release --locked -j 8 --lib --target wasm32-unknown-unknown --manifest-path crates/idealis-core/Cargo.toml
$E/R.sh build-before-bench $B $mise_exec cargo bench --no-run --locked -j 8 --manifest-path crates/rtlc/Cargo.toml --bench safety
$E/R.sh build-after-core $W $mise_exec cargo build --release --locked -j 8 --manifest-path crates/idealis-core/Cargo.toml
$E/R.sh build-after-wasm $W $mise_exec cargo build --release --locked -j 8 --lib --target wasm32-unknown-unknown --manifest-path crates/idealis-core/Cargo.toml
$E/R.sh build-after-bench $W $mise_exec cargo bench --no-run --locked -j 8 --manifest-path crates/rtlc/Cargo.toml --bench safety
echo BUILD1DONE > $E/build1.done
