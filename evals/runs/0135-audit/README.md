# 0135-audit

Audit record of the evaluation of iteration 0135 (plan `0135-nullary-function-memo`, sha256 bd6105fcc59bc3f03f8d8c93972e9514c3453be97af23dcc97ed22a9ba28a8e3 after the appended section 評価の途中で見つけた条件の変更; at the start dbde3e1add5659e94bf14af03ab578fe003fac7debfb00f5bdb1fd07b8f5239c, formatted to dd78ea70f202ecc11ffff8a019e7dfc83295e1dee2391be6af7fcb4621193a48 before the implementation). Base 258733c28. Host: Darwin arm64, Apple M5 Pro, 15 cores, 64 GiB, rustc 1.100.0, node 24.22.3, openjdk 21.0.11. Paths are replaced by placeholders.

Runs: `0135-red`, `0135-tlc`, `0135-repro`, `0135-faults`, `0135-paths`, `0135-evaluate`.

## Commands and exit codes

All ran one at a time on the implementation commit, except the formatting fix noted below. `gate-summary.txt` is the log of the second sequential pass.

| Command | Exit | Count |
| ------- | ---: | ----- |
| `cargo fmt --check` for rtlc, rtla-compiler, idealis-core | 0 | |
| `cargo clippy --all-targets --locked -- -D warnings` for idealis-core | 0 | |
| `just rtlc-test` (fmt, clippy, `cargo test --all-targets`) | 0 | 452 tests |
| `just compiler-test` | 0 | 284 tests |
| `just portable-test` | 0 | 844 Rust tests plus the portable node tests |
| `just safety-test` | 0 | 2,108 node tests |
| `just wasm-test` | 0 | 24 + 24 tests |
| `just check` | 0 | 1,400 files formatted, 0 errors and 2 warnings in 886 files, vitest 82, node:test 82 |
| `just support-check` | 0 | |
| `just evaluate evals/runs/0135-evaluate` | 0 | |
| `just replay-evaluation evals/runs/0135-evaluate/witnesses.json` | 0 | 6 schedules replayed |

First attempts that failed and were fixed: `just rtlc-test` and `just portable-test` exited 101 on `clippy::manual_is_multiple_of` in the new `closed_function_references` helper (`tests/stack_programs/mod.rs`, fixed to `is_multiple_of`); `just check` exited 1 on the formatting of the plan file (formatted in its own commit). Both were rerun in full.

`just mutation` was not run: the TS library sources under `packages/idealis/src` are unchanged, and the changed shared tests do not select mutation targets.

## Binaries

Release `idealis-core` before (base 258733c28): sha256 86d7e8827836d52cc38bc703928fcae6ede772f62b9138e3d781201b30a02e05. After (implementation commit): 372e184fb8795c31cf76d1435bc91455f5e31be5ecc520ce5a3707ed8ebf523d. After a local variable rename (`refactor(rtlc)` commit): fd5bc4fdf515b98e2778a32c28a578fd2debf70c3f07d6084767004e71300c14; `just rtlc-test` and `just compiler-test` were run again (exit 0) and the measurements repeated (`0135-repro/results-final-binary.jsonl`, identical work).

## Expectations that changed

`crates/rtlc/tests/evaluation_stack.rs`:

| Test | Before | After | Reference |
| ---- | -----: | ----: | --------- |
| `function_applications_reach_the_nesting_limit_within_the_required_stack` (`function`, 62 levels) | 138 | 88 | each definition body is `At(Function{k in {1} |-> call(next)}, 1)`; the key body `call(next)` is evaluated in function position at both state evaluations (generated 2), and the second evaluation reuses the head of the next definition |
| `nested_updates_reach_the_nesting_limit_within_the_required_stack` (`update`, 243 levels) | 291 | 260 | the root `At(call(0), 1)` references the first definition in function position; its value (a scalar after the `Update` chain) is recorded at the first state evaluation and reused at the second |

The accepted maximum (62 and 243 levels) and the refusal one level beyond (`Safety evaluation nesting exceeds 256`) are unchanged. With the head reuse switched off by a temporary environment check (not committed) the two tests return to 138 and 291, so the change comes from the reuse in function position and not from the classification of definitions with bindings.

No other existing test changed its expectation: the `rtlc` (452) and `rtla-compiler` (284) suites, the TS contract tests (236 for call-by-need) and the golden inventories pass without edits.
