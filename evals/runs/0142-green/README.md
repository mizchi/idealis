# 0142-green

[plan 0142](../../plans/0142-compare-identity.md) の Green。実装の木（4fd97b79d）で `cargo test --locked --lib -- safety_comparison_tests`（rtlc、debug）を実行した。終了コード 0、6 件が通った。出力は `green.txt`。

| テスト | 変更後 |
| --- | --- |
| `total_of_two_tuples_sharing_a_wide_component_visits_five_values` | 幅 16 と 1,024 で `total` 5、`comparable` 0 |
| `comparable_of_two_tuples_sharing_a_wide_component_visits_a_constant_number_of_values` | 幅 16 と 1,024 で `total` 4、`comparable` 5 |
| `building_a_set_of_tuples_sharing_a_wide_component_costs_the_same_at_any_width` | 幅 16 と 1,024 で等しい |
| `searching_tuples_sharing_a_wide_component_costs_the_same_at_any_width` | 値 40・41 とも、幅 16 と 1,024 で等しい |
| `an_identical_value_is_equal_and_comparable_to_itself`（対照） | 緑のまま |
| `a_difference_after_a_shared_component_is_still_ordered_and_refused`（対照） | 緑のまま |

## 部分適用の対照

plan の「部分適用の対照」。実装の木から、`total` だけ（`partial-total.txt`）、`comparable` だけ（`partial-comparable.txt`）に早期判定を残して流した（rtlc の lib、debug）。plan は「対応するテストだけが緑になる」と予測したが、結果は次のとおりで、この予測は半分しか当たらなかった（plan の追記 1）。

| 早期判定を入れた関数 | 緑 | 赤 |
| --- | --- | --- |
| `total` だけ | `total_of_two_tuples…`（5、0）、`searching_tuples…`（`contains` は `total` だけを数える） | `comparable_of_two_tuples…`（`total` 84、`comparable` 85）、`building_a_set…`（幅 16 が 728 と 595、幅 1,024 が 36,008 と 35,875） |
| `comparable` だけ | なし | 4 件すべて。`comparable_of_two_tuples…` は `comparable` が 5 に下がるが、`comparable` の中の `total` が共有の子を下るので `total` は 84 のまま |

`comparable` の中で `total` を呼ぶので、`comparable` の早期判定だけでは `total` の下りが残る。どちらの関数も、早期判定を外すと回数の表明のどれかが赤になる。
