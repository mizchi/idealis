# 0136-faults

[plan 0136](../../plans/0136-let-values.md) の人工故障 F1〜F10。実装の `crates/rtlc/src/safety_expressions.rs` の写しに 1 つずつ植え、`call_by_need`（`crates/rtla-compiler/tests`）と `evaluation_stack`（`crates/rtlc/tests`）を debug で流した。植えた後は元の file に戻し、worktree には残していない。行の表の型は、この run の後に clippy の `box_collection` のため `Box<Vec<Row>>` から `Box<RowTable>`（`Vec<Row>` の newtype）に変えた。論理は同じで、検出したテストは最終の木でも通る（[0136-audit](../0136-audit/README.md)）。`Fn.diff` が植えた差分、`Fn.txt` が 2 つのコマンドの終了コードと失敗したテスト・期待と観測。

実装は、kernel の測定の後（plan の「後退したとき」の (A) と (B) を入れた後）の最終版。F7 と F10（key の作り方に依る故障）も、この最終版で流した。

| 故障 | 検出したテスト | 観測 |
| --- | --- | --- |
| F1 記録の場所を呼び出し側の frame にする | `let_chains_that_read_two_earlier_levels_are_evaluated_once_per_declaration` | 2 段前も読む形の work が `19 + 8D` にならない |
| F2 `bound` の値を key に入れない | `let_controls_keep_their_states_and_generated_counts`（`bound-capture`・`two-uses`）、`shared_value_exclusions_keep_the_meaning_of_the_specification`（`x-locals`） | `invariant-violation states=1 generated=1` |
| F3 hit を課金しない | 鎖の Red（`let_chains_that_read_a_parameter_cost_eight_work_per_level` ほか 4 件）と `a_recorded_let_succeeds_in_a_position_too_deep_to_evaluate_it` | work が 1 ずつ少ない |
| F4 next を読んだ評価を記録する | `let_controls_keep_their_work_and_responses`（`next-read`） | `states=2 generated=2`（期待は `states=3 generated=3`） |
| F5 prime の中でも記録を使う | `let_controls_keep_their_states_and_generated_counts`（`prime-inside-and-outside`） | `states=1 generated=1`（期待は `states=4 generated=4`） |
| F6 大きさの上限を外す | `let_controls_keep_their_work_and_responses`（`257-nodes`） | work 777（期待は 1545） |
| F7 転送をたどらず、capture の式の slot を key にする | `let_controls_keep_their_states_and_generated_counts`（`two-origins-one-place`） | `invariant-violation` |
| F8 `rekey` が要求した用途の記録だけを置き換える | `let_controls_keep_their_states_and_generated_counts`（`two-uses`） | i = 2 の `r = ...` が i = 1 の record を返し、`invariant-violation` |
| F9 `reuse` の条件を外す | `a_let_in_a_temporal_atom_keeps_its_states_and_generated_counts`、`let_controls_keep_their_states_and_generated_counts`（`primed-enabled`）、`let_controls_keep_their_work_and_responses`（`enabled`） | temporal は liveness の違反、`primed-enabled` は `states=1 generated=1`（期待は `states=3 generated=4`） |
| F10 `old` の値を key に入れない | `let_controls_keep_their_states_and_generated_counts`（`old-capture`） | `invariant-violation` |

F8 の植え方は、(定義, 用途) ごとの行に key を持たせたまま、`rekey` のときにもう 1 つの用途の行の key だけを新しい key に揃える（記録は残す）。定義ごとに 1 つの key を持つ形と同じ振る舞いになる。10 件すべてが、挙げたテストで検出された。見逃した故障はない。
