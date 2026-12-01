# 0137-red-2

[0137-red](../0137-red/README.md) の後に、テストを 2 件直して取り直した Red。基準 af420a4de の木にテスト `crates/rtlc/tests/temporary_allocations.rs` だけを足して実行した（`cargo test --locked --test temporary_allocations -- --test-threads 1`、debug、終了コード 101）。出力は `red.txt`。

直した点は plan 0137 の末尾の追記を参照。

- `a_function_with_one_bound_builds_no_key_vector`: 前の版は `DOMAIN` の中の関数を評価しない経路（遅延）を通り、基準でも削減の余地がなかった。2 つの関数を比べる式に変えた。before は確保 335、work 261、期待する削減は 128。
- `a_record_interns_field_names_without_copying`: 新しいフィールド名の最初の 1 回は、複製した文字列がそのまま格納されるので削減がない。期待する削減を 384 から 381（= 384 − 異なる名前 3）にした。

8 件の確保のテストが、確保の回数の表明で失敗した。work の表明は通った。値・エラーの対照 2 件は基準で通った。

| テスト | before の確保 | 期待する削減 |
| --- | ---: | ---: |
| `variant_tag_reads_the_key_without_listing_entries` | 187 | 128 |
| `ordering_sets_of_sets_collects_no_pairs` | 462 | 64 |
| `ordering_sets_of_tuples_collects_no_pairs` | 470 | 64 |
| `a_five_element_tuple_is_sized_once` | 569 | 256 |
| `a_five_element_set_is_sized_once` | 309 | 128 |
| `nested_bindings_copy_the_locals_once` | 295 | 64 |
| `a_function_with_one_bound_builds_no_key_vector` | 335 | 128 |
| `a_record_interns_field_names_without_copying` | 567 | 381 |
