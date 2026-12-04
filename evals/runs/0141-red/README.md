# 0141-red

[plan 0141](../../plans/0141-closed-constant-calls.md) の Red。テストの commit（8c3434606、基準 50c703bae にテストだけを足した木）で、足したテストを流した。位置の規則の 2 つのテストは、規則の commit で足す前に同じ木で流した。直したテストの欠陥は plan の r2 にある。

意図した理由で失敗したもの（`call_by_need.rs`、rtla-compiler）。閉じた定義と双子の work の差が、参照・状態・K の数とともに増える。

| テスト | 観測した差 |
| --- | --- |
| `closed_constants_in_operators_with_arguments_are_evaluated_once` | R = 1・2・8・32 で 17・33・129・513 |
| `closed_constants_at_the_action_root_are_evaluated_once` | 9・17・65・257 |
| `closed_constants_in_let_bodies_with_captures_are_evaluated_once` | 17・33・129・513 |
| `closed_constants_are_evaluated_once_across_states` | S = 1・4・16 で 9・33・129 |
| `closed_constants_of_two_hundred_fifty_six_nodes_are_evaluated_once` | 510・1,020・4,080・16,320 |
| `variant_constants_cost_what_string_constants_cost_per_reference` | K = 2・4・8 で 193・305・529 |

意図した理由で失敗したもの（`evaluation_stack.rs`、rtlc）。

- `closed_constants_are_reused_at_the_same_or_a_shallower_position`: 引数を持つ呼び出し側で、記録した位置の 2 回目の参照が 2 work（外側の定義の call entry と、内側の #156 の hit）。引数も capture もない呼び出し側は基準でも 1 work。
- `a_closed_constant_recorded_at_the_deepest_accepted_position_is_refused_one_level_deeper`: 引数も capture もない呼び出し側で、23 段で記録した定義を 24 段で参照すると complete（work 14）。新しく評価すると `Safety evaluation nesting exceeds 256`。
- `a_closed_constant_recorded_outside_recursion_is_refused_where_recursion_makes_it_too_deep`: 根で記録した定義を 10 段の再帰の底で参照すると complete。新しく評価すると bounded/evaluation。

対照（14 件）は基準で通った。
