# 0140-green

[plan 0140](../../plans/0140-call-arguments.md) の Green。実装の木（1e411f5db）で `cargo test --locked --test call_argument_allocations -- --test-threads 1`（debug）を実行した。終了コード 0、5 件が通った。出力は `green.txt`。

| テスト | 基準 | 変更後（1 回あたりの確保） | plan の予測 |
| --- | --- | --- | --- |
| `a_call_does_not_copy_its_argument_expressions` | 56 と 8 | 3 と 3 | 3 と 3 |
| `a_lazy_function_does_not_copy_its_body` | 24 と 8 | 7 と 7 | 7 と 7 |
| `a_call_frame_with_locals_allocates_three_times` | 8 | 3 | 3 |
| `a_call_frame_with_arguments_and_captures_allocates_three_times` | 9 | 3 | 3 |
| `a_call_frame_without_locals_allocates_twice` | 5 | 2 | 2 |

各 program の work（K = 64 と 128）は基準の値と同じ（同じテストの表明）。変更後の値は、表明の前に 1 回あたりの値を出力する一時的な版で読み、表明を変えた版は commit していない。
