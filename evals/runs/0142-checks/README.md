# 0142-checks

[plan 0142](../../plans/0142-compare-identity.md) の検査のうち、実装の木（4fd97b79d）で流したもの。`cargo` は crate ごとの target を使い、1 つずつ流した。終了コードは右の列。

| 検査 | 終了コード | 備考 |
| --- | ---: | --- |
| `cargo fmt --check`（rtlc） | 0 | |
| `cargo clippy --all-targets --locked -- -D warnings`（rtlc） | 0 | |
| `cargo test --locked --no-fail-fast`（rtlc） | 0 | 27 target、506 件（lib は 214 件でこの変更の 6 件を含む） |
| `cargo fmt --check`（rtla-compiler） | 0 | 測定に使った一時の example（commit しない）を target の外へ退避して流した。example を置いたままだと、その file だけに差分が出て 1 になる |
| `cargo clippy --all-targets --locked -- -D warnings`（rtla-compiler） | 0 | |
| `cargo test --locked --no-fail-fast`（rtla-compiler） | 0 | 39 target、304 件 |

## 未実行

この記録の時点で、次は流していない。結果を出す前に、iteration の「判断」へ数えない。

- `just rtlc-test`、`compiler-test`、`portable-test`、`safety-test`、`wasm-test`、`check`、`support-check`、`evaluate`、`replay-evaluation`。
- Criterion の元の 14 関数と、rtla-compiler の `quint_generated` の before / after。
- #165 の再現（`measure.ts`）の release の `idealis-core` による before / after。
