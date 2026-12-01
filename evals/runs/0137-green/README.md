# 0137-green

[plan 0137](../../plans/0137-temporary-allocations.md) の Green。実装の木で `crates/rtlc/tests/temporary_allocations.rs` の 10 件がすべて通った。確保の回数は、各テストの program 1 回の `check`（debug、thread-local の数える allocator）。before は [0137-red-2](../0137-red-2/README.md)。

| テスト | before | after | 削減 | 期待する削減 |
| --- | ---: | ---: | ---: | ---: |
| `variant_tag_reads_the_key_without_listing_entries` | 187 | 59 | 128 | 128 以上 |
| `ordering_sets_of_sets_collects_no_pairs` | 462 | 396 | 66 | 64 以上 |
| `ordering_sets_of_tuples_collects_no_pairs` | 470 | 404 | 66 | 64 以上 |
| `a_five_element_tuple_is_sized_once` | 569 | 313 | 256 | 256 以上 |
| `a_five_element_set_is_sized_once` | 309 | 181 | 128 | 128 以上 |
| `nested_bindings_copy_the_locals_once` | 295 | 167 | 128 | 64 以上 |
| `a_function_with_one_bound_builds_no_key_vector` | 335 | 79 | 256 | 128 以上 |
| `a_record_interns_field_names_without_copying` | 567 | 186 | 381 | 381 以上 |

- 8 件とも work（71、210、210、709、709、388、261、456）は before と同じ。状態・生成・status も同じ。
- `ordering_sets_of_*` の 66 は、予測の 64 に集合の `members` の確保が 2 つ減った分が足されている。
- 既存のテストの結果は [0137-checks](../0137-checks/README.md)。
