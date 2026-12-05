# 0135-paths

Contract tests after the implementation (commit `perf(rtlc): reuse the head of a closed nullary function in function position`), run with `node --test dist/tests/call-by-need/contract-test.js` after `just safety-build`: 236 tests, 236 pass (`ts-contract.txt` keeps the new tests and the summary). The new tests are:

- the closed-head identity (work growth with the head size equal for 3 and 1 references), the exact work boundary (W complete, W - 1 `bounded/work`), on TS frontend to Wasm, TS frontend to native, Rust frontend Wasm and Rust frontend native, and the same W on the four paths;
- `Repro` N=100 (103 states, 301 generated) on the two Rust paths with the exact W boundary, W at most one twentieth of 12,624,582, and the same W on both paths.

`set_as_fun.txt` lists the 15 tests of `crates/rtla-compiler/tests/set_as_fun.rs`, including the parallel check of `Repro` N=100 with 2 and 4 workers (complete, 103 states, 301 generated, `max_work` 10,000,000).
