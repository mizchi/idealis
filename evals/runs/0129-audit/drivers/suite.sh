#!/bin/bash
W=<after>
E=$W/target/0129-eval
cd $W
J="mise exec -- just"
s() { n=$1; shift; $E/R.sh $n $W "$@"; }
s s-work-width-release $J work-width-release
s s-check $J check
s s-wasm-test $J wasm-test
s s-rtlc-test $J rtlc-test
s s-idealis-check-test $J idealis-check-test
s s-portable-test $J portable-test
s s-safety-test $J safety-test
s s-compiler-test $J compiler-test
s s-go-test env GOFLAGS=-buildvcs=false mise exec go@1.25.14 -- just go-test
s s-usable-test $J usable-test
s s-frontier-safety-test $J frontier-safety-test
s s-cache-test $J cache-test
s s-expansion-test $J expansion-test
s s-core-fmt mise exec -- cargo fmt --manifest-path crates/idealis-core/Cargo.toml -- --check
s s-core-clippy mise exec -- cargo clippy --all-targets --locked --manifest-path crates/idealis-core/Cargo.toml -- -D warnings
s s-rquint-test $J rquint-test
s s-idealis-model-test $J idealis-model-test
s s-idealis-spec-test $J idealis-spec-test
s s-testing-core-test $J testing-core-test
s s-support-check $J support-check
echo SUITE1-DONE > $E/suite1.done
