# 0177: `inductive` の残りの対象外と拒否をなくす

[0176](0176-inductive-fragment.md) の後に corpus に残った `unsupported` 108 個と `rejected` 12 個を、理由ごとの checklist にして順に実装する（mizchi の指示、2026-12-22）。数は 0176 の結果の invariant の数。

## checklist

- [ ] 大きな閉包（6、`fixtures/closure-lowering/long-chain.ideal`・`sparse-domain.ideal`）: 開始点の集合からの到達を 1 段ずつ広げて、節点の行列の二乗を避ける。
- [x] 宣言の数の上限を超える閉包（6、`fixtures/closure-lowering/sum-closure.ideal`）: 補助変数の数を減らす。
- [x] `choose`（9、`fixtures/choose/`）: 空でないと型検査が示した集合から、sig の順で最小の個体を選ぶ。空になりうる `choose` は参照評価器が評価エラーにするので対象外のまま。
- [x] `lo..hi`（8）: 範囲への所属を `lo <= x <= hi` にする。
- [x] 整数の集合（7）: 値を持つかの Bool と値の整数の組を、集合の大きさの上限まで置く。実装では方法を変え、`scope Int` の整数ごとに Bool を置いた（下の結果を参照）。
- [x] 差分制約の外の整数式（6、`rejected`）: `x + y <= c` のような2変数以上の線形の式。rusmt に一般の線形整数算術を足す。
- [x] record の値（約 26）と、整数を包む data（4）: record を欄の値の組として表す。
- [x] payload を持つ variant（2）。
- [ ] 列（46）: 長さの整数と、上限までの位置ごとの値で表す。実装では方法を変え、長さごとの要素の並びを 1 つの値にした（下の結果を参照）。1 個が残る。

## 判定基準（結果を見る前に固定）

- 項目ごとに `crates/idealis-check/tests/inductive.rs` へ、`inductive` になる invariant と、確かめた CTI で `not-inductive` になる invariant を加える。
- 項目ごとに corpus を測り直し、`inductive`・`relative` の invariant が参照評価器の `violated` と食い違う数が 0。
- その項目の理由による `unsupported`・`rejected` が corpus から消える。消えないものは理由と数を記録して、項目を完了にしない。
- `just check` が通る。

## 対象外

- 個体の数を限らない帰納法、invariant を強める候補の提案。

## 結果（1 回目、2026-12-22）

corpus は 0176 と同じ集め方（`examples/` と `fixtures/` の `.ideal` のうち invariant を持つもの、1 ファイル 120 秒、`--max-work 20000000`）。条件の変更として、計測の実行ファイルを debug から release に替えた。debug では sparse-domain が 120 秒を超えたため。

| 答え          | 0176 の後 | 0177 の後 |
| ------------- | --------- | --------- |
| inductive     | 125       | 131       |
| relative      | 60        | 66        |
| not-inductive | 90        | 94        |
| budget        | 0         | 5         |
| rejected      | 12        | 13        |
| unsupported   | 108       | 86        |

参照評価器との食い違いは 121 ファイルで 0。

実装したこと:

- rusmt: 伝播のたびの理論検査、待ち行列の Bellman-Ford、極性つきの Tseitin、決定の heap、`Limits`。
- 閉包: 節点が 16 を超える到達は、各節点が根か順位の低い要素から辺で届くことを表す順位つきの到達集合にした。到達集合は辺の値ごとに 1 度だけ作る。全体の閉包は節点の 3 乗が 100,000 を超えると対象外。
- `#` は部分和の差分制約にし、無条件の行は定数のまま足す。6 行を超える `lone` は「前に現れたか」の Bool の列にした。
- `choose` は宣言順で最初の個体、整数なら最小の値。型検査が空でないと示すか、無条件の行を持つ集合だけを対象にする。
- 範囲への所属は 2 つの比較にした。リテラルの範囲は要素の集合にもなる。
- 整数の集合は `scope Int` の整数ごとの Bool にした。要素が scope の外に出る手は取られないので、答えはその関係について scope の中に限られる。報告の `bounded` にその関係の名前を返す。計画では値の組を大きさの上限まで置くとしていたが、`spent + n` を差分制約に保つには引数をリテラルに展開する必要があり、要素をリテラルにするこの方法に替えた。
- 符号化できない invariant だけを unsupported にし、残りはそれを仮定せずに検査する。検査する invariant が残らなければ手を符号化しない。
- 後状態と更新値の等式を、組をキーにした表で引くようにした（80 節点で 1 手あたり 4,100 万回の比較だった）。

残ったもの:

- 大きな閉包: long-chain の 4 個は budget（23 秒）、sparse-domain の ReachSmall は budget（115 秒）、ClosureSmall は 80 節点の全体の閉包で unsupported。伝播のたびの理論検査が割り当て済みの制約を毎回組み直すことが主な費用で、差分による検査が要る。項目 1 は完了にしない。
- `choose` の 7 個は空になりうる集合からの `choose` で、計画どおり対象外。
- 差分制約の外の整数式の rejected は 13 個。sum-closure の 6 個（宣言の数の上限）は消え、`fixtures/set-domain/` の 7 個が新たに rejected になった。範囲と整数の集合が符号化できるようになり、`step(d: -k..k)` の `u + d`（`k` が rel なので引数をリテラルに展開できない）や、guard で集合に入る `n: Nat` の `spent + n` が rusmt に届いたため。項目 6 の一般の線形整数算術で扱う。

## 結果（2 回目、一般 LIA、2026-12-22）

rusmt の `solve_cdcl` に一般の線形整数算術を足した。`Limits::linear` を有効にしたときだけ差分制約の外の不等式を原子にし、全体の割り当てが決まった後に、線形の原子と変数でつながる制約を有理数の simplex と分枝限定法で解く。既定の `Limits`・`Problem::parse`・JSON プロトコルは従来どおり拒否するので、保存 run の再生は変わらない。

corpus の集め方と条件は 1 回目と同じ（release の実行ファイル）。

| 答え          | 1 回目 | 2 回目 |
| ------------- | ------ | ------ |
| inductive     | 131    | 143    |
| relative      | 66     | 66     |
| not-inductive | 94     | 95     |
| budget        | 5      | 5      |
| rejected      | 13     | 0      |
| unsupported   | 86     | 86     |

参照評価器との食い違いは 128 ファイルで 0。参照評価器が答えを出さなかったのは `fixtures/set-domain/outside-scope.ideal` の InRange で、引数の範囲 `-k..k` が `scope Int` の外の -1 を含むため、どの検査器もモデルを拒否する（fixture の意図）。inductive は整数の範囲を限らないので、clamp で `u in 0..3` が保たれることを示して inductive と答える。

## 結果（3 回目、record と data、2026-12-22）

record の値を、欄の値を並べた 1 つの要素にした。宣言された関係は、finite な欄の個体の組み合わせごとに 1 行を持ち、行ごとの Bool で有無を、行ごとの整数の変数で整数の欄を表す。整数の欄を持つ record の `set`・`some` は、整数だけが違う 2 つの値を持てないので対象外。後状態と更新値は、整数を除いた個体の並び（骨格）で行を対応させ、同じ骨格の行の整数を等しくする。data の refinement（`where`）は、多重度と同じく事前と事後の状態で成り立つとする。参照評価器は refinement を破る手を宣言の違反として報告するので、その手は取られない。CTI は、整数の名前から組み直すのをやめ、事前状態の行の guard と項を解の値で評価して作る。

| 答え          | 2 回目 | 3 回目 |
| ------------- | ------ | ------ |
| inductive     | 143    | 150    |
| relative      | 66     | 70     |
| not-inductive | 95     | 108    |
| budget        | 5      | 5      |
| rejected      | 0      | 0      |
| unsupported   | 86     | 62     |

参照評価器との食い違いは 138 ファイルで 0。1 度目の突き合わせでは参照評価器の呼び出しが 200 個あまり失敗した。同じ実行ファイルで突き合わせだけをやり直すと失敗は outside-scope の 1 個だけで、1 度目の失敗は再現しなかった。原因は確かめていない。残る unsupported のうち、関係の型によるものは列が 49 個、variant が 5 個。

## 結果（4 回目、variant、2026-12-22）

variant の値を、タグと payload の要素にした。宣言された関係は、ケースごと（payload を持つケースは payload の値の雛形ごと）に 1 行を持つ。`is(x, Tag)` はタグが一致する行のどれかがあること、`payload(x, Tag)` はタグが一致する行の payload。CTI は bindings の形（`{"tag": ..., "value": ...}`）で返す。

| 答え          | 3 回目 | 4 回目 |
| ------------- | ------ | ------ |
| inductive     | 150    | 155    |
| relative      | 70     | 70     |
| not-inductive | 108    | 108    |
| budget        | 5      | 4      |
| rejected      | 0      | 0      |
| unsupported   | 62     | 56     |
| 時間切れ      | 0      | 1      |

時間切れは sparse-domain（120 秒）。計測中のロードアベレージは 15 前後で、3 回目の 111 秒からの差は負荷によると見ているが、確かめていない。参照評価器との食い違いは 142 ファイルで 0。3 回目と同じく、corpus の直後の突き合わせでは参照評価器の呼び出しが 200 個あまり失敗し、突き合わせだけをやり直すと失敗は outside-scope の 1 個だった。残る unsupported のうち、関係の型によるものは 49 個で、すべて列（record の欄が列のものを含む）。

## 結果（5 回目、列、2026-12-22）

計画では長さの整数と位置ごとの値で表すとしていたが、record と同じく、長さ 0 から `max` までの要素の並びを 1 つの値にした。宣言された関係は、長さと要素の雛形ごとに 1 行を持つ。`append`・`tail`・`take`・`removeAt`・`removeAll`・`elements`・`len`・`at` は、長さの決まった行ごとに計算する。添字と個数は整数の項なので、位置ごとの比較を guard にする。`max` を超える `append` の結果は宣言されたどの行とも合わないので、その手は取られない（参照評価器は宣言の違反として報告する）。位置ごとの値にしなかったのは、要素が record や variant のときも骨格による等式と CTI の復元がそのまま使えるため。

| 答え          | 4 回目 | 5 回目 |
| ------------- | ------ | ------ |
| inductive     | 155    | 176    |
| relative      | 70     | 78     |
| not-inductive | 108    | 122    |
| budget        | 4      | 7      |
| rejected      | 0      | 0      |
| unsupported   | 56     | 10     |
| 時間切れ      | 1      | 1      |

参照評価器との食い違いは 161 ファイルで 0（突き合わせは corpus とは別に実行した）。参照評価器が答えを出さなかったのは outside-scope の 1 個。

残る unsupported は 10 個:

- 空になりうる `choose`（7、計画どおり対象外）。
- 範囲のない整数の量化（2、`weighted-first-fit.ideal` の `some index: Nat | ...`）。量化子のない線形算術の外。
- 列の列（1、`deduplicate-batch.ideal` の `sequence Journal = Batch, max = 2`）。値の雛形が 4096 を超える。項目 9 は完了にしない。

budget は long-chain の 4 個と、列を欄に持つ record（`Checkpoint`）を使う `restart-budget.ideal` の 2 個・`restored-queue.ideal` の 1 個。時間切れは sparse-domain。

## 結果（6 回目、差分の理論検査、2026-12-22）

伝播のたびの差分制約の検査を、直前に矛盾なく通った検査の距離から再開するようにした。ある辺の集合を満たす距離はその部分集合も満たすので、バックトラックの後も使える。新しい検査では、その距離を破る辺の始点だけを待ち行列に入れる。矛盾したときは前の距離を残す。

| 答え          | 5 回目 | 6 回目 |
| ------------- | ------ | ------ |
| inductive     | 176    | 177    |
| relative      | 78     | 79     |
| not-inductive | 122    | 123    |
| budget        | 7      | 5      |
| unsupported   | 10     | 11     |
| 時間切れ      | 1      | 0      |

sparse-domain の ReachSmall は budget（5 回目は時間切れ）から not-inductive になり（64 秒）、ClosureSmall は 80 節点の全体の閉包で unsupported のまま。unsupported が 1 個増えたのは、5 回目に時間切れで数えられなかった ClosureSmall が数えられたため。`restored-queue.ideal` の 1 個と `restart-budget.ideal` の 1 個も budget でなくなった。参照評価器との食い違いは 163 ファイルで 0。

long-chain の 4 個は budget のまま（29 秒）。標本では CDCL の探索が差分制約の検査の 2 倍ほどの時間を占め、理論検査はもう主な費用ではない。80 節点の順位つき到達で「N40 に届かない」ことを反駁する探索そのものが重いと見ているが、確かめていない。項目 1 は完了にしない。

## 結果（7 回目、範囲のない整数の量化、2026-12-22）

範囲を書かない `Int` と `Nat` の量化を、`scope Int` の値（`Nat` は 0 以上の値）ごとに展開した。参照評価器も同じ値を束縛する。列の長さで範囲を限る案は採らなかった。`all i: Nat | i < 2` のように、列の末尾より後ろで本体が成り立つかどうかが答えを変える式では、参照評価器と意味が違ってしまうため。

| 答え          | 6 回目 | 7 回目 |
| ------------- | ------ | ------ |
| inductive     | 177    | 179    |
| relative      | 79     | 79     |
| not-inductive | 123    | 123    |
| budget        | 5      | 5      |
| unsupported   | 11     | 9      |

`weighted-first-fit.ideal` の 2 個が inductive になった。参照評価器との食い違いは 164 ファイルで 0。残る unsupported は、空になりうる `choose` の 7 個、80 節点の閉包の 1 個、列の列の 1 個。

## 結果（8 回目、one / lone の値の整数の共有、2026-12-22）

`one` / `lone` の関係（二項なら左の原子ごと）では、値は同時に 1 つしか存在しない。そこで、雛形ごとに別の整数変数を作るのをやめ、同じ欄の整数を雛形の間で共有した。あわせて、同じ組の行を guard の論理和でまとめるようにした。これで `restored.retries` は 341 行ではなく 1 行の項になり、2 つの checkpoint の比較は雛形の数の 2 乗の組み合わせにならない。`Nat` と `Int` の欄が同じ経路を持つときは、`Nat` の下限が `Int` の欄に及ばないように別の変数にする。

| 答え          | 7 回目 | 8 回目 |
| ------------- | ------ | ------ |
| inductive     | 179    | 181    |
| relative      | 79     | 78     |
| not-inductive | 123    | 123    |
| budget        | 5      | 4      |
| unsupported   | 9      | 9      |

`restart-budget.ideal` の 2 個はどちらも inductive になった（17 秒の budget から 2 秒）。corpus 全体は 187 秒から 105 秒になり、`restored-queue.ideal` は 47 秒から遅いファイルの一覧の外に出た。参照評価器との食い違いは 164 ファイルで 0。回帰テストは work を 20,000,000 にしたもので、共有を外すと budget で落ちることを確かめた。
