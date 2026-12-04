# 0142-checks

[plan 0142](../../plans/0142-compare-identity.md) の検査。最後の commit（a85893b7f）の木で、1 つずつ流した。`cargo` は crate ごとの target を使い、`just` は作業ディレクトリで流した。終了コードは右の列。測定に使った一時の example（commit しない）は、作業ディレクトリから退避して流した。

| 検査 | 終了コード | 備考 |
| --- | ---: | --- |
| `cargo fmt --check`（rtlc） | 0 | |
| `cargo clippy --all-targets --locked -- -D warnings`（rtlc） | 0 | |
| `cargo test --locked --no-fail-fast`（rtlc） | 0 | 27 target、506 件（lib は 214 件でこの変更の 6 件を含む） |
| `cargo test --locked --release --lib`（rtlc） | 0 | 208 件。`debug_assertions` のない build では計数器のテスト 6 件が対象から外れる |
| `just rtlc-test` | 0 | fmt・clippy・`cargo test --all-targets`、506 件 |
| `just compiler-test` | 0 | 43 target、304 件 |
| `just portable-test` | 0 | cargo 918 件（99 target）と node 34 件 |
| `just safety-test` | 0 | 2,938 件 |
| `just wasm-test` | 0 | node 24 件、vitest 49 件 |
| `just support-check` | 0 | |
| `just evaluate` | 0 | |
| `just replay-evaluation` | 0 | |
| `just check` | 0 | 記録の file を足した後の木で流した（下の備考） |

## 備考

- 最初の版（8fa6da694）でも、`just` の 9 つ（上の表と `check`）と `cargo test`・clippy・fmt が通った。その後、Criterion の結果で早期判定の場所と計数器の条件を直したので（plan の追記）、最後の commit でもう一度流した。
- `just check` は、この記録の file（markdown、tsv、json）を `pnpm exec vp check --fix` で整形した後の木で流した。
- 流していない: TLC（java）の測定。
