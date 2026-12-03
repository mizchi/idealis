# 0142 値の全順序と比較可能性に同一参照の早期判定を入れる

[#165](https://github.com/mizchi/idealis/issues/165)の続きを、[plan](../plans/0142-compare-identity.md)に従って 50c703bae（origin/main）の上で変えた。`Arena::total` と `Arena::comparable`（`crates/rtlc/src/safety_values.rs`）に、`Arena::equal` と同じ同一参照の早期判定を入れた。値・状態・生成・work・エラーの文言は変えていない。IR・wire・`contracts.ts`・両 frontend・v1 も変えていない。

## 変えたもの

- `total` は `Ref` どうしの腕で、`comparable` は `Int` / `Int`・`Bool` / `Bool` の経路の後ろで、左右が同じ `Scalar` なら `Equal`・`Ok(())` を返す。どの引数でも、元の関数と同じ値になる（plan の「同値の理由」）。`total`・`comparable` は `&self` で work を課金しないので、work は変わらない。最初の版は両方の先頭に置いたが、Criterion の後退で場所を移した（plan の追記）。
- テスト用の計数器 `comparisons` を `safety_values.rs` に足し、`total` と `comparable` の入口で数える。`all(test, debug_assertions)` のときだけ存在し、bench の binary には入らない。テストは新しい file `crates/rtlc/src/safety_comparison_tests.rs`（`lib.rs` に 2 行）。
- `crates/rtlc/SUPPORT.md` に 1 行。

## 証拠

- Red（[0142-red](../runs/0142-red/README.md)）: 回数のテスト 4 件が、呼び出し回数の表明で失敗した。幅 16 の共有の子を持つ 2 つの tuple の `total` が 85 回（期待 5）、`comparable` が `total` 228 回・`comparable` 85 回（期待 4・5）。返り値の表明は通り、対照 2 件は緑。
- Green（[0142-green](../runs/0142-green/README.md)）: 6 件が通り、回数は共有の子の幅 16 と 1,024 で同じになった。最後の commit でも同じ。`total` だけ・`comparable` だけに早期判定を残した木では回数のテストが赤になることを確かめた（plan の予測は半分しか当たらず、追記した）。
- 検査（[0142-checks](../runs/0142-checks/README.md)）: 最後の commit で、`cargo fmt --check`・clippy・`cargo test`（rtlc 506 件、rtla-compiler 304 件）と、`just` の `rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check`・`support-check`・`evaluate`・`replay-evaluation` が通った。既存のテスト・golden は変えていない。
- Criterion（[0142-kernel](../runs/0142-kernel/README.md)）: 元の 14 関数の after / before は 0.924〜1.051 で、3 回のうち 2 回で 10% を超えるセルはない。最初の版は `values/intern-*` の 2 セルが 1.14〜1.19 だった。原因は、早期判定の場所と、bench の target が `cfg(test)` で build されるため動いていたテスト用の計数器（早期判定のない対照で 1.06〜1.13）。同じ source を別のディレクトリで build した対照は 1.0 付近。早期判定を移し、計数器を debug assertions のときだけにして直した。
- Criterion の `quint_generated`（[0142-kernel-quint](../runs/0142-kernel-quint/README.md)）: 42 セルの after / before は 0.861〜1.098 で、3 回のうち 2 回で 10% を超えるセルはない。各プログラムの状態・生成・work・IR の大きさは 12 回すべてで同じ。入力が小さく、効果は見えない。
- #165 の再現（[0142-time](../runs/0142-time/README.md)、`measure.ts`、release の `idealis-core`）: 4 変種の after / before は 0.960〜1.038（`full` は 4.01 秒から 4.04 秒、1.007）。状態 10,201・生成 20,201 と、変種ごとの work は同じ。plan の採用条件（a）（b）を満たした。TLC は流していない。
- probe（[0142-probe](../runs/0142-probe/README.md)、[0142-probe-final](../runs/0142-probe-final/README.md)、採否の証拠にしない）: 手元の project が Quint から生成した 6 つのモデルの最初の probe は、1 つが 0.90 だったが、load が高い中で最初の版を測った値だった。直した版を load 1.7〜3.1 で測り直すと、7 入力すべてが 0.972〜1.008 で、同じ作業ディレクトリで並べた測定も 6% 以内だった。user CPU が下がったとは言えず、上がったとも言えない。この変更の効果は、共有の子を持つ値の比較が子の幅に依らない呼び出し回数になることである。

## #158 との関係

[#158](https://github.com/mizchi/idealis/issues/158)は `equal` の走査を work に数える提案で、同一参照の早期判定を残す。この変更は `equal` に触れず、今の `total`・`comparable` は課金しないので、work は変わらない。#158 を `total`・`comparable` の走査にも広げるなら、`equal` と同じく同一参照の判定を課金の前に置けば、同じ参照を共有する値の比較は、課金の後も共有の子の幅に依らない。`total` の早期判定は `rank` の後にあるので、広げるときは、参照の腕の前に課金を置くか、判定を先頭へ戻すかを、Criterion の `values/intern-*` で見て決める。行は重ならない。

## 残り

- TLC（java）の測定は流していない。
- 共有の子を持つ公開の入力で user CPU の差が見えるかは、この記録では分からない。
