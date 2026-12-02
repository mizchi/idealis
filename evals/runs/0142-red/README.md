# 0142-red

[plan 0142](../../plans/0142-compare-identity.md) の Red。基準 50c703bae の木に、plan とテスト `crates/rtlc/src/safety_comparison_tests.rs`、テスト用の計数器だけを足した木（54780a9d6）で `cargo test --locked --lib -- safety_comparison_tests`（rtlc、debug、終了コード 101）を実行した。出力は `red.txt`。

- 4 件が、呼び出し回数の表明で失敗した（意図した理由）。返り値の表明（`Less`、`Ok`、見つかる・見つからない）は、回数の表明より前にあり、通った。構文・型・panic の失敗はない。
- 2 件の対照（`an_identical_value_is_equal_and_comparable_to_itself`、`a_difference_after_a_shared_component_is_still_ordered_and_refused`）は基準で緑。

| テスト | 基準の観測（幅 16） | 期待 |
| --- | --- | --- |
| `total_of_two_tuples_sharing_a_wide_component_visits_five_values` | `total` 85、`comparable` 0 | 5、0 |
| `comparable_of_two_tuples_sharing_a_wide_component_visits_a_constant_number_of_values` | `total` 228、`comparable` 85 | 4、5 |
| `building_a_set_of_tuples_sharing_a_wide_component_costs_the_same_at_any_width` | 幅 1,024 が 243,880 と 35,875、幅 16 が 3,976 と 595 | 幅によらず等しい |
| `searching_tuples_sharing_a_wide_component_costs_the_same_at_any_width` | 値 40 の `total` が幅 1,024 で 15,375、幅 16 で 255 | 幅によらず等しい |

値は plan の「比較の回数」の表と同じ。1 つ目と 2 つ目のテストの幅 1,024 の値（1 つ目は `total` 5,125、2 つ目は `total` 14,340 と `comparable` 5,125）は、幅に比例する構造から数えた値で、表明が幅 16 で先に失敗するので、この出力には出ない。
