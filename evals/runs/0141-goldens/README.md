# 0141-goldens

[plan 0141](../../plans/0141-closed-constant-calls.md) の、期待値が変わったテストの確かめ方と結果（plan の r3 の 1〜3）。

## 方法

基準の評価器に、新しい表の動きを模擬する計数器を入れた写し（commit しない）を作った。閉じた引数なしの定義の要求のうち、新しい表なら hit になるもの（引数も capture もない frame の外の要求と、すでに表にある定義への要求）について、基準がその要求に払った work − 1 を足し、その要求の中の評価は数えない。検査ごとに「基準の work − 足した値」を出し、条件を外した commit の写しが出す work と比べた。

- rtlc と rtla-compiler の全テスト（1 thread）: 7,711 回の検査。
- fixture の 540 入力（`fixtures/nesting-chains/cases.json`・`cases-0075.json`・`fixtures/call-by-need/cases-0121.json`・`fixtures/call-depth/cases-0119.json`・`cases-0120.json`・`fixtures/set-operators/cases.json` と `sharing(60, true)`）を Rust frontend の v2 で、TS の契約テストと同じ bounds（maxDepth 100・maxStates 1000・maxWork 1,000,000）で流した。

## 結果

合わせて 8,251 回で一致した。一致しなかったのは次の 3 つで、どれも work の恒等式とは関係がない。

- `wide_batches_keep_budget_cuts_and_action_constraint_errors`: 並列の予算の切れ目で、状態と生成の数が実行ごとに変わる（記録の hit は 0 回、status と work の多重集合は一致）。
- `concurrent_callers_share_only_immutable_preparation`: 並行に呼ぶ検査の出力の順だけが違う（多重集合として一致）。
- sharing-work の予算の境界の 6 セル（maxWork を基準の work − 1 にしたもの）: 基準は bounded/work、修正後は complete。

位置の規則の commit について、記録が覆わない位置で評価し直した回数を同じ方法で数えると、全テストで 0 回だった。既存のテストの work は、条件を外した commit と同じ。

`safety_definition_tests.rs` の `v2_lazy_function_construction_is_paid_again_for_each_read` は `Arena` を直接使う単体テストで、検査の出力がない。根の文脈で評価される引数の中の `{1}`（call entry と要素 1 つで 2 work）が、2 回目以降の読み取りで hit になるので、読み取りごとに 1 減る（[6, 10, 14] → [6, 9, 12]）。

## 期待値を変えたテスト

| テスト | 修正前 → 修正後 | 省いた work |
| --- | --- | --- |
| `evaluation_stack.rs` の `call` 255 / `function` 62 / `binding` 231 / `value` 122 | 261 → 260、138 → 72、275 → 244、153 → 137 | 1、66、31、16 |
| `argument_forwarding_allocations.rs` と `operator-sharing-limits-test.ts` の転送の program | 12 → 9 | 3 |
| `call_by_need_sharing.rs` の確保の回数（work は 135 → 71） | 358 → 357、622 → 621 | 64（work） |
| `v2_lazy_function_construction_is_paid_again_for_each_read` | [6, 10, 14] → [6, 9, 12] | 読み取りごとに 1 |
| sharing-work（`call_by_need.rs`・`contract-test.ts`） | 2D + 8 → 2D + 7 | 1 |
| sharing-work-60（`operator_sharing.rs`・`operator-sharing-test.ts`） | 128 → 127 | 1 |
| `sharing(60, true)` の予算切れ（Wasm・ブラウザ） | 予算と bounded の work 127 → 126 | 1 |
| `fixtures/set-operators/cases.json` の 9 件の `rust-v2`（4 件は `ts-v2` も） | 16→13、10→9、17→13、10→9、10→9、16→13、26→19、16→13、16→13 | 3・1・4・1・1・3・7・3・3 |

TS frontend の経路の値は、`just safety-test` と `just wasm-test`（[0141-checks](../0141-checks/README.md)）で確かめた。
