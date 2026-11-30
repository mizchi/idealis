# 0136-paths

[plan 0136](../../plans/0136-let-values.md) の 4 経路と並列。

## 4 経路

`call-by-need-ts.txt`: `node --test dist/tests/call-by-need/contract-test.js dist/tests/call-by-need/expectations-test.js dist/tests/call-by-need/sweep-test.js`（`just safety-build` の後）。282 件が通り、失敗は 0 件。

- 経路は TS frontend → Wasm、TS frontend → native、Rust frontend の Wasm、Rust frontend の native の 4 つ。
- 追加した鎖と 2 段前も読む形のセル（`let-previous` の 1・2・4・6・8 段、`let-two-levels` の 2・4・6・10 段）は、4 経路すべてで work `19 + 8D` の予算で complete、1 小さい予算で bounded/work になり、経路間で work が一致した。TS frontend は入力を拒否しなかったので、入力を替えていない。
- V4 は `closedForm` の slope を 32 にして、4 経路で 32N + 15（V4 25 は 815）。V1・V2・V3・`sharing-work-k`・P・除外の入力は、期待値を変えずに通った。

## 並列

`parallel.jsonl`: 再現の入力（D=4、N=1,000）を `check-safety` と `check-safety-parallel`（workers 2 と 4）に流した（`evals/experiments/call-by-need/parallel-0136.py`）。3 つとも complete、5 状態・3,004 生成で、逐次と同じ。work は 3 つとも 140,154 だった（fork の分け方に依るので plan は比べないとしたが、この入力では同じだった）。
