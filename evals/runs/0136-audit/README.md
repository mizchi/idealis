# 0136-audit

[plan 0136](../../plans/0136-let-values.md) の終了前の検査と、期待値を変えたテスト。

## 検査の終了コード

実装の最終の木で、`just` の recipe は重い実行の枠を取って 1 つずつ流した。

| コマンド | 終了コード |
| --- | ---: |
| `cargo fmt --check`（rtlc・rtla-compiler・idealis-core） | 0 |
| `cargo clippy --all-targets --locked -- -D warnings`（idealis-core。rtlc と rtla-compiler は `just rtlc-test` と `just compiler-test` の中） | 0 |
| `just rtlc-test` | 0 |
| `just compiler-test` | 0 |
| `just portable-test`（`portable-build`・`rtla-test`・`compiler-test`・`rtlc-test` を含む） | 0 |
| `just safety-test` | 0 |
| `just wasm-test` | 0 |
| `just check` | 0（最初の実行は、iteration の文書の書式で 1。`vp check --fix` の後で 0） |
| `just support-check` | 0 |
| `just evaluate` | 0 |
| `just replay-evaluation` | 0 |
| `cargo test --release`（`evaluation_stack`・`parallel_stack`・`let_value_allocations`） | 0 |

最初の `just rtlc-test` は、clippy の `box_collection`（`RefCell<Option<Box<Vec<Row>>>>`）で 101 になり、行の表の型を `Box<RowTable>`（`Vec<Row>` の newtype）に直した。配置・確保は同じで、判定と表の操作の論理は変わらない。人工故障と Criterion は、この型の変更の前の木（`Box<Vec<Row>>`）で流した。`call_by_need.rs` の使われなくなった `compiled` の wrapper も、clippy で見つかって消した（別の commit）。

TS のライブラリの source（`packages/idealis/src`）は変えていないので `just mutation` は対象外。

## 期待値を変えたテスト

すべて、capture を持つ引数なしの LET を 2 回以上参照する入力の work だけ。状態・生成・値・エラーの文言・上端の段数が変わった行はない。

| テスト | 変更 | 参照の IR |
| --- | --- | --- |
| `crates/rtla-compiler/tests/call_by_need.rs` `v4_let_record_layers_cost_thirty_two_work_per_level` | `152 + 137(N − 1)` から `32N + 15`（N = 1〜6） | `Step(r)` の LET `s` は capture 1 つ（`r`）を持ち、`call#s([cap r])` を本体が 6 回読む |
| 同 `layers_next_to_the_nesting_limit_keep_their_work_formulas` の V4 25 | 3,440 から 815 | 同上 |
| `evals/experiments/call-by-need/sources.ts` の `closedForm`・`layerCells` の V4 | slope 137 から 32、V4 1〜5 は 47・79・111・143・175 | 同上 |
| `tests/call-by-need/expectations-test.ts` の V4 の式 | `[47, 79, 111, 143, 175, 207]` | 同上 |
| `tests/call-by-need/contract-test.ts` | V4 の 4 経路（1〜5 と境界の 6・25）が新しい work を期待する（`sources.ts` から導く） | 同上 |

そのほかの Rust と TS のテスト・golden・`fixtures/**` は、期待値を変えずに通った（`just safety-test` と `just rtlc-test`・`just compiler-test`・`just portable-test` が 0）。足したテスト・入力: `let_*`・対照（`call_by_need.rs`）、`let_value_allocations.rs`、`evaluation_stack.rs` の 3 件と `stack_programs/mod.rs` の 4 つの kind（`let-capture`・`let-hit-shallow-first`・`let-hit-deep-first`・`let-single`）、`sources.ts` の `letChain` と `letCells`、`bench-inputs-0136.py`、`parallel-0136.py`。
