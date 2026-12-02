# 0142 値の全順序と比較可能性に同一参照の早期判定を入れる

[#165](https://github.com/mizchi/idealis/issues/165)の続きを、[plan](../plans/0142-compare-identity.md)に従って 50c703bae（origin/main）の上で変えた。`Arena::total` と `Arena::comparable`（`crates/rtlc/src/safety_values.rs`）の先頭に、`Arena::equal` と同じ `left == right` の早期判定を入れた。値・状態・生成・work・エラーの文言は変えていない。IR・wire・`contracts.ts`・両 frontend・v1 も変えていない。この記録の時点で、`just` の検査と Criterion、#165 の再現の release の `idealis-core` による測定は未実行である（下の「残り」）。

## 変えたもの

- `total` は左右が同じ `Scalar` のとき `Equal`、`comparable` は `Ok(())` を、rank の比較より前に返す。どの引数でも、元の関数と同じ値になる（plan の「同値の理由」）。`total`・`comparable` は `&self` で work を課金しないので、work は変わらない。
- テスト用の計数器 `comparisons`（`#[cfg(test)]`）を `safety_values.rs` に足し、`total` と `comparable` の入口で数える。通常の build では何もしない関数に置き換わる。#167 の `candidates` と同じ形。
- テストは新しい file `crates/rtlc/src/safety_comparison_tests.rs`（`lib.rs` に 2 行）。

## 証拠

- Red（[0142-red](../runs/0142-red/README.md)）: 回数のテスト 4 件が、呼び出し回数の表明で失敗した。幅 16 の共有の子を持つ 2 つの tuple の `total` が 85 回（期待 5）、`comparable` が `total` 228 回・`comparable` 85 回（期待 4・5）。返り値の表明は通り、対照 2 件は緑。
- Green（[0142-green](../runs/0142-green/README.md)）: 6 件が通り、回数は共有の子の幅 16 と 1,024 で同じになった。`total` だけ・`comparable` だけに早期判定を残した木では回数のテストが赤になることを確かめた（plan の予測は半分しか当たらず、追記した）。
- 既存の検査（[0142-checks](../runs/0142-checks/README.md)）: rtlc の `cargo test`（506 件）と rtla-compiler の `cargo test`（304 件）が通った。fmt と clippy も通った。既存のテスト・golden は変えていない。#167 の全探索 3 件と work の値の対照（`set_operators_charge_the_same_work_as_before`）は、変更しないまま緑。
- probe の時間（[0142-probe](../runs/0142-probe/README.md)、採否の証拠にしない）: #165 の再現は user CPU の中央値で 3.99 秒から 3.83 秒（0.96、状態 10,201・生成 20,201・work 97,505,757 は同じ）。手元の project が Quint から生成した 6 つのモデルでは、1 つが 84.95 秒から 76.55 秒（0.90、状態数の上限 30,000）、残りの 5 つは 0.96〜1.017。モデル B の 1.017 は揺れの範囲にある。各入力で status・states・generated・work は両側で同じだった。

## #158 との関係

[#158](https://github.com/mizchi/idealis/issues/158)は `equal` の走査を work に数える提案で、同一参照の早期判定を残す。この変更は `equal` に触れず、今の `total`・`comparable` は課金しないので、work は変わらない。#158 を `total`・`comparable` の走査にも広げるなら、`equal` と同じく同一参照の判定を課金の前に置けば、同じ参照を共有する値の比較は、課金の後も共有の子の幅に依らない。行は重ならない。

## 残り

- `just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check`・`support-check`・`evaluate`・`replay-evaluation`。
- Criterion の元の 14 関数（plan 0138 と同じ手順）と、rtla-compiler の `quint_generated` の before / after（3 回、10% を超える後退の有無）。
- #165 の再現（`evals/experiments/set-operators/measure.ts`）の release の `idealis-core` による before / after と TLC。probe は commit しない一時の driver で取ったので、採否は取り直した値で判断する。
- 手元の project のモデルは公開できないので、再現できる証拠は上の 2 つの測定に限る。共有の子を持つ公開の入力で差が出るかは、`quint_generated` の Criterion で見る。
