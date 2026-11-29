#!/bin/bash
W=<after>
E=$W/target/0129-eval
cd $W
J="mise exec -- just"
s() { n=$1; shift; $E/R.sh $n $W "$@"; }
s t-check $J check
s t-compiler-test $J compiler-test
s t-portable-test $J portable-test
s t-usable-test $J usable-test
s t-frontier-safety-test $J frontier-safety-test
s t-cache-test $J cache-test
s t-expansion-test $J expansion-test
s t-core-fmt mise exec -- cargo fmt --manifest-path crates/idealis-core/Cargo.toml -- --check
s t-core-clippy mise exec -- cargo clippy --all-targets --locked --manifest-path crates/idealis-core/Cargo.toml -- -D warnings
s t-rquint-test $J rquint-test
s t-idealis-model-test $J idealis-model-test
s t-idealis-spec-test $J idealis-spec-test
s t-testing-core-test $J testing-core-test
s t-support-check $J support-check
s t-safety-eval $J safety-eval evals/runs/0129-safety
s t-safety-replay $J safety-replay evals/runs/0129-safety
s t-usable-eval $J usable-eval evals/runs/0129-usable
s t-usable-replay $J usable-replay evals/runs/0129-usable
s t-evaluate $J evaluate evals/runs/0129-evaluate
s t-replay-evaluation $J replay-evaluation evals/runs/0129-evaluate/witnesses.json
s t-eval-loop $J eval-loop evals/plans/0002-mixed-depth.json 0129-loop
s t-replay-loop $J replay-loop evals/runs/0129-loop-confirmation
s t-mutation $J mutation
s t-wasm-test $J wasm-test
s t-safety-test $J safety-test
echo SUITE2-DONE > $E/suite2.done
