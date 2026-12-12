# 0167: Quint の bundle を rquint で下ろして検査する `check-quint` 要求

[#253](https://github.com/mizchi/idealis/issues/253) の計画。Quint のモデルを idealis-core で検査するには、`quint verify --backend tlc` の経路で Apalache に TLA+ を書かせ、その TLA+ を `check-tla` に渡すしかなかった。この経路には JVM の起動と、Apalache が書く TLA+ の評価の重さがかかる。

## 測定（2026-12-12、手元の Mac、ed2e159d6）

手元のプロジェクトの Quint モデルで、`check-tla` に渡す TLA+ の出所だけを変えた。どちらの経路も同じ idealis-core。

| モデル | Apalache の TLA+                        | rquint の TLA+（Apalache の fold 演算子） | distinct / generated           |
| ------ | --------------------------------------- | ----------------------------------------- | ------------------------------ |
| A      | 360 s、work 11,006,658,896（2 workers） | 27.6 s、work 576,855,950（1 worker）      | 15,833 / 341,619（TLC と一致） |
| B      | 1951 s（2 workers）                     | 108 s（2 workers）                        | 1,646,589 / 20,284,438         |
| C      | 619 s（2 workers）                      | 262 s（2 workers）                        | 40,499 / 1,636,472             |
| D      | 42.2 s（2 workers）                     | 37.3 s（2 workers）                       | work 1.87e9 → 1.01e9           |

- 時間は、ほかの負荷と並んで走った目安。
- A の参考：TLC（Quint 同梱、2 workers）は 186 s。

**fold の出し方。** rquint の既定（fold をその場の `LET RECURSIVE` に展開）では、A は深さ 1 で `bounded`（`evaluation`）になった。rtlc は再帰演算子の中での入れ子の上限（`RECURSIVE_DEPTH_LIMIT`、128）でこの理由を返す。`FoldOperators::Apalache` で書いた `ApaFoldSet` / `ApaFoldSeqLeft` は rtla-compiler が組み込みで扱うので、最後まで進んだ（`crates/rquint/tests/fold_operators.rs` の `apalache_folds_do_not_spend_evaluation_depth_on_iteration` と同じ理由）。

## 変更

idealis-core の要求に `check-quint` を足す。

```json
{"kind":"check-quint","bundle":"<bundle>","init":"init","step":"step","invariants":["safety"],"checkDeadlock":true,"irVersion":2,"bounds":{...},"workers":2}
```

1. `bundle` は `quint compile --target json --flatten=false` が `--out` に書くファイルの中身。`init` / `step` / `invariants` は bundle の中の定義名（`q::init` などの Quint が足す名前も使える）。
2. `rquint::translate_entry_with_folds` に `FoldOperators::Apalache` で渡す。rquint は、モデルの名前が Apalache の export と衝突するときは自分で標準の fold に戻し、main module の名前が `Apalache` のときは拒否する。fold の選択は要求に出さない。
3. `checkDeadlock` は必須。設定の `CHECK_DEADLOCK TRUE` / `FALSE` に写す。省略時の既定を推測で決めない。
4. 下ろした source と設定を、`check-tla` と同じ `compile_tla_bundle` と探索（`workers` の扱いも同じ）に渡す。応答は `safety`。
5. rquint の拒否は `protocol` の error で、message は rquint の文言のまま返す。別の意味に写さない。
6. idealis-core は rquint に依存する。rquint から idealis-core への依存は dev-dependency だけなので、循環は dev に限られる。rquint は serde_json だけに依存する。idealis-core を含む lock file に rquint を足す。
7. パッケージの検査（`scripts/package.ts` と `scripts/package-test.ts`）に rquint の crate を足す。crates.io への公開（release workflow の crate 一覧）と release の添付物は変えない。

## 確認

`crates/idealis-core/tests/check_quint.rs`：

- 応答が、同じ bundle を rquint で下ろした TLA+ に対する `check-tla` の応答と一致する（完全・違反、workers なし・2）。
- 既定の fold では `bounded`（`evaluation`）になる入力で、`check-quint` は `complete` を返す。
- `checkDeadlock` の true / false が、設定の deadlock 方針として効く（止まるモデルで `deadlock` / `complete`）。
- rquint の拒否（存在しない定義、壊れた JSON）は rquint の文言の `protocol` error。
- `checkDeadlock` の省略と未知の field を拒否する。
- workers の範囲外は、`check-tla` と同じ error。
- `fixtures/quint-generated` の 6 モデル × 2 性質で、状態数・生成数・判定が `tlc-oracle.json`（TLC の記録）と一致する。bundle は Quint 0.33.1 の `quint compile --target json --flatten=false --main <M>` で作り、`tests/fixtures/quint-generated/` に置く。

人工故障（テストを変えずに実装だけを変え、検出されることを確かめた。commit しない）：

| 故障                       | 落ちたテスト                                |
| -------------------------- | ------------------------------------------- |
| fold を標準の再帰にする    | 応答の一致、fold の深さ                     |
| `checkDeadlock` を無視する | deadlock 方針                               |
| invariants を渡さない      | 応答の一致、deadlock 方針、拒否、TLC oracle |
| workers を無視する         | workers の範囲外                            |
| 拒否の文言を書き換える     | 拒否                                        |

## 範囲外

- Wasm での実行テスト。Wasm の build には含まれ、コード上は `workers` の指定を `check-tla` と同じく拒否するが、Wasm host の契約テストは足していない。
- `quint` CLI の呼び出し（bundle を作るのは呼び出し側）。
- temporal 性質。rquint が `temporal` 定義を拒否するので、拒否の error になる。
