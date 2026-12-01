# 0138: 集合演算子の所属判定を二分探索にする

[#165](https://github.com/mizchi/idealis/issues/165)を扱う。[plan](../plans/0138-set-operator-membership.md)を af420a4de（origin/main）を基準に記録し、実装は `Arena::contains`（`crates/rtlc/src/safety_values.rs`）だけを変えた。rtlc の arena に model value の cell が 1 つもなく、右の集合が空でないとき、集合を `Arena::total` の昇順に二分探索する。それ以外は今の線形の走査のまま。探索の各候補に、線形の走査が当てるのと同じ `Arena::equal` を当てるので、応答・誤りの文言・work は変わらない。push と remote merge は含めない。

## 判断

| 条件                      | 結果         | 根拠                                                                                                                                                                                          |
| ------------------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Red から Green            | 満たした     | [red](../runs/0138-red/rtlc-unit.txt)。4 件が候補の数（1,023・64 × 1,023 = 65,472、期待は 10・640）で失敗し、8 件（work・model value・rank・誤りの対照と全探索）は緑。契約テストは 721 件が緑 |
| 既存の応答・work の差が 0 | 満たした     | 86 入力 × 4 経路 × v1・v2 の記録と、再現の 4 変種の work が、変更前の native で取った記録と変更後で一致（fixture の差 0）。`safety-test` の 2,902 件、`rtlc-test`・`compiler-test` が緑       |
| 人工故障                  | 満たした     | 下の「人工故障」。6 件を検出し、plan の F2 は等価な変異だった（plan の追記 1）                                                                                                                |
| 測定                      | 満たした     | `\cap` 変種 11.58 → 1.55 秒、`\cup` 変種 10.87 → 1.88 秒、全部 22.37 → 4.26 秒（user CPU の平均）。状態・generated・work は同じ。Criterion の 14 関数は 0.982〜1.037（10% 以上の後退は 0 件） |
| 検査                      | 下の「検査」 |                                                                                                                                                                                               |

## 誤りの意味論

TLC 1.7.4（`tla2tools.jar` の sha256 936a2620…）の応答は [fixtures/set-operators/cases.json](../../fixtures/set-operators/cases.json) の 91 入力に記録した（`record.ts` に java と jar を渡すと取り直し、同じ応答になる）。型の混在、型なし・型あり・別の型の model value、空集合、20 要素の tuple の集合の先頭・中・末尾・範囲の外、型ありの model value が型なしより前に並ぶ集合を含む。

- TLC の応答（真・偽・誤り）と変更前の idealis は、91 入力のうち 90 入力で同じ種類。違う 1 入力は `"a" \in {<<i, i + 1>> : i \in 0..19}` で、TLC は偽、idealis は `Incomparable TLA values`（idealis のほうが厳しい）。この変更は受理する入力を広げず、この 1 入力は今のまま誤りを返す。`<<1, 2>> \in 0..19` は両方とも誤りだが文言が違う。
- 変更後の応答は、4 経路（TS frontend / Rust frontend × native / Wasm）× IR v1・v2 で、変更前の記録と同じ。v1 の work は v2 より 2 小さい（変更前と同じ）。TS frontend は model value の定数を受理せず、compile が拒否する（変更前と同じ）。その入力は拒否の文言を記録し、応答は Rust frontend だけで比べる。
- model value が 1 つでも arena にあるとき線形に戻す理由は、型なしの model value が型ありの 2 つの間に並ぶと、誤りになる要素が連続せず、二分探索は誤りの要素に当たらないからである。`mv_typed_before_untyped_*`（`A_1` が `M1`・`M2`・`M3` の前）で、TLC は線形と同じく誤りを返し、条件 (a) を外す故障 F1 は契約テストで検出される。

## work

`contains`・`equal`・`total` は work を課金しないので、どの work も変わらなかった。変更前に取った work の対照（単体の `set_operators_charge_the_same_work_as_before`、契約テストの 91 入力と再現の 4 変種）は、変更前後で同じ値のまま緑だった。`\cup` が `contains` の work を課金するという見立ては観測と合わない。変えた golden はない。

## 人工故障

patch は `evals/experiments/set-operators/faults/` に置いた（`apply.py <ID>` が実装の複製に当てて diff を書く）。実装の tree だけに当て、流した後に `git checkout` で戻した。単体は `cargo test --lib`（rtlc の 208 件）、契約は `just portable-build` の後の契約テスト（761 件）。

| ID  | 故障                                     | 単体の検出（失敗した件数）                                 | 契約テストの検出                                                                      |
| --- | ---------------------------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| F1  | model value があっても速い経路           | 3（値の store・fork の base・model value の全探索）        | 12（`mv_typed_before_untyped_cap` / `cup` / `sub`、Rust frontend の 4 経路 × 3 入力） |
| F2  | rank の確認を外す                        | 0（等価な変異。plan の追記 1。実装から (b) を外した）      | —                                                                                     |
| F3  | 探索の `equal` を外し `total` だけで探す | 3（tuple の集合・集合の集合の全探索、rank の違う値の誤り） | 136（誤りの入力の全経路）                                                             |
| F4  | 左右の選択を逆にする                     | 4                                                          | 未実行                                                                                |
| F5  | 範囲の更新で先頭を落とす                 | 6                                                          | 未実行                                                                                |
| F6  | base の連鎖をたどらない                  | 1（fork の base に model value）                           | 未実行                                                                                |
| F7  | 速い経路に入らない（線形に戻す）         | 4（候補の数 R1〜R3）                                       | 未実行（応答が変わらない）                                                            |

F7 は応答も work も変わらないので、候補の数を数える単体テストだけが検出する。契約テストが F7 を検出しないのは設計どおり（応答の同値を固定する対照）。

## 測定

native の release、`check-tla`（IR v2）、10,201 状態・20,201 生成。変更前・変更後を交互に 3 回ずつ、TLC 1.7.4（`-workers 1`）は同じ入力で 3 回。user CPU（秒）の平均。共有の host（load average 9）で測ったので、絶対値は目安で、比の桁を見る。[結果](../runs/0138-reproduction/result.tsv)。

| 変種        | before | after |  TLC | work（変わらない） |
| ----------- | -----: | ----: | ---: | -----------------: |
| `\cap` だけ |  11.58 |  1.55 | 2.06 |         33,448,376 |
| `\cup` だけ |  10.87 |  1.88 | 2.59 |         33,427,973 |
| `#` だけ    |   0.79 |  0.81 | 1.07 |         30,862,724 |
| 3 つの全部  |  22.37 |  4.26 | 4.20 |         97,505,757 |

Criterion の kernel 14 関数（0063 と同じ条件、before / after / after / before、20 samples）は after / before が 0.982〜1.037。最大は `values/intern-new-functions` の 1.037 で、この関数は集合の演算を通らず、Criterion の揺れの範囲（plan の採用条件の 10% の内）。[ratios](../runs/0138-kernel-summary/ratios.tsv)、[manifest](../runs/0138-kernel/manifest.json)。

## plan からの変更

[plan の追記](../plans/0138-set-operator-membership.md)に、条件 (b) の削除・契約テストの入力の追加・契約テストでの人工故障の範囲・Criterion の凍結の扱いを記録した。

## 検査

終了コード（`rtlc-test` までは `cargo fmt --check` と clippy を含む）。

| 検査                                                         | 終了コード |
| ------------------------------------------------------------ | ---------- |
| `cargo fmt --check`（rtlc）                                  | 0          |
| `cargo clippy --all-targets --locked -- -D warnings`（rtlc） | 0          |
| `just rtlc-test`                                             | 0          |
| `just compiler-test`                                         | 0          |
| `just portable-test`                                         | 0          |
| `just safety-test`（2,902 件）                               | 0          |
| `just wasm-test`                                             | 0          |
| `just check`                                                 | 0          |
| `just support-check`                                         | 0          |
| `just evaluate`                                              | 0          |
| `just replay-evaluation`                                     | 0          |

## 範囲外と残り

- model value が arena にある入力は、今までどおり線形の走査である。cell ごとの印を持てば、model value を使うが比較に関わらない集合も速くできる。別の issue で扱う。
- `\cup` の結果を捨てる走査は残した。外すと予算切れと誤りの先後が変わる入力がある（plan の範囲の 1）。
