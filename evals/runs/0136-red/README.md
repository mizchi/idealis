# 0136-red

[plan 0136](../../plans/0136-let-values.md) の Red。af420a4de（origin/main）に、この iteration のテストだけを足した木で流した。実装は含まない。

## 条件

- 基準: af420a4de。テストの file を足した以外は同じ木。
- 実行: debug、各 crate の private な target dir。stack は `evaluation_stack` の既定（debug 8 MiB）。
- 絶対パスは placeholder（`<worktree>`、`<home>`）に置き換えた。

## 実行と結果

| 出力 | コマンド | 結果 |
| --- | --- | --- |
| `compiler.txt` | `cargo test --locked --manifest-path crates/rtla-compiler/Cargo.toml --test call_by_need` | 19 件中 11 件が通り 8 件が失敗（exit 101） |
| `rtlc-evaluation-stack.txt` | `cargo test --locked --manifest-path crates/rtlc/Cargo.toml --test evaluation_stack` | 21 件中 20 件が通り 1 件が失敗（exit 101） |
| `rtlc-allocations.txt` | `cargo test --locked --manifest-path crates/rtlc/Cargo.toml --test let_value_allocations` | 4 件中 3 件が通り 1 件が失敗（exit 101） |
| `ts-contract.txt` | `node --test dist/tests/call-by-need/contract-test.js dist/tests/call-by-need/expectations-test.js`（`just safety-build` の後） | 275 件中 211 件が通り 64 件が失敗 |

## 失敗の理由（意図した Red）

- `let_chains_that_read_a_parameter_cost_eight_work_per_level`、`let_chains_that_read_two_earlier_levels_are_evaluated_once_per_declaration`: 基準では `19 + 8D` で complete にならず、予算で bounded/work になる。
- `let_chain_references_cost_one_work_each`: W(2, 3) − W(2, 1) が 478（期待は 2）。
- `let_chains_in_an_action_body_stay_linear`、`let_chains_under_a_binder_stay_linear`: 段ごとの work の差が約 4.4 倍ずつ増える（`[752, 3392, 15104, 66560, 290816]`、`[156, 360, 816, 1824, 4032]`）。
- `v4_let_record_layers_cost_thirty_two_work_per_level`、`layers_next_to_the_nesting_limit_keep_their_work_formulas`: V4 の work が基準では 152 + 137(N − 1) と 3440（期待は 32N + 15 と 815）。
- `let_values_of_two_hundred_fifty_six_nodes_are_memoized`: 255 要素の集合を 2 回参照する LET が、基準では 1539 work（記録されない）。
- `a_recorded_let_succeeds_in_a_position_too_deep_to_evaluate_it`: 基準では深い位置の参照が `Safety evaluation nesting exceeds 256`。
- `a_recorded_let_reference_allocates_less_than_an_evaluated_one`: 基準の再評価は参照 1 回あたり確保 6 回で、期待（6 未満）を満たさない。
- TS の契約テスト: 4 経路（TS frontend → Wasm / native、Rust frontend → Wasm / native）すべてで、鎖・2 段前も読む形・V4 の work が基準と合わない。

## 通った対照（基準でも通る）

`let_controls_keep_their_work_and_responses`、`let_controls_keep_their_states_and_generated_counts`、`a_let_in_a_temporal_atom_keeps_its_states_and_generated_counts`、`let_chains_in_v1_keep_their_work`、`a_let_first_referenced_in_a_too_deep_position_keeps_its_refusal`、`let_captures_reach_the_nesting_limit_within_the_required_stack`、`a_missing_let_allocates_at_most_one_more_time_than_before`、`recording_many_lets_in_one_frame_grows_the_table_logarithmically`、`calls_without_captures_allocate_as_before`。

状態・生成の期待値は固定 TLC（1.7.4）で採取した。work を固定した対照の値は基準の出力である（記録しない入力なので、実装後も同じになるべき値）。
