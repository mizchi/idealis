# 0137: 評価器が結果に使わない一時的な Vec と String を確保しない

[#164](https://github.com/mizchi/idealis/issues/164)の 5 か所の計画。基準は af420a4de（origin/main）。

値を作る・調べる経路のいくつかが、結果に使わない一時的な `Vec` や `String` を確保している。1 か所ずつは小さいが、状態ごとに何度も通るので、手元のモデルでは合わせて実行時間が数〜十数% 変わる。この iteration は確保だけを減らす。値・状態・生成・work・エラーの文言は変えない。

## 対象

すべて rtlc の v2 の評価器（`safety_expressions.rs` と `safety_values.rs`）の中で、次の 5 か所。

| 場所                                   | 今の確保                                                                                                                                                                     | 変更後                                                                                                             |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `eval_variant_tag`                     | 要素が 1 つか確かめて key を読むためだけに `Arena::entries` で `Vec` を作る                                                                                                  | `Arena` に、要素が 1 つの関数の key を返す accessor（`sole_key`）を足して使う。確保しない                          |
| `Arena::comparable`                    | 集合・関数の比較のたびに `pairs` の `Vec` を作る                                                                                                                             | 組を集めずに走査する。比較の順序と、最初に等しくない組で止まる点は同じ                                             |
| `eval_set_or_tuple`、`Arena::tuple`    | 容量を指定しない `push` と、entries の `collect` が伸長する                                                                                                                  | 要素数で `with_capacity` して 1 回で確保する                                                                       |
| `visit_bindings`、`eval_comprehension` | 束縛の段ごとに `ctx.locals.to_vec()` してから `push`（容量 `len` で確保して、`push` で伸長する 2 回）。関数の comprehension は、key が 1 つでも `locals[..].to_vec()` を作る | `with_capacity(len + 1)` で 1 回にする。key が 1 つなら slice から直接読み、`Vec` を作らない                       |
| `eval_record`                          | フィールドごとに `arena.string(name.clone())` で `String` を複製し、intern の hit で捨てる                                                                                   | 借用の `&str` で intern を引く（`Arena::string_ref`）。新しい文字列のときだけ確保する。`result` は `with_capacity` |

対象外。

- #161（`safety_lazy.rs` の `eval_function`、`safety_definitions.rs`）と #162（`eval_reference` の `Call` の腕、`CallFrame`、`FrameBindings`）が変える関数。#163（引数の IR の clone、`CallFrame` の寿命）と #165（集合の membership）は別の issue。
- `RecordSet` の `name.clone()` など、同じ形の別の場所。この issue の 5 か所に入っていないので、足さない。

## 変えないもの

- 値・状態・生成・work・エラーの文言。`arena.tick()` の位置と回数、intern の hit と miss で課金する回数を変えない。`string_ref` は `string` と同じく、hit は課金せず、新しい文字列を足すときに 1 回課金する。
- `comparable` が返すエラー・順序・止まる位置。部分集合の比較で `total` が `Equal` でなければ止まる点も同じ。
- `sole_key` が、関数でない値に返すエラー（`Expected a function`）と、`eval_variant_tag` のエラー文（`Unsupported TLA input: VariantTag requires a singleton string domain`）。
- IR・wire・`contracts.ts`・両 frontend・v1。公開 API（`Arena` は crate の内部で、`sole_key` と `string_ref` は crate の外に出さない）。
- 既存のテストと golden。1 つでも変わったら止めて原因を調べる。

## 証拠

### 確保の回数（Red → Green）

`crates/rtlc/tests/temporary_allocations.rs` に、thread-local の確保の数える allocator（`argument_forwarding_allocations.rs` の peak の計測ではなく、plan 0136 が `let_value_allocations.rs` で使う回数の計測と同じ形）を置く。1 つの状態だけの小さい program に、各場所を `Forall i \in 1..K` の本体から K 回通らせ、`check` 1 回の確保の回数を数える。K = 64。

各場所の before の回数は、基準の木で測って定数にする。after の予算は、before から導いた削減数を引いた値以下にする。

| テスト                                              | 評価する式                                                                           |                                                              1 回あたりの削減（予測） | K = 64 の削減 |
| --------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------: | ------------: |
| `variant_tag_reads_the_key_without_listing_entries` | `VariantTag(x) = VariantTag(x)`（`x` は 1 フィールドの record）                      |                                                                       2（`Vec` 2 つ） |           128 |
| `ordering_sets_of_sets_collects_no_pairs`           | `Cardinality(UNION x) = 2`（`x` は `{{{1, 2}}, {{3, 4}}}`、内側の集合 2 つを比べる） |                                                                                     1 |            64 |
| `ordering_sets_of_tuples_collects_no_pairs`         | 同上（`x` は `{{<<1, 2>>}, {<<3, 4>>}}`、関数 2 つを比べる）                         |                                                                                     1 |            64 |
| `a_five_element_tuple_is_sized_once`                | `<<x, x, x, x, x>> = <<x, x, x, x, x>>`                                              | 4（式の `Vec` と `Arena::tuple` の `collect` がそれぞれ容量 4 から伸びる。左右 2 つ） |           256 |
| `a_five_element_set_is_sized_once`                  | `{x, x, x, x, x} = {x, x, x, x, x}`                                                  |                                                            2（式の `Vec`。左右 2 つ） |           128 |
| `nested_bindings_copy_the_locals_once`              | `\A i \in 1..K : \A j \in 1..2 : TRUE`                                               |                                       1（内側の `\A` が 1 回ごとに 2 回確保していた） |            64 |
| `a_function_with_one_bound_builds_no_key_vector`    | `Cardinality(DOMAIN [i \in 1..K \|-> i]) = K`                                        |                                                              1（key ごとの `to_vec`） |            64 |
| `a_record_interns_field_names_without_copying`      | `[a \|-> x, b \|-> x, c \|-> x] = [a \|-> x, b \|-> x, c \|-> x]`                    |                                                       6（`name.clone()` が 3 つずつ） |           384 |

予測は、`Vec` の伸長が容量 0 → 4 → 8 のとき（要素が `Scalar` で 8 byte）の確保の回数から導いた。測った before が予測と違う場合は、plan の表ではなく、Red の記録に差を書く。

同じテストが、`check` の結果（状態・生成・work）を JSON で固定する。この値は before と after で同じで、Red でも通る（work は変えない、の対照）。

Red は意図した理由、つまり確保の回数の超過で失敗しなければならない。構文・型の失敗、panic、work の違いでの失敗は Red に数えない。

### 値・エラーの対照

- `Arena` は crate の内部なので、対照も `check` を通す program で置く（同じファイルで、基準でも通る）。
  - `VariantTag` が、要素が 0 個・2 個の関数、文字列でない key の関数、関数でない値で、基準と同じ error を返す。
  - 長さの違う集合・関数を含む集合の順序づけと、型の違う要素を含む集合が、基準と同じ結果と error（`Incomparable TLA values`）を返す。
  - 同じフィールド名の record を何度も作っても、状態・生成・work が変わらない。
- 既存のテストは変えずに、全部通す（下の「検査」）。

### 時間

- 中立の再現入力: issue の `tuple_sets`（`Cardinality` と `Len` を 3,001 回読む）と、`Variant` を状態に持つ `tagged_union`（`VariantTag` を 10 万回読む）を release の `idealis-core` に JSONL の `check-tla` で流す。before / after / before / after の交互で 3 回。user CPU を記録する。状態・生成・work が同じことも確かめる。
- Criterion の kernel のセル: `crates/rtlc/src/bench-fixtures.json` の 14 関数と v2 の 13 セルを、plan 0121 と同じ手順（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before、`oracle-tuning/kernel.js`、`compact-functions/freeze.js` で凍結）で 3 回測る。
- 規則: 既存のセルは 10% を超える後退を許さない（3 回のうち 2 回で超えたら後退と数える）。この変更は確保を減らすだけなので、改善を主張する値は予測せず、結果をそのまま記録する。後退が出た場合は、原因を調べてその場所だけを元に戻し、記録する。

## 検査

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、`just rtlc-test`、`compiler-test`、`portable-test`、`safety-test`、`wasm-test`、`check`、`support-check`、`evaluate`、`replay-evaluation`。実験の記録は run の ID を新しくして残し、上書きしない。

## 計画の変更

この計画の条件を変えるときは、末尾に日付つきの節を追記する。上の本文は編集しない。

## 追記 2026-12-01: Red の取り直し

最初の Red（[0137-red](../runs/0137-red/README.md)）のあとに、実装の前で、テストの 2 件を直した。条件（5 か所、変えないもの、検査）は変えていない。

- `a_function_with_one_bound_builds_no_key_vector`: 評価する式を `Cardinality(DOMAIN [i \in 1..K |-> i]) = K` から、同じ関数 2 つの比較 `[i \in 1..K |-> i] = [i \in 1..K |-> i]` に変えた。前の式は、metadata があると `DOMAIN` が関数の値を作らない経路を通り、`eval_comprehension` に着かなかった（基準でも確保が減る余地がない）。1 回あたりの削減は 1、式の中に 2 つあるので K = 64 で 128。
- `a_record_interns_field_names_without_copying`: 削減を 384 から 381 にした。新しいフィールド名の最初の 1 回は、複製した `String` がそのまま格納される（before）のと、`to_owned` で格納する（after）のとで確保の回数が同じで、削減がない。異なる名前 3 つ分を引いた。

取り直した Red は [0137-red-2](../runs/0137-red-2/README.md)。

## 追記 2026-12-01: 既存の確保の定数

実装の後、既存のテスト `call_by_need_sharing.rs` の `calls_without_arguments_or_captures_allocate_as_often_as_before` だけが失敗した。引数のない呼び出し N 個の集合を評価する式が、`eval_set_or_tuple` の `Vec` を 1 回で確保するようになり、確保の回数が 32 個で 364 から 358、64 個で 630 から 622 に減った。work・状態・生成・status は変わらない。このテストは確保が増えないことを守るので、定数 2 つだけを減った値に置き換えた。表明は変えていない。
