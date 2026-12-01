# 0137-red

[plan 0137](../../plans/0137-temporary-allocations.md) の Red。基準 af420a4de の木に、テスト `crates/rtlc/tests/temporary_allocations.rs` だけを足して実行した（`cargo test --locked --test temporary_allocations -- --test-threads 1`、debug、終了コード 101）。出力は `red.txt`。

- 確保の回数のテスト 8 件が、`allocations + saved <= allocations_before` の表明で失敗した。基準では確保の回数が before の定数と等しく、各 plan の削減数だけ減っていない（意図した理由）。
- work を before の定数と比べる表明は 8 件とも通った（`work must not change` は失敗していない）。panic・構文・型の失敗はない。
- 値・エラーの対照 2 件（`VariantTag` の拒否、順序づけの拒否と受理）は基準で通った。

| テスト | before の確保 | 期待する削減 |
| --- | ---: | ---: |
| `variant_tag_reads_the_key_without_listing_entries` | 187 | 128 |
| `ordering_sets_of_sets_collects_no_pairs` | 462 | 64 |
| `ordering_sets_of_tuples_collects_no_pairs` | 470 | 64 |
| `a_five_element_tuple_is_sized_once` | 569 | 256 |
| `a_five_element_set_is_sized_once` | 309 | 128 |
| `nested_bindings_copy_the_locals_once` | 295 | 64 |
| `a_function_with_one_bound_builds_no_key_vector` | 70 | 64 |
| `a_record_interns_field_names_without_copying` | 567 | 384 |
