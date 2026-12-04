# 0140-red

[plan 0140](../../plans/0140-call-arguments.md) の Red。基準 50c703bae の木に、plan とテスト `crates/rtlc/tests/call_argument_allocations.rs` だけを足した木（b1c43b422）で実行した（`cargo test --locked --test call_argument_allocations -- --test-threads 1`、debug、終了コード 101）。出力は `red.txt`。

- 5 件すべてが、確保の回数の表明で失敗した（意図した理由）。
- 各 program の work を基準の値と比べる表明は、5 件とも確保の表明より前にあり、通った（`work must not change` は失敗していない）。panic・構文・型の失敗はない。

| テスト | 基準の 1 回あたりの確保 | 表明 |
| --- | --- | --- |
| `a_call_does_not_copy_its_argument_expressions` | 56（引数が `Add` 8 段）と 8（`Bound`） | 等しい |
| `a_lazy_function_does_not_copy_its_body` | 24（body が `Add` 8 段）と 8（`Bound`） | 等しい |
| `a_call_frame_with_locals_allocates_three_times` | 8 | 3 以下 |
| `a_call_frame_with_arguments_and_captures_allocates_three_times` | 9 | 3 以下 |
| `a_call_frame_without_locals_allocates_twice` | 5 | 2 以下 |

値は plan の「観測」の表と同じ。
