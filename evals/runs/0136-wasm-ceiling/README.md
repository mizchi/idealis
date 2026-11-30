# 0136-wasm-ceiling

[plan 0136](../../plans/0136-let-values.md) の Wasm の上端。`evals/experiments/call-by-need/wasm-ceiling-0121.ts` で、after の `idealis_core.wasm`（release）を node の 3 つの設定（既定、`--liftoff-only`、`--no-liftoff`）で動かし、各セル（`hop`・`hop-source`・19 の kind・`let-capture`）の受理される最大の大きさと、次の大きさの結果を `--complete-only --max-work=1000000` で探した（範囲 1〜2,000 と 1〜4,000）。

- 21 セルすべてで、受理される最大の大きさが `crates/rtlc/tests/evaluation_stack.rs` の境界（`hop` 125 段、`operator` 245、`call` 255、`let-capture` 127 など）と一致し、次の大きさが `error protocol: Safety evaluation nesting exceeds 256` の型付きの拒否だった。
- 3 つの設定で `RuntimeError` と `RangeError` は 0 件。3 つの設定の最大・次の大きさは同じ。
- 実装の上限は 256 なので、0119 の「上端の深さが 512 以上」の規則は、上限を上げた oracle の木が対象で、この木の受理は 256 で止まる（plan 0121 と同じ）。
- chromium の main thread と worker（`browser-ceiling-0121.ts`）は、この環境の自動化では流していない。
