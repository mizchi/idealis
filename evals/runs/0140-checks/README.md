# 0140-checks

[plan 0140](../../plans/0140-call-arguments.md) の検査（実装の木 1e411f5db、1 つずつ、`cargo` は crate ごとの target）。終了コードは右の列。

| 検査 | 終了コード | 備考 |
| --- | ---: | --- |
| `cargo fmt --check`（rtlc） | 0 | |
| `cargo clippy --all-targets --locked -- -D warnings`（rtlc） | 0 | |
| `cargo test --all-targets --locked --no-fail-fast`（rtlc） | 0 | 28 target、505 件。`let_value_allocations.rs` の定数を変えた後（plan の追記）。変える前は `calls_without_captures_allocate_as_before` だけが 506 と 508 の差で失敗した |
| `just portable-test`（`rtlc-test`・`rtla-test`・`compiler-test`・`idealis-core` の test を含む） | 0 | |
| `just safety-test` | 0 | |
| `just wasm-test` | 0 | |
| `just check` | 0 | 記録の file を足した後にもう一度流して 0 |
| `just support-check` | 0 | 同上 |
| `just evaluate` | 0 | |
| `just replay-evaluation` | 0 | |
