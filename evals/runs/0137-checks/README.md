# 0137-checks

[plan 0137](../../plans/0137-temporary-allocations.md) の検査（実装の木、1 つずつ、`cargo` は crate ごとの target）。終了コードは右の列。

| 検査 | 終了コード | 備考 |
| --- | ---: | --- |
| `cargo fmt --check`（rtlc） | 0 | |
| `just rtlc-test`（fmt、`clippy --all-targets --locked -D warnings`、`test --all-targets`） | 101 | fmt と clippy は通った。`call_by_need_sharing` の `calls_without_arguments_or_captures_allocate_as_often_as_before` だけが失敗。`--no-fail-fast` で全 target を流し、ほかは全部通った |
| `just compiler-test` | 0 | |
| `just portable-test` | 101 | 先頭の依存 `rtlc-test` の同じ 1 件で止まる |
| `just safety-test` | 0 | |
| `just wasm-test` | 0 | |
| `just check` | 1 → 修正後に 0 | `style-check` が plan の表の整形を指摘した。`vp check --fix` で直した（表の幅だけ）。直したあとの再実行は 0 |
| `just support-check` | 0 | |
| `just evaluate` | 0 | |
| `just replay-evaluation` | 0 | |

失敗している既存のテスト 1 件は、この変更が `Vec` を要素数で 1 回に確保するようにしたので、固定していた確保の回数（引数のない呼び出し 32 個の集合で 364、64 個で 630）より少ない 358 と 622 になったため。work・状態・生成・status は同じ。テストの定数 `BEFORE_ALLOCATIONS_ARGUMENT_FREE` は、この iteration では変えていない（既存のテストは変えない、の条件）。持ち主の判断が要る。
