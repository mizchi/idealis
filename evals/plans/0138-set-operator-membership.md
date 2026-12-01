# 0138: 集合演算子の所属判定を二分探索にする

[#165](https://github.com/mizchi/idealis/issues/165)の計画。基準は af420a4de（origin/main）。tuple の集合どうしの `\cup` / `\cap` / `\` / `\subseteq` は、左の要素ごとに `Arena::contains` を呼び、`contains` は右の集合の全要素に `Arena::equal` を呼ぶ。要素数 n・m で O(n·m) になり、#165 の再現（Rows が 251 要素、10,201 状態）は 22〜23 秒、TLC 1.7.4 は 4.4 秒だった。[#152](https://github.com/mizchi/idealis/pull/152)（`MembershipSet` の `x \in A \cup B` の記号的な扱い）、#161・#162・#164 の関数には触れない。

## 観測（probe。採否の証拠にしない）

- `eval_set_operator`（`safety_expressions.rs`）は 4 演算子とも `arena.contains(value, right)` を左の要素ごとに呼ぶ。`\cup` は結果を捨てる。`contains`（`safety_values.rs`）は `Cell::Set` の昇順の vector を先頭から `equal` で比べる。集合は `Arena::set` → `Arena::ordered` で `Arena::total` の昇順に保たれ、隣り合う要素は `comparable` を通っている。
- `contains`・`equal`・`total` は `&self` で、`tick` も `consume` もしない。work は `eval_set_operator` の左の要素ごとの `tick` と `set` の確保だけで決まる。#165 の再現の 4 つの変種（下の「測定」）に、`\cup` の走査を外しただけの scratch を当てても、work は 33,427,973 のまま変わらなかった。したがって contains の呼び方を変えても work は変わらない。
- 再現の変種（user CPU、基準）: `\cap` だけ 10.7 秒、`\cup` だけ 11.5 秒、`#`（集合の等号）だけ 0.86 秒、3 つの全部 23.3 秒。`#` は先頭の要素で不一致が決まるので速い。

## 決めること

### 1. 範囲

速さと単純さの順に並べる。

1. **`\cup` の捨てる走査を外す。** 変更は 1 か所で最も小さい。ただし `\cap` / `\` / `\subseteq` の O(n·m) が残り、変種の `\cap` は 10.7 秒のまま。さらに、走査の誤りは `set(result)` の隣接検査より前の左要素の `tick` の途中で起きる。外すと、予算切れと `Incomparable` の先後が変わる入力がある（誤りが左の i 番目で、予算が i より後で切れるとき、今は誤り、外すと `bounded / work`）。応答を変えない条件に反するので採らない。
2. **`contains` を二分探索にする（採る）。** 入口は 1 つで、4 演算子と `x \in S` の有限集合の所属（`safety_expressions.rs` の 3 か所の呼び出し）が同時に O(log m) になる。`\cup` の走査も O(n log m) になり、誤りの順序は変わらない。
3. **両方の昇順の集合を並べて走査する（merge-walk）。** O(n + m) で最も速いが、演算子ごとに書き直し、誤りの同値を演算子ごとに示す。1 つの入口で足りるので採らない。

採るのは 2 だけで、1 と 3 は、2 を測った後に残る費用が TLC との差を決めるなら別の issue にする。

### 2. 誤りの意味論

TLC 1.7.4（`tla2tools.jar` の sha256 936a2620…、`-deadlock -workers 1`）に、所属・`\cap`・`\`・`\subseteq`・`\cup` の 86 入力を流した（[fixtures/set-operators/cases.json](../../fixtures/set-operators/cases.json)）。型の混在（整数と文字列、集合と整数、tuple の一部の欄）、model value（型なし・型あり `t_1`・別の型 `u_1`）、空集合、20 要素の tuple の集合の中の位置（先頭・中・末尾・範囲の外）を含む。

- TLC は、比べた 2 値の型が合わないとき（`Attempted to check equality of ...`）と、型あり model value と他の値を比べたときに、評価の誤りにする。型なし model value と他の値の比較は偽になる。tuple は欄を左から比べ、先に違う欄があればそこで偽にするので、3 欄目の型の違いは 1 欄目が違えば誤りにならない。
- af420a4de の idealis は、86 入力のうち 85 入力で TLC と同じ種類の応答（真・偽・誤り）を返す。違うのは 1 入力で、`"a" \in {<<i, i + 1>> : i \in 0..19}` を TLC は偽、idealis は `Incomparable TLA values` にする。この入力と、`<<1, 2>> \in 0..19`（どちらも誤りで、文言が違う）は idealis のほうが厳しい。この変更は idealis が受理する入力を広げない。

**規則。** 今の応答を変えない。応答が今と同じなら、TLC との関係（一致と、上の厳しい 2 入力）も変わらない。

- **速い経路に入る条件（すべて）。** (a) Arena の base の連鎖に `ModelValue` の cell が 1 つもない。(b) 探す値と集合の先頭・末尾の要素の `rank` が同じ。それ以外は今の線形の走査のまま。
- (a) は model value を含む比較（型なしは偽、型ありは誤り、型の違いは誤り）が昇順と一致しないために必要である。型なしの model value が型ありの 2 つの間に並ぶと、誤りになる要素が連続しない。例えば `a_1`・`b`・`d` の昇順で整数を探すと、二分探索は `a_1` に当たらず、線形は `a_1` で誤りになる。(b) は集合が rank の昇順に保たれ、(a) のもとでは集合の要素の rank がそろうことから、先頭と末尾の確認で全要素の rank が値と同じと分かる。違うとき（混在の誤り、文字列と tuple の集合など）は、今と同じに先頭の要素で誤りになる。
- **速い経路の探索。** 範囲 [low, high) の中央を取り、`equal(value, 中央)?` が真なら真を返す。`equal` は今の線形の走査が同じ要素に当てるのと同じ誤りを返す。偽なら `total` で左右を選ぶ。範囲が空になったら偽。
- **同値の理由。** (a) のもとで、`equal(v, e)` が誤りになるのは、`total` の比較が最初に違った組の rank が合わないときで、`comparable(v, e)` の誤りと同じ条件である。集合の隣り合う要素が `comparable` を通るので、v と同じ接頭辞を持つ要素は、その次の欄の rank がすべて同じで、その rank が v のと違えば、集合の中で連続した 1 つの区間になり、`total` の順で v の挿入位置の隣に並ぶ。二分探索は終わるまでに挿入位置の両隣を `equal` で比べる（範囲の端は必ず比べた要素で決まる）。したがって、誤りになる要素があれば、探索はその 1 つに必ず当たる。誤りの文言は rank の不一致で 1 種類（`Incomparable TLA values`）なので、どの要素に当たっても同じ。値が集合の要素なら、同じ接頭辞の要素の rank が値と同じになるので、誤りになる要素はなく、線形と同じ真を返す。
- 値が `Int` / `Bool` のとき、集合の先頭・末尾が同じ rank の `Int` / `Bool` なら、`equal` は誤りにならず `total` は整数・真偽の順なので、同じ手順で扱う。
- #157 が record の集合の欄の混在を構築時に拒否する検査は、`Arena::set` の中にあり、この変更の前後で同じ。

規則の確認は 3 つで行う。(1) 隣接検査を通る集合と値の全組合せ（接頭辞が同じで欄の rank が違う tuple、入れ子の集合、文字列、整数、model value を含む）で、速い経路と今の線形の走査を比べる全探索の単体テスト。(2) 86 入力の TLC との比較（4 経路）。(3) 人工故障。

### 3. work の課金

`contains`・`equal`・`total` は work を課金しない。この変更は課金を加えも減らしもせず、`eval_set_operator` の `tick` の位置と回数、`set` の確保の課金を変えない。したがって、既存のどの golden・期待値の work も変わらない。変わった work は、この plan に書いていない変更なので、失敗として扱い、理由なく受理しない。`\cup` が `contains` の work を課金しているという見立ては観測と合わない（上の観測）ので、課金の変更はない。

work を変えない確認として、4 演算子の work を単体テストと 4 経路の契約テスト（下の「テスト」）で、変更前に取った値に固定する。

### 4. テスト

単体（`crates/rtlc/src/safety_set_operator_tests.rs`、`#[cfg(test)]` の候補数の計数器を使う）:

- **R1（Red）。** 1,023 要素（2^10 − 1）の tuple の集合に、範囲の外・間・下の外の 3 つの値を探すと、候補の数は 10（変更前は 1,023）。2^k − 1 要素の集合の失敗する探索は、ちょうど k 回で終わる。
- **R2（Red）。** 左 64 要素・右 1,023 要素で右と交わらない `\cap`・`\`・`\cup`（結果が入る側）は候補 640（= 64 × 10）、`\subseteq` は最初の左要素で偽になり候補 10。変更前は、64 × 1,023 と 1,023。
- **R3（Red）。** 見つかる探索は候補が 10 以下。
- **C1（対照、変更前後で緑）。** 4 演算子の work と結果が変更前の値と同じ。
- **C2（対照）。** model value がある Arena では候補が線形（失敗で m）。rank が違う集合（文字列と tuple、整数と tuple）の誤りが今と同じ文言・同じ候補数（1）。型あり model value の誤り。
- **C3（全探索の対照）。** 隣接検査を通る集合の全部分集合 × 値の全組で、速い経路の応答（`Ok(bool)` か誤りの文言）が、テスト内の線形の参照と等しい。

4 経路の契約（`tests/set-operators/contract-test.ts`。TS frontend / Rust frontend × native / Wasm）: 86 入力の応答が固定した期待（TLC と、idealis の今の応答）と一致する。work が変更前の値と同じ。小さい再現（Rows 40 要素、a・b を 0〜5）の work が変更前と同じ。変更前の native で期待を取り、TLC の応答と並べて fixture に置く（TLC の種類が違う 1 入力は、idealis の応答を今のとおりに固定して印を付ける）。

Red は R1〜R3 が意図した理由（候補の数が 10 でなく変更前の 1,023・64×1,023）で失敗することを示し、C1〜C3 と契約テストは変更前に緑であることを示して、別の commit にする。

### 5. 人工故障

patch は `evals/experiments/set-operators/faults/` に置き、scratch の複製だけに当てる。

| ID  | 故障                                                   | 検出する対照                |
| --- | ------------------------------------------------------ | --------------------------- |
| F1  | 条件 (a) を外す（model value があっても速い経路）      | C2・C3・契約                |
| F2  | 条件 (b) を外す（rank が違っても速い経路）             | C2・C3・契約                |
| F3  | probe の `equal` を外し、`total` だけで探す            | C3・契約（誤りの入力）      |
| F4  | 左右の選択を逆にする                                   | R3・C3・契約                |
| F5  | 範囲の更新を `high = mid - 1` にして先頭を落とす       | C3・R3                      |
| F6  | (a) の確認が base の連鎖をたどらず自分の cell だけ見る | C2（base 側に model value） |
| F7  | 速い経路を常に使わない（線形に戻す）                   | R1・R2                      |

F1〜F7 のうち検出されないものは、検出できない理由か、等価な変異としての記録を付ける。見逃しは合格に読み替えない。

### 6. 測定

- #165 の再現と 3 つの変種（`\cap` だけ・`\cup` だけ・`#` だけ）を、native の release で変更前・変更後を交互に 3 回ずつ、user CPU と状態・generated・work を比べる。状態 10,201・生成 20,201 と work が変わらないこと、`\cap` 変種と `\cup` 変種の user CPU がそれぞれ変更前の 1/3 以下、全部の変種が変更前の 1/2 以下であることを、結果を見る前に採用条件にする。TLC 1.7.4 の時間は同じ入力で測って並べる。条件に届かないときは、届かない理由（残る費用）を記録し、1 や 3 の範囲の追加は別の issue にする。
- Criterion の kernel 14 関数を、0063 と同じ条件（20 samples、before / after / after / before）で比べ、10% 以上の再現する後退を出さない。出たら再測定し、原因が集合の演算の外なら記録する。

### 7. 範囲外

#152 の `MembershipSet`、#161・#162・#164 が触る関数（`eval_function`、`eval_reference` の Call、`CallFrame`、`eval_variant_tag`、`Arena::comparable` の変更、`eval_set_or_tuple`、`Arena::tuple`、`visit_bindings`、`eval_record`）は変更しない。(a) の条件を満たさない model value を含む入力の高速化は、cell ごとの印が要るので別の issue にする。

## 採用条件

- Red（R1〜R3）が意図した理由で失敗し、変更後に緑になる。C1〜C3 と契約テストが変更の前後で緑。
- 既存の応答・work の差が 0（`evaluate`・`replay-evaluation` と `just safety-test` の既存の golden が変わらない）。
- F1〜F7 の検出が上の表のとおり。
- 測定の採用条件を満たす。
- `cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、`just rtlc-test` / `compiler-test` / `portable-test` / `safety-test` / `wasm-test` / `check` / `support-check` / `evaluate` / `replay-evaluation` が終了コード 0。

## 結果を見た後の変更

（ここから下に、日付を付けて追記する。上の条件は書き換えない。）

### 2026-12-01 の追記

実装と人工故障の途中で、plan の次の点を変えた。結果を見た後の変更なので、ここに記録する。

1. **条件 (b) を外した。** 探す値と集合の先頭・末尾の rank を比べる条件は不要だった。実装に入れた版で (b) を外す故障（F2）を 208 件の単体テストに流すと、1 件も落ちなかった。(a) のもとで集合の要素の rank はそろっているので、値の rank が違うとき、二分探索の最初の `equal` が、線形の走査の先頭の候補と同じ `Incomparable TLA values` を返し、候補の数も 1 で同じになる。等価な変異なので、(b) は実装から外し、速い経路に入る条件は (a) と空でない集合だけにした。F2 は欠番にした。
2. **契約テストの入力を 5 件足した（86 → 91）。** 型ありの model value（`A_1`）が型なしの `M1`・`M2`・`M3` より前に並ぶ集合で、整数または tuple を探す入力（`mv_typed_before_untyped_*`）。(a) を外す故障 F1 を、契約テストで検出するための入力で、cfg の定数に `A_1`・`M3` を足した。86 件の応答は変わらない（変更前の native で取った 86 件の記録と、変更後の記録の差は 0）。TLC は 5 件とも誤り（`typed model value A_1 and non-model value`）で、idealis と同じ。
3. **契約テストでの検出は、F1・F3 だけ流した。** F4・F5・F6・F7 は単体テストの検出だけを記録し、契約テストへの再構築は流していない（plan の表の「契約」の列のうち、この 4 件は未実行）。
4. **Criterion の凍結。** `compact-functions-freeze` の driver は `target/release/deps` から bench の実行ファイルを探すが、rustc 1.100 / cargo の build-dir は `target/release/build/<package>/<hash>/out` になる。driver を変えず、実行ファイルを `deps` へ複製して流した（凍結の後に削除）。before は origin/main の detached worktree で、after はこの変更の tree で作った。
