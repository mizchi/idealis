# 0180: 自分の束縛だけを持つ引数なし定義の値を再利用する

`D == {v \in 1..2000 : v <= 9}` のように、状態を読まず、自分の中だけで変数を束縛する定義を、関数位置（`D[x]`）では再利用するのに、値の位置（`x \in D`、`Cardinality(D)`、`D = 9`）では参照のたびに評価し直す。区間 `1..200` も Rust frontend が束縛を持つ `map-set` に下ろすので、同じ扱いになる。

[0135](0135-nullary-function-memo.md) は、束縛を持つ定義も閉じていることを示し、関数位置と値の位置の両方に広げる設計だった。統合のとき、値の位置は通常の式の work まで変わるという理由で外した（[0135 の結果](../iterations/0135-nullary-function-memo.md)の補足）。健全性による除外ではない。

## 探索（条件を決める前の観測）

基準は main `3fba5dbda`。1,024 状態の格子で、invariant が `D` を使う 12 の形を試作と比べた。`work` は、集合・整数・`CHOOSE`・区間の定義で 1/100 から 1/2000 に減り、256 節を超える集合の 2 つは変わらなかった。rtlc の 591 件のテストは期待値を変えずに通った。

## 方法

- 値の位置の判定を、関数位置と同じ `is_closed_definition` にする。定義の要約は `locals` が空・`@` なしの根から求めるので、`lexical` は定義の中の束縛だけを表す。
- 使わなくなる `is_closed_value_definition` と `allow_lexical` を消す。
- 記録の大きさの上限（256 節）、記録した位置より深い要求の評価し直し、prime・ENABLED・temporal atom での対象外、エラーと次状態を読んだ評価を記録しないことは変えない。

## 判定基準（結果を見る前に固定）

正しさ（1 つでも満たさなければ採用しない）:

- fixture と乱数のモデルを 1・2・4 worker で基準と比べ、両方が完走か違反で終わる要求の `status`・`reason`・`states`・`generated`・`depth`・`violation` が一致する。
- 1 worker の `work` が基準を超えない。基準が `work` の上限で打ち切られた要求は、先へ進むか同じ結果になる。
- 評価のエラーの文言と、入れ子の上限で拒否する位置が変わらない。
- 人工故障を 2 つ、それぞれ少なくとも 1 つのテストが検出する。F1: 値の位置で束縛を持つ定義を再び外す。F2: `is_closed` から parameter・capture の確認を外す。
- 期待値を変えるテストは、束縛を持つ閉じた定義を値の位置で参照することで説明できるものだけ。

効果と費用:

- 探索の 12 の形のうち、256 節以下の 10 の形で `work` が 1/3 以下。
- 0179 の 8 入力（2相コミット、カウンタ、列、ticket、tuple の集合）で、1・4 worker の経過時間の中央値（交互に 5 回）が基準の 1.10 倍以下。

満たさなければ `hold` とする。

## 対象外

- 256 節を超える値の記録。上限を変えると値の所有と比較の費用を別に測る必要がある。
- `LET` の束縛と引数を持つ定義の値の再利用。

## 結果（2026-12-23）

判定基準を満たしたので採用する。

`work`（1,024 状態、invariant が `D` を使う。1・2・4 worker で同じ値）:

| 形                                      |     変更前 |    変更後 |
| --------------------------------------- | ---------: | --------: |
| `D[q]`（関数の頭）                      |     36,848 |     9,200 |
| `Cardinality(D \cup {q}) = 9`           | 18,567,882 |     9,290 |
| `Cardinality(D \cup {a}) <= 10`         |  2,066,491 |    20,491 |
| `q \in D`                               | 18,475,623 |    25,191 |
| `\A q \in D : q <= 9`                   |  2,067,423 |     9,183 |
| `{a} \cap D \subseteq D`                |  4,107,589 |    13,589 |
| `D # {q}`                               | 18,484,857 |     9,209 |
| `D == Cardinality({v \in 1..2000 : …})` |  2,056,196 |    10,196 |
| `D == CHOOSE v \in {…} : v > 5`         |  2,062,340 |    10,202 |
| `D == 1..200`                           |  3,724,857 |     9,209 |
| 400 要素の集合（対象外）                |  2,466,853 | 2,466,853 |
| 400 要素の集合への所属（対象外）        |  1,992,164 | 1,992,164 |

- リポジトリの `.tla` と `.cfg` の組は、内容の重複を除いて 1,013 組ある。IR v1・v2 と 1・2・4 worker の 6,078 要求で、差は 0。`work` が減ったのは 15 組で、どれも増えていない。
- 乱数のモデル 61,743 要求で、差は 0。1 worker の `work` は 1,364 要求で減り、増えた要求はない。seed は 41・42・43 で、上限は `maxWork` 600,000・`maxStates` 3,000・`maxDepth` 30。fixture の組の上限は `maxWork` 300,000・`maxStates` 2,000・`maxDepth` 8・`maxTemporalNodes` 5,000。
- 0179 の 6 種類の入力（1・4 worker）は `work` が同じで、時間の比は 0.80〜1.06。計測のばらつきの範囲で、これらのモデルは束縛を持つ定数を使わない。
- 人工故障: F1（変更前の判定）は `closed_constants_with_their_own_bindings_are_evaluated_once` と `a_constant_definition_in_an_invariant_is_evaluated_once` が、F2（parameter・capture・状態の確認を外す）は `a_definition_that_reads_state_or_its_frame_is_not_closed` が検出する。

期待値を変えたテストは次の 3 つで、変えたのは `work` だけ。どれも invariant 自体が状態を読まない閉じた定義で、事前の検査と状態ごとに評価していたものが 1 回になった。

- `let_controls_keep_their_work_and_responses` の `lazy-function`（26 → 16）と `selector-fold`（107 → 60）。
- `crates/idealis-core/tests/check_tla_workers.rs` の 2 つの応答（86,449 → 19,899、23,163 → 5,063）。差は 1,331 状態 × 50 と 362 状態 × 50。
- `fixtures/set-operators/cases.json` の v2 の 18 値。`record.js` で記録し直し、`work` の減少以外の差がないことを確かめた。

`fixtures/work-width/WorkBudget.tla` は、`work` が 2^32 を超える入力で予算の幅を確かめる。invariant が定数だったので、この変更の後は `work` が 45 億から 5,481 万に減り、確かめる対象がなくなる。期待値を下げず、invariant を `i >= 1` から `a + i >= 1` に変えて状態を読ませた。状態数・生成数・深さは同じで、`work` は変更前の実行ファイルで 4,530,649,908（以前の入力は 4,530,651,209）。新しい期待値はすべて変更前の実行ファイルで求め、変更後の実装が一致することを、`just work-width-release` の 4 件のテストで確かめた。`--release` の `idealis-core` のビルドは出力名の衝突で失敗することがあり（この変更の前の main でも起きる）、3 件は最適化した dev profile で実行した。以前の値は [0129](0129-work-width.md) に残る。

[0179](0179-parallel-invariants.md) の fixture の比較（30,024 要求と 36,231 要求）は 80 秒で打ち切る比べ方で、リポジトリのモデルの全件ではなかった。この計画の比較は全件を終えており、基準には 0179 の変更が入っている。

追記: 乱数の比較に使ったコードはこの計画では残していなかった。生成の範囲と比較の手順を [0181 の比較コード](../experiments/parallel-successors/compare.py) に置いた。0181 で action・定数・CONSTRAINT の種類を足したので、同じ seed でもこの計画のときと同じモデルにはならない。同じ上限の比較は次で行う（最後の 2 つの数は、乱数では seed と秒数、fixture では分割の番号と個数）。`BASE` と `NEW` は変更前後の `idealis-core`。

```bash
python3 evals/experiments/parallel-successors/compare.py --allow-less-work BASE NEW random 41 300
```

```bash
python3 evals/experiments/parallel-successors/compare.py --allow-less-work BASE NEW fixtures . 0 1
```
