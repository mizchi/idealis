# 0135: 引数なしで閉じた定義を関数位置で参照するとき、関数の頭を検査中に再利用する

[#159](https://github.com/mizchi/idealis/issues/159)の計画。基準は 258733c28（origin/main、[#156](https://github.com/mizchi/idealis/pull/156) の後）。#156（[plan 0134](0134-nullary-constant-calls.md)、[iteration 0134](../iterations/0134-nullary-constant-calls.md)）は、引数・capture のない呼び出しの中で、閉じた引数なしの定義の小さい成功値を scalar の `eval` の経路で再利用した。この iteration では、同じ再利用を関数位置の参照（`T[x]`、`DOMAIN T`）に広げる。変えるのは rtlc の v2 の評価と定義の要約だけで、IR・wire・`contracts.ts`・両 frontend・v1・SetAsFun の下ろし方は変えない。push と remote merge は含めない。

## 観測

### 再現と計測

issue の `Repro`（`T == SetAsFun({ <<i, i + 1>> : i \in 0..N })`、`Next == \E d \in 1..3 : x < N /\ x' = T[x] + d - 1`）を、258733c28 の release の idealis-core に JSONL の `check-tla`（IR v2、`CHECK_DEADLOCK FALSE`、maxWork 2^53 − 1）で 1 回ずつ流した。時間は参考値で、判定に使わない。

| 入力                                      |   N | 状態 / 生成 |        work |    時間 |
| ----------------------------------------- | --: | ----------- | ----------: | ------: |
| `Repro`                                   | 100 | 103 / 301   |  12,624,582 | 0.99 秒 |
| `Repro`                                   | 200 | 203 / 601   |  98,479,132 | 6.09 秒 |
| `Repro`                                   | 400 | 403 / 1,201 | 777,878,232 | 36.6 秒 |
| `ReproFixed`（`[i \in 0..N \|-> i + 1]`） | 400 | 403 / 1,201 |       9,629 | 0.00 秒 |

TLC 1.7.4 は N=400 で 0.73 秒（JVM 起動込み、issue の値）、状態・生成は一致する。参照 1 回の work は N=100 で約 42,000、N=400 で約 648,000 で、n² に比例する。参照の数を N に依らない 30 回に固定した `ReproFew`（`x < 10`）でも、work は N=100 / 200 / 400 で 1,261,188 / 4,921,288 / 19,441,488 になり、参照ごとの費用だけで n² に比例する。

### IR の形

Rust frontend の v2 の IR（compile-tla）では、`T` は引数・capture のない定義（`localScope` 2）で、body は次の形になる。

- `if(forall l ∈ S: forall r ∈ S: (l[1] = r[1]) => (l[2] = r[2]), function(k ∈ map-set(e[1], e ∈ S), at(choose(m ∈ S, m[1] = k), 2)), assert(false, "SetAsFun: a key has more than one value"))`
- `S`（`map-set(<<i, i + 1>>, i ∈ 0..N)`）は、下ろした式の中に 4 回そのまま写される（外側の `forall`、内側の `forall`、key の集合、`choose` の domain）。内側の `forall` の domain は外側の要素ごとに作り直される。
- `Next` は定義の呼び出しではなく action の branch に直接下りる。`T[x]` は `at(call(T, [], []), read x)` で、評価のときの `EvalContext.frame` は `None` である。

### 再利用されない理由

使い捨ての計数器（commit しない。呼び出しの経路ごとに数える）を 258733c28 の写しに入れ、N=100 で流した。

| 数えたもの                                                   |  回数 |
| ------------------------------------------------------------ | ----: |
| `eval_function` の `Call` の腕に着いた `T` の参照            |   300 |
| `eval_function` の `Function` の腕で作った遅延関数           |   300 |
| #156 の記録（`eval_closed_nullary_call`）に着いた `T` の参照 |     0 |
| `is_closed_definition(T)`                                    | false |

原因は 4 つ重なっている。どれか 1 つを外すだけでは、参照ごとの作り直しは消えない。

1. **関数位置は記録を通らない。** v2（`arena.metadata` がある）の `eval_at`（`safety_expressions.rs` 1635 行）は、target を `eval_function` で評価する。`eval_function` の `Call` の腕（`safety_lazy.rs` 167〜173 行）は `eval_reference(.., Self::eval_function)` へ直接進み、#156 の記録を見ない。body の `If` の条件（重複 key の検査、O(n²)）を毎回評価し、`Function` の腕で key の集合（O(n)）を作り直して、新しい遅延関数を返す。`DOMAIN T`（`safety_expressions.rs` 1962 行）も同じ経路を通る。
2. **束縛を持つ定義は「閉じていない」と判定される。** 定義の要約（`safety_definitions.rs`）は、`Bound` と `Old` に `contextual` を立てる（785〜796 行）。`is_closed_definition`（1039 行）は `contextual` の定義を除くので、量化・集合の内包・関数の構成・`CHOOSE` を持つ定義は、状態も引数も読まなくても記録の対象外になる。計数器では、`T` の 4 つの phase の要約がすべて `contextual = true`、`stateful = false`、parameter・capture なしだった。定義の body は `locals` を空、`old` を `None` にして評価が始まる（`eval_reference` の `Call` の腕）ので、定義の中の `Bound` と `Old` は定義の中の束縛しか指さない。この判定は、定義の要約については必要以上に保守的である。
3. **呼び出し側の frame の条件。** #156 の記録は、呼び出し側が引数・capture のない呼び出しの中（`ctx.frame` が `Some(CallFrame(None))`）にいるときだけ使う。action の branch（`frame` が `None`）や、引数のある operator の中からの参照は対象外になる。計数器では、`Next` の `x < N` の `N`（309 回）と `Inv`（103 回）がこの条件で外れた。閉じた定義は呼び出し側の frame を読まないので、この条件は値の正しさには要らない。
4. **記録できる値の形。** #156 は節の数が 256（`MEMO_NODE_LIMIT`）以下の `Scalar` だけを記録する。`T` の値は 401 組の関数で上限を超える。関数位置の評価が返すのは `FunctionValue::Lazy` で、`Scalar` ではない。

計測で試した 2 つの変更が効かなかった理由も、これで説明できる。

- `MEMO_NODE_LIMIT` を上げても、1 と 2 のため `T` の参照は記録に着かない。
- `eval_function` の中で引数なしの呼び出しを scalar の記録に通すと、関数を実体化して `Scalar` にする。実体化は全 key で `choose`（各 O(n)、domain の `S` も key ごとに作り直す）を評価するので、1 つの key だけを選ぶ遅延の経路より重い。値は上限を超えて記録されないので、参照のたびにその費用を払い、遅くなった。

手元の profile の関数名（`eval_variant_tag` など）は最適化後の symbol で、この再現の IR に `variant-tag` はない。原因の根拠には上の計数を使う。

### TLC の扱い

固定 TLC（v1.7.4、revision `5a47802b`、表示は `TLC2 Version 2.19 of 08 August 2024`）で 2 つの probe を流した。258733c28 の idealis も同じ結果だった。

- `LazyErr`: `T == [k \in 0..3 |-> IF k = 2 THEN CHOOSE y \in {} : TRUE ELSE k + 1]` を `T[0]` と `T[1]` だけで参照する。TLC は complete（2 状態・3 生成）で、key 2 の評価エラーを報告しない。idealis も complete。
- `Unref`: 評価するとエラーになる引数なしの定義 `Bad == CHOOSE y \in {} : TRUE` を、到達しない枝だけで参照する。TLC も idealis も complete。

TLC は定数レベルの関数の値を遅延したまま持ち、参照された key だけを評価する。値を実体化して記録する案と、参照の前に定義を評価する案は、この 2 つの結果を変えうる（下の「候補」）。

### 探索の試作

候補 1 を 258733c28 の写しに試作し（commit しない）、同じ入力を流した。下の値は結果を見た後の観測で、受け入れの条件は「仮説と予測」と「受け入れの計測」に、この値に合わせずに書く。

| 入力         |   N | before work | 試作の work | 試作の時間 |
| ------------ | --: | ----------: | ----------: | ---------: |
| `Repro`      | 100 |  12,624,582 |     151,797 |    0.01 秒 |
| `Repro`      | 200 |  98,479,132 |     593,547 |    0.03 秒 |
| `Repro`      | 400 | 777,878,232 |   2,347,047 |    0.10 秒 |
| `ReproFew`   | 400 |  19,441,488 |     683,853 |    0.04 秒 |
| `ReproFixed` | 400 |       9,629 |       8,430 |    0.00 秒 |

- 状態・生成はすべて before と同じ。`LazyErr`・`Unref` と、重複 key の `SetAsFun` を参照する入力（同じ `TLC assertion failed` の文言）は before と同じ応答だった。
- 定義の要約の変更（候補 1 の (a)）だけを入れた写しでは、rtlc の 448 件と rtla-compiler の 279 件のテストがすべて通った。(b) も入れると、`crates/rtlc/tests/evaluation_stack.rs` の 2 つの work が変わった（`function` 62 段: 138 → 88、`update` 243 段: 291 → 260）。どちらも受理の上端（62 / 243 段で complete、63 / 244 段で `Safety evaluation nesting exceeds 256`）は変わらない。ほかの 18 種類の上端と work は同じだった。TS 側の契約テストは流していない。
- 試作の残りの費用は、参照ごとの `choose`（O(n)）と、最初の 1 回の重複 key の検査（O(n²)）である。N=400 の `ReproFew` では、最初の評価が約 648,000、参照 1 回が約 1,200 だった。
- 試作には、引数のある呼び出しの中で作られた遅延関数を記録して、frame を引数なしに置き換えてしまう誤りがあった。下の「記録できる値」の条件で除く。

## 候補

速さと簡単さの順に並べる。

1. **（採る）閉じた定義の判定から定義の中の束縛を外し、関数位置の参照で関数の頭を記録する。**
   - (a) 定義の要約に、定義の中の束縛を読んだことを `contextual` と別に持つ。`is_closed_definition` はそれを見ない。
   - (b) `eval_function` の `Call` の腕で、引数・capture のない閉じた非再帰の定義の結果を、検査中の `Arena` に記録して再利用する。呼び出し側の frame は問わない。記録するのは「関数の頭」（遅延関数の key の集合と body、または `Scalar`）で、key ごとの値は記録しない。
   - 影響範囲: rtlc の `safety_definitions.rs`・`safety_lazy.rs`・`safety_values.rs`（記録の field）と、work が変わるテストの期待値。IR・wire・frontend は変えない。
   - 参照ごとの費用は O(n²) から、key の選択（`choose` の O(n)）に下がる。最初の 1 回の費用は今と同じ。
2. **（採らない）値を実体化して #156 の記録に入れる。** 関数位置の参照で値を `Scalar` にし、`MEMO_NODE_LIMIT` を外して記録する。
   - 最初の参照で全 key を評価する。`LazyErr` のように、参照しない key の評価エラーを、成功だった検査のエラーに変える。TLC の結果とも変わる。
   - 最初の参照の work が増える（key の数 × `choose`）。予算の近くで complete だった検査が bounded/work になりうる。
3. **（採らない）TLC のように、定数レベルの定義を検査の前に一度評価する。** 準備の段で、閉じた引数なしの定義をすべて評価して base の `Arena` に置く。
   - 参照しない定義も評価する。`Unref` のエラーの扱い（TLC は報告しない）と、参照しない定義の work をどう扱うかに、新しい規則が要る。
   - 遅延関数の頭を置くには、候補 1 と同じ仕組みが要る。fork が base の記録を読む規則も足す。影響範囲が最も広い。
4. **（採らない、別 issue）SetAsFun の下ろし方を線形にする。** 重複 key の検査を `Cardinality({e[1] : e \in S}) = Cardinality(S)` の形にすると、最初の評価が O(n log n) になる。
   - 要素が組でない入力でエラーが出る時点が変わる（今は重複 key の検査が全要素の `[2]` を評価する）。TLC の `Apalache.tla` の `SetAsFun` は重複 key を検査せず `CHOOSE` で選ぶので、どちらの形も TLC とは別の拒否である。比べる対照を別に作る必要がある。
   - IR の golden（`fixtures/tlc-operator-sharing/analysis-inventory.json` など）が変わる。
   - key ごとの `choose`（O(n)）は残る。参照ごとの作り直しを消すのは候補 1 で、これは最初の 1 回の費用を下げるだけである。候補 1 の後の手元のモデルの計測で、最初の評価が支配的なら issue を立てる。
5. **（採らない、別 issue）key ごとの値も記録する。** 関数の頭に加え、選んだ key の値を (定義, key) ごとに記録する。参照ごとの `choose` も消える。入れ子の遅延関数（`T[a][b]`）の扱いと、key ごとの work の課金の規則が要る。候補 1 の後の計測で、参照ごとの選択が支配的なら issue を立てる。

## 状態の設計

### 閉じた定義の判定

定義の要約（`Summary`）に `lexical` を足す。`Bound` と `Old` は `contextual` の代わりに `lexical` を立てる。ほかの要素は今と同じ。

| 要約の要素         | 立てる式                                            | `is_context_free`  | `is_closed_definition` |
| ------------------ | --------------------------------------------------- | ------------------ | ---------------------- |
| `contextual`       | `Prime`、`Read`、`UnmatchedCase`、`ENABLED`         | 見る（今と同じ）   | 見る（今と同じ）       |
| `lexical`（新）    | `Bound`、`Old`                                      | 見る（今と同じ）   | 見ない                 |
| `stateful`         | `Read`、`UnmatchedCase`、`ENABLED` など（今と同じ） | 見ない（今と同じ） | 見る（今と同じ）       |
| parameter・capture | `Parameter`、`Capture`（今と同じ）                  | 見る               | 見る                   |

- 不変条件: `is_context_free` と `is_constant` の結果は、すべての式で今と同じ（`contextual || lexical` が今の `contextual` と等しい）。membership の記録の対象は変わらない。
- `is_closed_definition` が真になる定義が増える。増えるのは、束縛を持ち、ほかの条件をすべて満たす定義だけである。定義の要約は frame の根（`locals` 0、`old` なし）から求めるので、そこで立つ `lexical` は定義の中の束縛だけを表す。
- (a) は #156 の scalar の記録の対象も広げる。呼び出し側の frame の条件と `MEMO_NODE_LIMIT` は scalar の経路では変えない。

### 関数位置の記録

記録は `Arena` ごとに、定義の ID から引く表に持つ（#156 の `nullary_values` と並べる）。定義ごとの状態は次の 2 つで、flag の組み合わせは使わない。

| 状態           | 参照（下の条件を満たす `Call`）                                                                                      |
| -------------- | -------------------------------------------------------------------------------------------------------------------- |
| `未記録`       | 今と同じ評価をする。成功し、記録できる値で、評価が次状態を読まなければ `記録済み(頭)` へ。それ以外は `未記録` のまま |
| `記録済み(頭)` | 1 work を課金して、頭から関数の値を作って返す。状態は変わらない                                                      |

参照が記録を使う条件（すべて満たす）:

- `eval_function` の `Call` で、引数・capture がない。
- `ctx.reuse` が真で、`ctx.prime` が偽（ENABLED と temporal atom の評価は `reuse` が偽なので使わない。#156 と同じ）。
- 定義が非再帰で、`arena.metadata` があり、`is_closed_definition` が真。
- 呼び出し側の frame は問わない。

記録できる値（頭）:

| 評価の結果                                   | 記録                                                                                                                                                             |
| -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `FunctionValue::Scalar(v)`                   | 節の数が `MEMO_NODE_LIMIT` 以下なら `Scalar(v)`。上限は #156 と同じにする                                                                                        |
| `FunctionValue::Lazy(f)`                     | `f` の評価文脈が、この呼び出しの frame（`CallFrame(None)`）で、`locals` が空、`old` がないときだけ、key の集合・body・この呼び出しからの評価の深さの差を記録する |
| `FunctionValue::Lazy(f)`（それ以外）         | 記録しない。例えば `T == G(5)` で `G(a) == [k \in 0..a \|-> k + a]` のとき、遅延関数は `G` の引数の frame を持つ                                                 |
| `FunctionValue::Composite(..)`               | 記録しない（record・tuple の中に遅延関数を持つ値。今と同じ評価）                                                                                                 |
| エラー（評価エラー・予算切れ・入れ子の上限） | 記録しない。`未記録` のまま、次の参照でもう一度評価する                                                                                                          |

頭から関数の値を作る手順（hit）:

1. 今の `Call` の腕と同じく `descend` し、`consume(1)`（call entry）を課金する。
2. 遅延関数の評価文脈を、hit の位置の文脈から作る。`locals` は空、`old` はなし、frame は `CallFrame(None)`、評価の深さは「hit の位置の深さ + 記録した差」にする。新しく評価したときと同じ深さで key の body を評価するためである。
3. key の集合は記録した値を共有する（hit ごとに O(n) の写しを作らない。`Arc` で持つ）。

記録の寿命は `Arena` と同じ。逐次の検査では検査全体、並列の検査では `Arena::fork` が作る worker の `Arena` ごと（fork は空の表から始め、`into_delta` で捨てる。#156 と同じ）。Wasm は逐次の経路だけを使う。頭が持つのは `Scalar`・`Values`・`Arc<Expression>`・整数だけなので、`Arena` の `Sync` は保たれる。

## 健全性

hit が返す値は、同じ位置で新しく評価した値と同じ関数を表す。理由は次のとおり。

1. **閉じている。** 定義の要約が `Read`・`Prime`・`ENABLED`・`UnmatchedCase`・parameter・capture を持たない。`Bound` と `Old` は定義の中の束縛だけを指す（評価は `locals` を空、`old` を `None` にして始まる）。呼び出し側の frame・`locals`・状態・次状態のどれも読まない。非再帰なので、評価中に自分の記録を読むことはない。
2. **評価は入力だけで決まる。** 閉じた式の値は `Arena` の値の等しさだけで決まる。`CHOOSE` は値の順で選び、文字列・record の順が TLC の intern ID に依りうるときは #151 の診断（エラー）を返す。エラーは記録しないので、診断は参照のたびに同じ位置で出る。
3. **遅延のまま。** 記録するのは頭だけで、key の body は参照のたびに選んだ key だけを評価する。参照しない key のエラー（`LazyErr`）は今と同じく出ない。key のエラーは、今と同じ参照で同じ文言になる。
4. **エラーと assert。** 頭の評価のエラー（重複 key の `assert`、domain の評価エラー、`CHOOSE` の失敗）は記録しない。最初に報告するエラーは、今と同じ参照・同じ文言になる。検査はそこで止まるので、TLC が一度だけ報告するのと同じ形になる。成功をエラーに、エラーを成功に置き換えない。
5. **予算。** 頭の評価が予算切れになった参照は記録せず、bounded/work のまま。記録の有無で work が増えることはない（下の「work の課金」）。予算が尽きる位置は、hit で省いた分だけ後ろへずれる。
6. **入れ子の上限。** key の body は新しい評価と同じ深さで評価する。hit で省くのは頭の評価だけなので、頭の評価が入れ子の上限（`Safety evaluation nesting exceeds 256`、再帰の 128）に着く参照だけが、hit で成功に変わりうる。この上限は rtlc の stack の制限で TLC にはない。plan 0121 と同じく、深さの拒否が起きた要求だけは結果が変わってよい。そのときの期待値は TLC で決める。
7. **次状態。** 閉じた定義は次状態を読まないが、#156 と同じく評価中の `reads_next` を確かめ、読んだときは記録しない。

## work の課金

#156 と同じ規則にする。

- miss（`未記録` の参照）: 今と同じ評価をし、同じ work を課金する。記録そのものに work は使わない。
- hit: `descend`（work なし）と call entry の `consume(1)` を課金する。新しく評価したときの call entry と同じ 1 work で、頭の評価（条件・key の集合）の work だけを省く。
- key の選択: domain の確認、key ごとの `descend` と `tick`、body の評価は、hit でも miss でも今と同じく課金する。

この規則から、頭の評価に H work、key の選択に s work かかる定義を R 回参照したとき、before は R(1 + H + s)、after は (1 + H + s) + (R − 1)(1 + s) になる。頭の大きさを変えたときの work の差は、before で R 倍、after で 1 倍になる。

## 仮説と予測

この節は「探索の試作」の観測の後に書いた。閾値は試作の値ではなく、上の課金の規則と before の参照 1 回の費用から決め、after の評価を流す前に固定する。

- `Repro` の N=100 / 200 / 400 で、状態・生成は before と同じ（103 / 301、203 / 601、403 / 1,201）。after の work は before の 1/20 以下で、N を倍にしたときの after / before の比は小さくなる。
- `Repro` の N=400 は maxWork 10,000,000 以内に complete になる（before は bounded/work）。根拠: 頭の評価は before の参照 1 回分（約 650,000）で、参照 1,200 回の key の選択は 1 回あたり O(n)（`S` の作り直し n と走査 n、係数は 5 以下と見込む）。
- 恒等式: 同じ定義を R 回参照する入力で、頭の大きさ K を変えたときの work の差 W(K₂, R) − W(K₁, R) は、after で W(K₂, 1) − W(K₁, 1) に等しく、before で R 倍になる。
- `LazyErr`・`Unref`・重複 key の SetAsFun・状態を読む定義・引数のある定義・`T == G(5)` の形・ENABLED の中の参照は、before と同じ応答と work になる。
- 束縛を持つ閉じた定義を、関数位置または引数なしの呼び出しの中の scalar の位置で参照する既存のテストだけ、work が下がる。上端の complete と拒否は変わらない。

## テスト

テストを先に置き、258733c28 で意図した理由で失敗すること（Red）を記録する。対照は before でも通る。期待値は TLC と上の課金の規則から決め、after の出力を写さない。

### Red

- `crates/rtla-compiler/tests/set_as_fun.rs`
  - `a_nullary_set_as_fun_in_function_position_is_built_once`: `Repro` の N=400（v2）が maxWork 10,000,000 で complete、403 状態・1,201 生成。before は bounded/work。
  - `the_head_of_a_closed_function_is_charged_once`: 上の恒等式。`T == IF \A i \in 1..K : \A j \in 1..K : i + j > 0 THEN [k \in 0..2 |-> k] ELSE [k \in 0..2 |-> 0]` を `Init` の中で R = 1, 3 回参照し、K = 10, 20 で W(20, 3) − W(10, 3) = W(20, 1) − W(10, 1) を確かめる。before は左辺が右辺の 3 倍。
  - 同じ入力で、after の work W で complete、W − 1 で bounded/work（予算の境界の性質）。
- `crates/rtlc/src/safety_definition_tests.rs`: 束縛（`forall`・`map-set`・`function`・`choose`・EXCEPT の `@`）だけを持つ定義が閉じていると判定され、`Read`・`Prime`・`ENABLED`・parameter・capture のどれかを持つ定義は閉じていないと判定される。`is_context_free` の結果は束縛を持つ式で今と同じ（偽）。
- `crates/rtlc/tests/evaluation_stack.rs`: 関数位置の hit の後でも、key の body の入れ子の上限が保たれる。IR を直接組み、閉じた関数を浅い位置で 1 回参照した後、key の body が上限の手前まで入れ子になる関数を深い位置で参照する。上限の内側は complete、1 段外側は今と同じ `Safety evaluation nesting exceeds 256`。before でも同じ結果になる行は対照として扱う。

### 対照（before と同じ応答・work）

Rust のテストに置き、TLC の値を持つ入力は固定 TLC で採取する。

- `LazyErr`（参照しない key のエラー）: complete、2 状態・3 生成（TLC と同じ）。
- `Unref`（参照しない定義のエラー）: complete。
- 重複 key の SetAsFun を参照する入力: `SetAsFun: a key has more than one value` の同じエラー。
- 状態を読む定義 `T == [i \in 0..2 |-> i + x]`: 値が状態に従い、work が before と同じ。
- 引数のある定義 `F(a) == [i \in 0..a |-> i]` の `F(N)[x]`: work が before と同じ。
- `T == G(5)`（引数の frame を持つ遅延関数）: before と同じ値と work。
- ENABLED の中の `T[x]`: before と同じ。
- `RECURSIVE` の関数値の定義: before と同じ。
- 文字列の `CHOOSE` で #151 の診断になる閉じた定義: 参照のたびに同じ診断。
- `T == [a |-> [i \in 0..2 |-> i]]` の `T.a[x]`（`Composite`）: work が before と同じ。

### TS/Rust frontend と native/Wasm

- `tests/call-by-need/contract-test.ts` に、上の恒等式の入力（SetAsFun を使わない平たい TLA+）を 4 つの経路（TS frontend → Wasm / native、Rust frontend → Wasm / native）で足す。各経路で同じ work、W で complete、W − 1 で bounded/work。TS frontend が入力を拒否したら、受理される形に替え、評価の前に条件の変更として追記する。
- TS frontend は SetAsFun を持たないので、`Repro` の N=100 は Rust frontend の native / Wasm の 2 経路で流し、状態・生成・work の一致を確かめる。
- `CheckSafetyParallel`（workers 2 と 4）の `Repro` N=100: complete、103 / 301。work は fork の分け方に依るので値は比べない。
- 入力は `evals/experiments/call-by-need/sources.ts` に置く。

### 期待値が変わる既存のテスト

試作で変わった `evaluation_stack.rs` の `function`（62 段）と `update`（243 段）の work、と TS 側の契約テスト・golden で同じ理由（束縛を持つ閉じた定義の関数位置の参照、または引数なしの呼び出しの中の scalar の参照）で変わる work だけを更新する。更新するたびに、該当する参照を IR で示す。上端（complete と拒否の段数）・状態・生成・値・エラーの文言が変わる行が出たら、実装を直すか、評価の前に条件の変更として追記する。

## 人工故障

Green の後に scratch の写しへ 1 つずつ植え、Red と対照を流す。どれも commit しない。見逃した故障があれば採用せず、検出する対照を次の評価の前に追記する。

| 故障                                    | 植え方                                               | 期待する検出                                                           |
| --------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------- |
| F1 状態を読む定義を閉じたとみなす       | `is_closed_definition` から `stateful` の確認を外す  | 状態を読む定義の対照で、値か状態数が変わる                             |
| F2 引数の frame の遅延関数を記録する    | 頭の記録から frame の条件を外す                      | `T == G(5)` の対照がエラーか別の値になる                               |
| F3 hit を課金しない                     | hit の `consume(1)` を外す                           | 恒等式の W − 1 の bounded/work と、4 経路の work                       |
| F4 値を実体化して記録する（候補 2）     | 頭の代わりに実体化した `Scalar` を上限なしで記録する | `LazyErr` がエラーになる                                               |
| F5 key の body を記録した深さで評価する | hit で評価の深さを「記録した深さ」にする             | `evaluation_stack.rs` の入れ子の上限の行で、1 段外側が complete になる |

`prime` と `reuse` の条件を外す故障は、閉じた定義では値が変わらず検出できないので、故障に数えない。条件は #156 と揃えるために残す。エラーを記録する故障も数えない。評価エラーと予算切れは検査をそこで止めるので、記録したエラーを読む次の参照は起きない。

## 変えないもの

- IR・wire・`contracts.ts`・両 frontend・v1 の評価（v1 は定義を展開し、`eval_at` は scalar の経路を使う）。
- SetAsFun の下ろし方と重複 key の拒否の文言。
- #156 の scalar の経路の、呼び出し側の frame の条件と `MEMO_NODE_LIMIT`。
- 動的評価の上限（256 / 128）と数え方、引数の記録（plan 0121）。
- membership の記録の対象（`is_context_free` の結果）。

## 記録と完了条件

run は追記のみ。`evals/runs/0135-*` に、source / binary の sha256、入力・driver・実行順・予算・host・終了コードを保存し、失敗も残す。記録する時点で、実行したホストの絶対パスとユーザー名を placeholder に置き換える。

予定する run:

- `0135-red`（258733c28 の Red と対照）
- `0135-tlc`（`LazyErr`・`Unref`・重複 key の入力の TLC のログ。`Apalache.tla` は sha256 `a9115b404e72c58fd085f81bc59cc918f8adac49feabfb57f8e285bc7ab5cfac` を検証して使う）
- `0135-repro`（`Repro` と `ReproFew` の N=100 / 200 / 400、`ReproFixed` の N=400 を before と after で各 3 回。release の JSONL の実行ファイルを先にビルドし、build・test・計測を同時に流さない。work・状態・生成・elapsed time を記録する）
- `0135-paths`（4 経路と 2 経路、並列）
- `0135-faults`
- `0135-audit`（期待値を変えたテストの一覧と、それぞれの参照の IR）

終了前に次を実行する。

- `cargo fmt --check` と `cargo clippy --all-targets --locked -- -D warnings`（rtlc・rtla-compiler・idealis-core）
- `just rtlc-test`、`just compiler-test`
- `just portable-build` / `just portable-test`
- `just safety-test`、`just wasm-test`、`just check`
- `just support-check`
- `evals/experiments/call-by-need/sources.ts` を変えるので `just evaluate` / `just replay-evaluation`

次の文書を更新する。

- `crates/rtlc/SUPPORT.md` の #156 の項目（関数位置の参照、束縛を持つ定義、呼び出し側の frame を問わないこと、頭だけを記録すること）
- `docs/safety-ir-v2.md` の記録の段落と検証範囲の段落
- `evals/iterations/0135-nullary-function-memo.md` と `evals/README.md` の索引

TS のライブラリの source（`packages/idealis/src`）は変えないので `just mutation` は対象外とし、その理由を記録する。PR の本文は #159 を閉じる書き方にし、候補 4・5 を issue にしたらそれを参照する。

次がそろったときに採用する。

- Red から Green。`Repro` の N=400 が maxWork 10,000,000 以内に complete、恒等式が成り立つ。
- 状態・生成・値・エラーの文言が、すべての入力で before と同じ。
- 対照の work が before と同じ。
- F1〜F5 がそれぞれ、挙げたテストで検出される。
- 期待値を変えたテストが、すべて「期待値が変わる既存のテスト」の理由で説明できる。

## 評価の途中で見つけた条件の変更（2026-11-30）

評価の前に固定した条件のうち、次の 3 点を変える。結果を見て判定の基準を緩めたものはなく、故障を足す・検出する経路を書き換える変更である。

1. **F1 は等価な故障だった。** `is_closed_definition` から `stateful` の確認を外しても、状態を読む式（`Read`・`UnmatchedCase`・`ENABLED`）は同時に `contextual` を立てるので、判定は変わらず、どのテストも失敗しなかった。F1 を F1b に置き換える。F1b は `is_closed_definition` から `contextual` と `stateful` の両方の確認を外す（状態を読む定義を閉じたとみなす）。検出するテストは、状態を読む定義の対照（`closed_function_controls_keep_their_responses_and_work`）と `safety_definition_tests` の「状態か frame を読む定義は閉じていない」。元の F1 の失敗しない結果は run に残す。
2. **F3 の検出の経路。** 恒等式と「W で complete、W − 1 で bounded/work」の性質は、W を同じ実装で測るので、hit の課金を外しても成り立つ。F3 は work の値を固定した対照（`closed_function_controls_keep_their_responses_and_work`、`evaluation_stack.rs` の `function` と `update`）で検出する。恒等式と境界の性質は、課金の個数が参照の数に比例しないことと、4 経路で work が一致することだけを担う。
3. **TS の契約テストは work の値を固定しない。** 期待値を after の出力から写さないため、TS の 4 経路と 2 経路では、同じ入力の恒等式、測った W の境界、経路間の W の一致、`Repro` N=100 の work が before の 1/20 以下であること（before は 12,624,582）を検査する。値の固定は Rust 側の対照が受け持つ。

## レビューの回で見つけた条件の変更（2026-11-30）

PR のレビューで、関数の頭を記録する条件の誤りが見つかった。再現する入力を Red のテストにして確かめた。

4. **再帰する呼び出し側では遅延関数の頭を記録しない。** 記録の条件の「遅延関数の `recursive` が呼び出し側と同じ」は、再帰がないことを示さない。再帰する呼び出し側が、非再帰の `T`（再帰する引数なし定義 `R` を呼んで遅延関数を返す）を `DOMAIN T` で参照すると、両方が真のまま頭が記録される。後で非再帰の呼び出し側が hit すると、遅延関数は `recursive` が偽で復元され、新しく評価したときの真（`R` の中）と食い違う。key の本体が 128 を超え 256 以下の入れ子になる入力は、新しい評価では `Recursive safety evaluation nesting exceeds 128` で bounded/evaluation になるのに、hit では complete になった（`recursive_head_references(true, 150)`）。記録の条件を「呼び出し側が再帰でなく、遅延関数も再帰でない」に変える。記録の対象は狭まるだけで、広がらない。`Scalar` の頭は評価を終えた値なので変えない。この条件に対応する人工故障（条件を外す）は、新しいテストが検出する。

## 2 回目のレビューの回で見つけた条件の変更（2026-12-01）

5. **hit は、頭を返す最後の段の入れ子の上限を新しい評価と同じに拒否する。** 健全性の 6 は、頭の評価が入れ子の上限に当たる参照が hit で成功に変わりうるとしていた。`DOMAIN T` のように、遅延関数を返した後に descend しない消費者では、深さ 256 の位置で新しい評価は `Function` の descend で拒否されるのに、hit は成功した（padding 252 の入力で、新しい評価は `Safety evaluation nesting exceeds 256`、warm は complete）。hit は、記録した深さの差 − 1 だけ深い位置で、新しい評価と同じ上限の確認をしてから関数を作り直す。浅い位置の hit は今までどおり成功する。頭の内側の評価（`IF` の条件・集合の構成など、最後の段より深い評価）が当たる拒否は、記録していないので、hit で成功に変わりうる。この残りの差は 6 のままとする。

## #176・#174 統合後の条件

健全性 6 と追記 5 の「頭の内側の深さの拒否は hit で成功に変わりうる」を撤回する。頭の記録にも閉じた値と同じ位置の条件を使い、覆わない要求を評価し直す。浅い位置で記録した後の深い参照は、深い参照単独と同じ理由で拒否されなければならない。`Append(<<>>, C1)` の要素が深い定義である場合と、遅延関数の頭の内部が深い場合を区別する。

work の基準は #176 と #174 の入った main `8355bd985`。0135 の既存の `Repro`、`ReproFew`、`ReproFixed`、同じ IR v2 の要求と予算で、両側が complete、状態数・生成数が同じことを先に確かめ、決定的な work だけを比較する。時間は受け入れ条件にしない。
