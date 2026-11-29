# 0129 Stage I green
Correction applied: safety_work.rs `let consumed: u64` (correction-0001). No other test text changed.
fmt --check (rtlc, idealis-core, idealis-check): 0. clippy --all-targets --locked -D warnings (rtlc, idealis-core, idealis-check; private target dirs target/0129-stage-i/<crate>): 0.
cargo test --all-targets --locked (same three crates, debug): 0.
just (default paths, mise exec): safety-test 0 (1841 pass), wasm-test 0, cache-test 0, frontier-safety-test 0, expansion-test 0, rquint-test 0, idealis-model-test 0, idealis-spec-test 0, testing-core-test 0, typecheck 0.
just work-width-release (capped.sh, RSS 8 GiB): 0. R6 3 passed (48.90 s; sequential 2^33, 4 workers, u32-max control), R7 1 passed (51.74 s).
Frozen: 17 whole-file digests equal; 4 mixed files test tails equal except the one-token correction.
