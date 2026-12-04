# 0141-go

[plan 0141](../../plans/0141-closed-constant-calls.md) の Go の経路。`evals/experiments/call-depth/go` の probe（Go 1.25.14 で build、wazero）で、after（48d6b8833）の `idealis_core.wasm`（release、sha256 `f0ca06903be07f22c8d1d88c324cc363c5c9f42f913fd1214784f8374947ad1d`）に `evals/experiments/call-by-need/go-0141.ts` が作る `closedCells` の要求（`check-tla`、IR v2、maxDepth 100・maxStates 1000・maxWork 1,000,000）を流した。時間は測っていない。

- 4 つの形（operator・action の根・LET・状態をまたぐ形）のすべての数で、閉じた定義と双子（`C == 8`）の work の差が 9 で同じだった（`closed-cells.json`）。数に依らないので、Go の経路でも閉じた定義は 1 回だけ評価される。
- 同じ入力（operator の形、R = 1）を native の `idealis-core` に `check-tla` と、`compile-tla` の後の `check-safety` で流すと、閉じた定義 23・双子 14 で、どちらも差は 9 だった。Go の経路の値は native と同じ。
