# 0141-checks

[plan 0141](../../plans/0141-closed-constant-calls.md) の、時間を測らない検査。48d6b8833（PR #176 の head）で流した。足した kind の境界のテストは、その後に `evaluation_stack.rs` に置いて `cargo test --locked --test evaluation_stack`（26 件が通過）で流した。

| 検査 | 結果 |
| --- | --- |
| `just check` | 終了コード 0（style・typecheck・vitest 14 file 82 件・node 82 件） |
| `just support-check` | 終了コード 0 |
| `just portable-test` | 終了コード 0（rtlc・rtla・rtla-compiler・idealis-core の cargo test 935 件と clippy・fmt、node 34 件） |
| `just safety-test` | 終了コード 0（node 2,958 件。足した `closedCells` の 4 経路と、更新した TS・Wasm の期待値を含む） |
| `just wasm-test` | 終了コード 0（node 24 件、vitest 49 件。`sharing(60, true)` の予算 126 を含む） |
| `just go-test`（Go 1.25.14） | 終了コード 0 |
| `just evaluate`・`just replay-evaluation` | 終了コード 0 |
| rquint の `cargo test --all-targets --locked` | 32 件が通過 |
| idealis-model の `cargo test --all-targets --locked` | 101 件が通過 |
| Go の経路（[0141-go](../0141-go/README.md)） | 4 つの形で差が数に依らない |
| stack（[0141-stack](../0141-stack/README.md)）と Wasm の上端（[0141-wasm-ceiling](../0141-wasm-ceiling/README.md)） | 条件を満たす |

`just mutation` は、`packages/idealis/src` を変えていないので対象外。

時間の計測（Criterion、`time-0141.py`）のための release の `idealis-core` は、after（48d6b8833、sha256 `5d1ed102fff031ff4c4c66c20fcb9f490e0ed80df8093ee0d28932c5e5ae7eeb`）と before（50c703bae、sha256 `891ea1a11b67eb2e5882a92098f28d8cff3d92207b2408924d05b39f28228f21`）を build した。
