# 0141-wasm-ceiling

[plan 0141](../../plans/0141-closed-constant-calls.md) の Wasm の上端。`evals/experiments/call-by-need/wasm-ceiling-0121.ts` で、after（48d6b8833）の `idealis_core.wasm`（release、sha256 `f0ca06903be07f22c8d1d88c324cc363c5c9f42f913fd1214784f8374947ad1d`）を node 24 の 3 つの設定（既定、`--liftoff-only`、`--no-liftoff`）で動かし、各セル（`hop`・`hop-source`・21 の kind）の受理される最大の大きさと、次の大きさの結果を `--complete-only --max-work=1000000` で探した（範囲 1〜2,000 と 1〜4,000）。時間は測っていない。

- 23 セルすべてで、受理される最大の大きさが `crates/rtlc/tests/evaluation_stack.rs` の境界と一致し、次の大きさが `error protocol: Safety evaluation nesting exceeds 256` の型付きの拒否だった。足した kind は `closed-operator` 125 / 126、`closed-alternating` 84 / 85。
- 3 つの設定で `RuntimeError` と `RangeError` は 0 件。3 つの設定の最大・次の大きさは同じ。
- chromium の main thread と worker（`browser-ceiling-0121.ts`）は、この環境の自動化では流していない。
