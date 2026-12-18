# 方針の証拠型の実験（plan 0168）

生成する Rust バインディングに、操作ごとの証拠型を加える試作。実装が書いた方針の検査（`allow_B`）を通った証拠がないと、操作を適用できない。今のバインディング（bool 版）と比べ、`conform` が呼ばない入口に入れた故障をコンパイル時に検出できるかを測る。crate にも `.ideal` の文法にも入れていない。[plan](../../plans/0168-evidence-types.md)・[記録](../../iterations/0168-evidence-types.md)

```sh
cd evals/experiments/evidence-types
cargo run -- generate              # src/generated/ を書き直す
cargo test --locked                # 対照: 生成物が最新、正常版が両版とも conform で一致、正常な入口で不変条件が破れない
cargo run --locked -- measure <新しい run ID>   # evals/runs/<run ID>/ に manifest.json と result.json を書く
```

`measure` は、故障ごとに `cargo check --features <故障>` を `target/measure` で実行する。コンパイルが通った故障は、その build で `scenarios` を実行して入口の結果と状態を読む。既存の run ID には書かない。

| ファイル                | 中身                                                                                           |
| ----------------------- | ---------------------------------------------------------------------------------------------- |
| `src/generate.rs`       | 証拠の層の生成器。`Evidence<B>`・`Policy`・`Operations`・`check_B`・`Allowed`・driver          |
| `src/generated/`        | `idealis_model::bindings::rust` の出力と、証拠の層（`evidence_*.rs`）                          |
| `src/bool_version/`     | 今のバインディングに対する実装。別の入口 `bulk_read`・`switch`・`login_pair`・`lock_and_leave` |
| `src/evidence_version/` | 証拠の層に対する、同じ入口を持つ実装                                                           |
| `src/scenarios.rs`      | 故障が本当に故障かを見る固定の状態からの実行。検出の手段には数えない                           |
| `src/measure.rs`        | 計測と、plan の判断の基準の機械的な集計                                                        |

故障は `// FAULT-BEGIN <feature>` と `// FAULT-END <feature>` の間に置く。コンパイルエラーは、主な位置がこの範囲にあるときだけ検出に数える。`F3` と `F6` は const generic の `FAULT`（`4`、`1`・`2`、`3`）で、`conform` で検査する。`F1-direct`（フィールドを直接書き換える迂回）は型で防げない経路の参考で、plan の判断には数えない。
