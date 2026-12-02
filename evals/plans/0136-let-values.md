# 0136: 引数のない LET の値を、capture の元の引数ごとに frame の寿命の間だけ再利用する

[#126](https://github.com/mizchi/idealis/issues/126)の提案 2（引数のない LET の値を覚える）のうち、まだ扱っていない場合の計画。基準は af420a4de（origin/main、#156 と [#142](https://github.com/mizchi/idealis/pull/142) の後）。

これまでの経緯は次のとおり。

- [#136](https://github.com/mizchi/idealis/pull/136)（[plan 0121](0121-call-by-need.md)）は、元の引数の値を frame の寿命の間だけ再利用した。引数のない call の記録（0121 の候補 2）は、Criterion の `v2-call-miss` の後退を受けて外した。その後退は候補 1 でも再現し、原因は frame の handle の確保だった（0121 の「候補 1 への切り替え」の r7 の追記）。call の記録そのものの費用は測られていない。
- [#156](https://github.com/mizchi/idealis/pull/156)（[plan 0134](0134-nullary-constant-calls.md)）は、引数・capture のない呼び出しの中で、閉じた引数なしの定義の小さい成功値を `Arena` に記録した。
- open の [#161](https://github.com/mizchi/idealis/pull/161)（plan 0135、branch `perf/159-nullary-function-memo`）は、同じ閉じた定義を関数位置の参照でも再利用する。

残っているのは、operator や action の本体の中にある引数なしの LET で、値が parameter や局所の束縛（`\E n` の `n` など）に依る場合である。このような LET は capture を持つので、#156 と #161 の対象にならない。#136 は capture の値を再利用するが、LET の値は参照のたびに評価し直す。各段が前の段を何度も読む鎖では、work が段の数に対して指数的に増える。

この iteration では rtlc の v2 の評価だけを変える。IR・wire・`contracts.ts`・両 frontend・v1 は変えない。

#161 の上には重ねず、main から分ける。変える関数は `safety_expressions.rs` の `eval_reference` の `Call` の腕と frame の型（`FrameBindings` と `Argument`）だけで、#161 が変える `safety_lazy.rs` の `eval_function` と、`safety_definitions.rs` の定義の要約には触れない。関数位置の参照も、`eval_function` の今の腕から `eval_reference` を通るので、ここで扱える。重なるのは文書（`docs/safety-ir-v2.md` の記録の段落、`crates/rtlc/SUPPORT.md`、`evals/README.md` の索引）とテストの file（`crates/rtlc/tests/evaluation_stack.rs`、`evals/experiments/call-by-need/sources.ts`、`tests/call-by-need/contract-test.ts`）で、先に merge された方に合わせて後の方を rebase する。#156 と #161 の腕は今のまま先に判定する。どちらも capture のない呼び出しだけを扱い、この計画は capture を持つ呼び出しだけを扱うので、対象は重ならない。

`Call` を評価する場所は `eval_reference` の腕だけではない。#142 が足した `eval_route`（`safety_expressions.rs` 1907〜1951 行）は、selector fold の body の中で累積値の参照を含む `Call` を、自分で `CallFrame::new` を呼んで評価し、値ではなく `Route` を返す。この経路の call は記録を読みも書きもしない（before と同じ work）。その call が作る frame の中で `eval` に戻った式は `eval_reference` を通るので、そこから先の LET の参照は記録の対象になる。action の `Step::Frame` / `Step::Call`（2768・2792 行）と temporal の lowering（`temporal.rs` 174・197 行）も frame を作るが、そこで評価する `Call` の式は `eval_reference` を通る。

push と remote merge は含めない。

## 改訂

r3（2026-11-30）: r2 の再レビュー（GO、要修正 1 件と文言の指摘）を受けた改訂。r2 も評価を流していない。

1. **後退したときの代わりを、原因ごとに分けて先に決めた（要修正）。** r2 は代わりを 1 つ（key を行の中に持つ形）しか置かず、どの後退がそれを選ぶかを書いていなかった。既存のセルの後退（作るときの元の解決と、frame ごとの表の field の大きさ）と、新しいセルの後退・確保の予算の超過とで、代わりを分けた。新しい miss のセルには、before に記録の処理がないことを踏まえ、測る前に導いた予算を置いた。plan 0121 の call の記録は、`v2-call-miss` に 10% の規則を当てて外れた。代わりに切り替えたら、kernel の手順・確保のテスト・故障 F7 と F10 を流し直すことも書いた（「Criterion と確保」）。
2. **世代の定義。** 世代は 1 つの要求の候補の frame の間の順序で、同一性には使わないことと、親が `None` か `CallFrame(None)` の frame の世代を書いた。
3. **`eval_route` の予測。** 「work が before と同じ」の対象から、routed call の外で capture を持つ引数なしの LET を 2 回以上参照する入力を除いた。
4. **「観測」の誤り。** 「指数的に増えるのは、LET の値が parameter か局所の束縛に依るときだけ」は誤りだった。`Inv == LET s0 == x IN LET s1 == s0 + s0 IN … sD > 0` は、`s0` が状態を読むので閉じておらず、capture もなく、内側の call は `CallFrame(None)` で走る。#156 もこの計画も候補 7 も扱わず、work は D=4 / 8 / 12 で 36 / 516 / 8,196（af420a4de）と倍々に増える。TLC は線形。主張を直し、候補 9 に足した。
5. **文言。** 転送の `Argument` が持つのは、親の frame ではなく元の frame の `Rc` である。「健全性」の 7 に、capture が再帰の間そのまま転送される LET の記録の場所は、呼び出しごとの新しい frame ではなく、外側の元の frame になることを書いた。

r2（2026-11-30）: 前提レビュー（GO、要修正）を受けた改訂。r1 は評価を流していない。変えた点と理由は次のとおり。

1. **基準を af420a4de に移した。** #142 が merge された。`eval_route` が `eval_reference` の外で `Call` の frame を作るので、「`Call` はすべて `eval_reference` の腕を通る」という前提を直し、routed call は記録の対象外で work が変わらないことを書いた（上の段落、「対照」）。試作を af420a4de に当て直し、予測の値（19 + 8D、480,024、V4 の 32N + 15）が変わらないことを確かめた。
2. **記録の行を (定義, 用途) ごとにした（指摘 R1）。** r1 は定義ごとに 1 つの key を持ち、値の用途と関数の用途の記録を同じ行に置いていた。`rekey` が要求した用途の記録だけを置き換えると、別の用途の記録が古い key のまま残り、`Op(n) == \A i \in 1..2 : LET r == [a |-> i + n] IN r.a = i + n /\ r = [a |-> i + n]` の i = 2 で i = 1 の record を返す。plan 0121 の call の記録と同じく、用途ごとに別の行と key を持たせ、「記録はその行の key に属する」を不変条件に足した。この入力を対照に、故障 F8 を足した。
3. **`reuse` の条件に対照と故障を足した（R2）。** temporal の atom は `reuse` が偽で、`LexicalSnapshot` の frame（状態をまたいで生きる）を使う（`temporal.rs` 174〜221・287〜305 行）。primed の ENABLED は next を current にして、外側の frame のまま評価する（`safety_expressions.rs` 1421〜1458 行）。どちらも `reuse` の条件がなければ古い値を返す。対照 2 つと故障 F9 を足し、r1 の「`reuse` の故障は数えない」を消した。
4. **Criterion のセルを足した（R3）。** `v2-call-miss` と `v2-call-rekey` は `Inv` から、引数も capture もない frame（`CallFrame(None)`）で呼ぶので、新しい経路に着かない。miss・`rekey`・深い転送のセルと、miss の確保の予算を足した。
5. **stack の節を足した（R4）。**
6. **capture のない呼び出しを対象から外した（R5）。** r1 は、呼び出し側の frame が引数か capture を持つとき、capture のない引数なしの呼び出しも記録していた。この issue の対象（parameter か局所の束縛に依る値）の外で、v2 の golden の work を説明なしに変えうる。後の issue に回した（「候補」の 7）。試作もこの形に直して測り直した。
7. **ほかに直したこと。**
   - エラーの論証: エラーを捕まえて評価を続ける場所（`temporal.rs` 1025〜1037 行の `build_product` の後退、selector fold のエラーの書き換え）を挙げ、どれも記録を使う評価の中で評価を続けないことを書いた（「健全性」の 2）。
   - 再帰: 再帰する引数なしの定義は外したまま、`LET r == F(n - 1) IN r + r` の形を後の issue に挙げた（「候補」の 8）。
   - 候補 6 の妨げ: 課金のない木の走査は plan 0121 のとおり `ordered`・`total`・`portable` で、#158 の `equal` ではない。
   - `old` の故障 F10 と、`@` に敏感な対照（`\A k \in 1..2 : [f EXCEPT ![k] = LET r == @ + n IN r + r]`）を足した。
   - key を求める転送の走査: 転送の `Argument` が、作るときに元の引数を 1 回解決して持つ形にし、key を求める費用を capture あたり定数にした（「key と記録の場所」）。
   - 「`CallFrame` の確保の回数は変わらない」を直した。hit は `CallFrame::new` を省くので減り、記録の表と key の確保が増える（「変えないもの」と「Criterion と確保」）。

## 観測

### 再現と計測

再現の入力は次の形で、段の数 D を変える。各段は前の段の record を 4 回読む。

```tla
---- MODULE Repro ----
EXTENDS Integers
VARIABLE x
Base(n) == [a |-> n, b |-> n + 1]
Init == x = 0
Step(n) ==
  LET r0 == Base(n) IN
  LET r1 == [a |-> r0.a + r0.b, b |-> r0.b + r0.a] IN
  LET r2 == [a |-> r1.a + r1.b, b |-> r1.b + r1.a] IN
  \* r3 .. rD も同じ形
  rD.a % 7
Next == \E n \in 0..20000 : x < 3 /\ x' = x + (Step(n) % 2) + 1
Inv == x \in 0..10
====
```

`INIT Init` / `NEXT Next` / `INVARIANT Inv` / `CHECK_DEADLOCK FALSE`、IR v2、maxWork 2^53 − 1 で、release の idealis-core に JSONL の `check-tla` を 1 回ずつ流した。状態・生成は D によらず 5 / 60,004 で、TLC 1.7.4 と同じ。時間は参考値で、判定に使わない。

|   D |  work（基準） | 時間（基準） | TLC 1.7.4 |
| --: | ------------: | -----------: | --------: |
|   4 |   292,074,617 |       4.1 秒 |    1.0 秒 |
|   5 | 1,290,524,537 |      16.9 秒 |    1.0 秒 |
|   6 |   5.65 × 10^9 |      66.6 秒 |    1.0 秒 |
|   7 |  2.46 × 10^10 |     274.5 秒 |    1.0 秒 |

- 258733c28 と cf525ec8 で、work は同じだった。af420a4de と #161 の head（fa5c82fc1）でも、D=4・5 の work は同じだった。
- 1 段ごとに work は約 4.4 倍になる。
- LET を `\E rI \in { 式 }` の束縛に書き換えると、D=7 で work 2.0 × 10^6、0.5 秒未満になる。
- 同じ鎖を operator の引数で書く（`Lift(Lift(...Base(n)...))`）と、#136 の記録が効き、work は段の数に線形になる。
- 鎖の形を変えた観測（すべて基準）:
  - scalar の鎖 `rI == rJ + rJ`（J = I − 1）は 1 段ごとに約 2 倍（D=10 で 8.6 × 10^8）。
  - 集合の鎖 `rI == {a + b : a \in rJ, b \in rJ}` はさらに速く増え、D=5 は 120 秒で終わらなかった。
  - top-level の引数なしの定義で同じ鎖を書くと、#156 の記録が効いて平ら（約 1.5 × 10^5）。
- 上の形で指数的に増えるのは、LET の値が parameter か局所の束縛に依るときである。ただし、状態だけを読む capture のない LET を、引数も capture もない frame か frame の外で重ねても指数的に増える（`Inv == LET s0 == x IN LET s1 == s0 + s0 IN … IN sD > 0` で D=4 / 8 / 12 が 36 / 516 / 8,196 work、af420a4de）。`s0` は状態を読むので閉じておらず、#156 の対象にならない。TLC は線形。この形はこの計画の対象外で、候補 9 に回す。

action の位置の LET（primed の代入を本体に持つ `\E n \in ... : x < 2 /\ LET r == F(n) IN x' = ...`）は、参照の数に比例して増える。TLC も同じく参照ごとに評価し直し（下の「TLC の扱い」）、idealis は TLC の約 1.8 倍だった。

手元のモデル 2 つ（Quint から生成した TLA+）では、このような LET を手で `\E x \in {式}` の束縛に書き換えると、431 秒が 113 秒に、3,600 秒を超えていたものが 267 秒になった。状態数は TLC と同じだった。#136・#156・#152・#153 は、どちらのモデルの work も変えなかった。

### IR の形

Rust frontend の v2 の IR（`compile-tla`、D=2）は次のとおり。`capN` は capture、`parN` は parameter、`bouN` は束縛の slot。

|  ID | 定義   | parameter / capture | body                                                                                 |
| --: | ------ | ------------------: | ------------------------------------------------------------------------------------ |
|   0 | `Base` |               1 / 0 | `[a ↦ par0, b ↦ par0 + 1]`                                                           |
|   1 | `Step` |               1 / 0 | `call#4([], [par0])["a"] % 7`                                                        |
|   2 | `r0`   |               0 / 1 | `call#0([cap0], [])`                                                                 |
|   3 | `r1`   |               0 / 1 | `[a ↦ call#2([], [cap0])["a"] + call#2([], [cap0])["b"], b ↦ …]`（`call#2` を 4 回） |
|   4 | `r2`   |               0 / 1 | 同じ形で `call#3` を 4 回                                                            |

`Next` は action の branch に直接下りて、`call#1([bou0], [])` を呼ぶ。LET は capture 1 個の定義になり、本体の中の前の段への参照は、capture を `cap0` でそのまま渡す（転送）の call になる。どの段の `cap0` も、転送をたどると `Step` の引数 0（元の引数、式は `bou0`）に着く。

action の本体に直接 LET を書いた形（`Next == \E n \in ... : LET r0 == Base(n) IN ...`）では、branch が `call#rD([], [bou0])` を呼び、frame の外（`EvalContext.frame` が `None`）から呼ばれる。内側の段の capture は、`rD` の frame の capture（式は `bou0`）に着く。

### 再利用されない理由

使い捨ての計数器（commit しない）を fa5c82fc1（#161 の head。この入力では af420a4de と同じ評価の経路を通る）の写しに入れた。`eval_reference` の `Call` の腕に着いた回数を、定義ごと・用途ごと・呼び出し側の frame の種類ごとに数えた。n は 1 値（`0..0`）に絞った。

| 定義             | 用途     | 呼び出し側の frame | D=2 | D=3 | D=4 |
| ---------------- | -------- | ------------------ | --: | --: | --: |
| `rD`（最後の段） | 関数位置 | 引数あり           |   3 |   3 |   2 |
| `rD−1`           | 関数位置 | capture あり       |  12 |  12 |   8 |
| `r0`             | 関数位置 | capture あり       |  48 | 192 | 512 |
| `Base`           | 関数位置 | capture あり       |  48 | 192 | 512 |

`Step` の評価 1 回あたりでは、段 k の定義を 4^(D−k) 回評価している（D=4 は状態が 3 つで `Step` の評価が 2 回）。#156 と #161 の記録への hit は 0 回だった。

原因は 3 つある。

1. **#156 と #161 の対象外。** #156 の腕（`eval_nonleaf`、af420a4de の `safety_expressions.rs` 1070 行）は、capture がなく、呼び出し側の frame が引数・capture を持たないことを要求する。#161 の腕（`eval_function` の `Call`）も capture がないことを要求する。どちらも、閉じた定義（`is_closed_definition`、`safety_definitions.rs` 1039 行）だけを扱う。この入力の LET は capture を 1 つ持ち、呼び出し側の frame は capture を持つ。
2. **#136 は引数の値だけを記録する。** `n` の要求は、転送をたどって `Step` の元の引数の記録に hit する。しかし LET の call は、参照のたびに新しい frame を作って本体を評価する（`eval_reference` の `Call` の腕、1150 行）。関数位置の参照（`r0.a` の `r0`）も、`eval_at` → `eval_function`（`safety_lazy.rs` 168 行の腕）→ `eval_reference` と同じ腕を通る。その値を記録する場所がない。
3. **宣言の範囲が IR で失われている。** TLA+ の LET は、宣言した場所の context に 1 つの値を持つ。後の LET の本体と IN の本体は、その context の中で評価される。IR では、LET は参照の位置ごとに呼ぶ定義になり、宣言の範囲は残らない。残っているのは、どの参照も capture の転送をたどると同じ元の引数に着く、ということだけである。

### TLC の扱い

固定 TLC（v1.7.4、revision `5a47802b`）の `Tool.java` による。

- [`evalImplLetInKind`](https://github.com/tlaplus/tlaplus/blob/5a47802b5c391f59ecdd44117981f4ff8c0656ba/tlatools/org.lamport.tlatools/src/tlc2/tool/impl/Tool.java#L1458-L1470) は、値の式の中の引数のない LET を `LazyValue` にし、後の LET と本体を、それを足した context で評価する。参照する場所がいくつあっても、宣言 1 回につき評価は 1 回である。
- [`evalAppl`](https://github.com/tlaplus/tlaplus/blob/5a47802b5c391f59ecdd44117981f4ff8c0656ba/tlatools/org.lamport.tlatools/src/tlc2/tool/impl/Tool.java#L1529-L1632) は、prime の中（`s1 == null`）・ENABLED の中・`isUncachable` では記録を読みも書きもしない。値を書くのは、初期状態の生成では constant 水準、それ以外では variable 水準以下（prime を含まない）の式に限る（TLC #113 の修正）。
- action の位置の LET（[`getNextStates` の `LetInKind`](https://github.com/tlaplus/tlaplus/blob/5a47802b5c391f59ecdd44117981f4ff8c0656ba/tlatools/org.lamport.tlatools/src/tlc2/tool/impl/Tool.java#L789-L793)）は `LazyValue` を作らず、同じ context で本体へ進む。そのため参照ごとに評価し直す。初期状態の生成の `Init` の左端の LET（[366〜370 行](https://github.com/tlaplus/tlaplus/blob/5a47802b5c391f59ecdd44117981f4ff8c0656ba/tlatools/org.lamport.tlatools/src/tlc2/tool/impl/Tool.java#L366-L370)）も同じ。

記録は値を変えないので、TLC の判定は記録の有無によらない。action の位置の LET では、この計画の after は TLC より評価が少なくなるが、値と判定は同じである。

### 探索の試作

候補 2 を写しに試作し（commit しない）、同じ入力を流した。r1 の試作は 258733c28 と fa5c82fc1 に当て、capture のない呼び出しも記録していた。r2 では capture を持つ呼び出しだけを記録する形に直して af420a4de に当て、下の表の work と rtlc・rtla-compiler のテストの結果が r1 と同じであることを確かめた。手元のモデルの値だけは r1 の試作のもので、測り直していない。下の値は結果を見た後の観測で、受け入れの条件は「仮説と予測」に、この値に合わせずに書く。試作の表は、下の「状態の設計」の (定義, 用途) ごとの 1 行ではなく、(定義, key) ごとの hash map だった。試作は要求のたびに転送をたどって元を求め、元を `Argument` に持たせていない。測った入力では、同じ定義に違う key が交互に来ることはないので、work は変わらないと見込む。

`Init == x = Step(1)`、`Next == x' = x`、`Inv == TRUE`（1 状態・2 生成）に置いた鎖の work:

|   D |      基準 | 試作 |
| --: | --------: | ---: |
|   0 |        19 |   19 |
|   1 |        60 |   27 |
|   2 |       248 |   35 |
|   4 |     4,872 |   51 |
|   6 |    94,216 |   67 |
|   8 | 1,769,480 |   83 |

試作は 8D + 19 になった。段 k が段 k − 1 を 2 回ずつ読む形（`rK == [a |-> rJ.a + rI.b, b |-> rJ.b + rI.a]`、J = K − 1、I = K − 2）でも、試作は同じ 8D + 19（D=10 で 99。基準は 860,712）だった。

記録の場所を呼び出し側の frame にした変形（候補 1）も試作した。1 段前だけを読む鎖では候補 2 と同じ work だったが、2 段前も読む形では D=4 / 6 / 8 / 10 で 127 / 363 / 1,042 / 2,979 になり、段の数に対して線形にならなかった。

再現の入力（N=20,000）:

|   D | work（試作） | 時間（試作） | 状態 / 生成 |
| --: | -----------: | -----------: | ----------- |
|   4 |    2,800,154 |      0.18 秒 | 5 / 60,004  |
|   5 |    3,280,178 |      0.28 秒 | 5 / 60,004  |
|   6 |    3,760,202 |      0.26 秒 | 5 / 60,004  |
|   7 |    4,240,226 |      0.30 秒 | 5 / 60,004  |

- 試作の rtlc のテストはすべて通った。rtla-compiler では、`call_by_need.rs` の V4（`Step(r) == LET s == ... IN ...` を N 段重ねる、#126 の V4）の 2 つのテストだけが変わった。work は 137N + 15 から 32N + 15 になった。これは plan 0121 の「候補」の表で、引数と引数のない call を記録したとき（1 + 2）の値として導いた式と同じである。TS 側の契約テストは流していない。
- 状態を読む LET、局所の束縛を capture する LET、EXCEPT の `@` を capture する LET、`RECURSIVE` の operator の中の LET は、応答が基準と同じで work が下がった。next を読む LET、ENABLED の中の LET、遅延関数を値に持つ LET は、応答も work も基準と同じだった。参照しない LET の評価エラーは、基準と同じく報告されなかった。参照した LET の評価エラーは、同じ文言だった。
- r2 で足した対照（2 つの用途を持つ LET、temporal の atom の LET、primed の ENABLED の中の LET、`@` を capture する LET）は、af420a4de の試作で応答と状態・生成が基準と同じだった。`reuse` の条件を外した写しでは、temporal の対照が liveness-violation に、primed の ENABLED の対照が 1 状態・1 生成（基準は 3 状態・4 生成）になった。`old` の key の要素を定数にした写しでは、`@` の対照が 1 状態・1 生成（基準は 4 状態・4 生成）になった。2 つの用途の対照は、試作の表が key ごとなので、F8 の検出は評価の段で確かめる。
- 手元のモデル 2 つ（上の 431 秒と 3,600 秒超のモデル）に r1 の試作を流した（上限 900 秒）。
  - 一方は 299 秒で complete（62,340 状態・3,752,732 生成、work 6.58 × 10^9）。値の大きさの上限を外した変形でも work は同じだった。
  - もう一方は 900 秒で終わらなかった。値の大きさの上限（256 節）を外した変形では 406 秒で complete（67,651 状態・2,623,886 生成）になった。
  - 試作に計数器を入れて maxWork 2 × 10^9 で止めると、後者では記録のための評価 95,468,180 回のうち 9,760,738 回が「平らでないか 257 節以上」で記録されなかった。前者は 58,720,901 回のうち 3,457,132 回。
  - どちらも、手で束縛に書き換えた版（113 秒と 267 秒）にはまだ届かない。残りの内訳と、capture のない呼び出しを外した r2 の形での時間は、この計画の評価で測る。

## 候補

速さと簡単さの順に並べる。どれも、評価順・短絡・最初に報告するエラー・要求ごとの `consume(1)`・0120 の hop の手順を変えないことを前提にする。

1. **（採らない）呼び出し側の frame に記録する（#126 の提案 2 そのまま）。** 呼び出し側の frame に、key を「定義、capture の式、その時点の locals と old」にした記録を持つ。
   - 1 段前だけを読む鎖は線形になる。
   - 2 段以上前も読む鎖では、段 k を評価する回数が、段 k を読む後の段の frame の数になり、線形にならない（試作で D=10 が 2,979）。前の値を 2 つ以上読む形は、手で書いた仕様でも生成した仕様でも普通に現れる。
   - frame の外（action の branch）と、引数も capture もない frame（`CallFrame(None)`）からの参照には、記録の場所がない。
2. **（採る）capture の元の引数で key を作り、最も近い元の frame に記録する。** capture ごとに転送をたどって元の引数を求め、その同一性を key にする。記録は、元の引数を持つ frame のうち呼び出し側に最も近いものに置く。
   - どの段からの参照も同じ元の引数に着くので、宣言の範囲の中の参照では、宣言 1 回につき評価は 1 回になる。TLC の `LazyValue` と同じ回数である。frame の外（action の branch）から同じ LET を何度も参照すると、その参照の数だけ評価する（候補 4）。
   - 影響範囲は rtlc の `safety_expressions.rs`（`FrameBindings`・`Argument` と `eval_reference` の `Call` の腕）と、work が変わるテストの期待値だけ。関数位置の用途は、元の引数の記録が使う `FunctionValue` の `Reusable` の実装をそのまま使う。1 より、key を求める処理が 1 つ多い。
3. **（採らない）引数のない LET を、引数 1 個の `Frame` に lower する（#126 の提案 3）。** 宣言の範囲が IR に残り、#136 の引数の記録だけで済む。
   - 両 frontend を変え、LET を含むすべての v2 の IR（定義の ID、正規化した構造、`fixtures/tlc-operator-sharing/analysis-*.json`、serialize の digest）が変わる。
   - 生成位置の target 解決・membership の用途・LET 内の自由な `@` の規則を、frame の引数について検査し直すことになる（plan 0121 の候補 3）。
4. **（採らない、別 issue）根の評価ごとの記録の表。** frame の外からの参照（action の branch の LET）も記録する。根の `EvalContext::new` の約 15 か所に表を渡すことになる。2 の後の測定で、frame の外の参照が支配的なら issue を立てる。
5. **（採らない、別 issue）遅延関数を値に持つ LET の関数の頭。** #161 の頭は frame が空の遅延関数だけを扱う。capture を持つ LET の遅延関数は、評価の文脈として LET の frame を持つ。それを記録すると、記録の場所の frame → 記録 → 遅延関数の frame → 親の frame → 記録の場所の frame と `Rc` が輪になり、frame が解放されない。2 の後の測定で必要なら、frame を持たない形を別に設計する。

6. **（採らない、別 iteration）LET の記録だけ値の大きさの上限を外す。** 手元のモデルの一方は、上限を外すと 900 秒超から 406 秒になった。ただし hit は大きな値を 1 work で返し、hash-cons された値を木としてたどる処理（`ordered`・`total`・`portable`）は work を課金しない（plan 0121 が上限を置いた理由）。上限を外すと、共有の多い値で、work が増えずに時間だけが指数的に増える入力を作れる。それらの走査を課金するか、共有を保ったまま走査する形にした後に、上限を別に決める。
7. **（採らない、別 issue）capture のない引数なしの呼び出しを、引数か capture を持つ frame の中で記録する。** key は定義だけで、記録の場所は呼び出し側の frame。状態だけを読む LET（TLC は `LazyValue` で 1 回にする）と、#156 が呼び出し側の frame の条件で外す閉じた定義が、frame の寿命の間 1 回になる。この issue の対象の外で、v2 の golden の work を変えうるので、変わる golden の説明と一緒に別に扱う。
8. **（採らない、別 issue）再帰する定義の中の LET。** `RECURSIVE F(_)` の `F(n) == IF n = 0 THEN 1 ELSE LET r == F(n - 1) IN r + r` では、`r` は `F` と同じ強連結成分に入り、再帰する定義になるので、この計画の対象にならない（work は n に対して指数的なまま）。Rust frontend は今この綴りを `recursive operator definitions require RECURSIVE declarations` で拒否するので、受理の形と一緒に別に扱う。
9. **（採らない、別 issue）状態だけを読む capture のない LET を、引数も capture もない frame か frame の外で重ねる形。** 上の「再現と計測」の `Inv == LET s0 == x IN …` で、work は段の数に対して倍々に増え、TLC は線形である。`s0` は状態を読むので #156 の閉じた定義ではなく、capture がないのでこの計画の対象でもない。内側の call は `CallFrame(None)` で走るので、記録の場所がなく、候補 7（引数か capture を持つ frame の中の capture のない呼び出し）でも扱えない。根の評価ごとの記録（候補 4）に、key が定義だけの行を足す形が要る。候補 4 と一緒に設計する。

ほかに同時に決める選択:

- **値の大きさの上限は #136 と同じ 256 節（`MEMO_NODE_LIMIT`）。** 理由は plan 0121 と同じで、上限のない記録は、hash-cons された値を木としてたどる処理（`ordered`・`total`・`portable`）で、課金のない指数の時間を生む。256 節を超える値の LET は今と同じ評価になる。
- **記録は、1 つの記録の場所で (定義, 用途) ごとに 1 行。** 行ごとに key を持ち、key が違う要求はその行を置き換える（plan 0121 の call の記録の `rekey`）。量化の反復で記録が増えない。
- **capture のない引数なしの呼び出しは対象にしない（候補 7）。** 閉じたものは今と同じく #156 と #161 が受け持つ。

## 状態の設計

### 対象

次をすべて満たす `Call` の要求を対象にする。

- `eval_reference` の `Call` の腕に着いた要求で、引数がなく、capture が 1 つ以上ある。`eval_route` の routed call は対象にしない。
- 定義が非再帰で、body の種類が expression。
- `ctx.reuse` が真で、`ctx.prime` が偽（ENABLED の中と temporal の atom は `reuse` が偽）。
- 用途が値（`eval`）か関数位置（`eval_function`）。membership の用途は記録しない（plan 0121 と同じ）。
- 下の key が求まり、記録の場所がある。

満たさない要求は、今と同じ評価をする。

### key と記録の場所

capture の式ごとに、key の要素を 1 つ求める。評価はせず、work も課金しない。

| capture の式                 | key の要素                                                             | 記録の場所の候補     |
| ---------------------------- | ---------------------------------------------------------------------- | -------------------- |
| `parameter` / `capture`      | 呼び出し側の frame のその binding が着く元の引数（`Argument`）の同一性 | 元の引数を持つ frame |
| `bound`                      | 呼び出し側の locals のその slot の値（`Scalar`）                       | なし                 |
| `old`                        | 呼び出し側の old の値（`Scalar`）                                      | なし                 |
| ほかの式（手書きの IR だけ） | 求めない（記録しない）                                                 | —                    |

- **元の引数は、転送の `Argument` を作るときに 1 回だけ解決して持つ。** 転送の `Argument`（式が `parameter` / `capture`）は、作るときに親の frame のその binding を引く。それが元の引数ならそれを、転送なら、その `Argument` が持つ解決済みの元を写す。元の frame の `Rc` と slot を持つので、比べるときに番地を使っても、元の frame は解放されない。slot が不正なときは元を持たない（評価の要求は今と同じ位置で `Invalid lexical reference` になる）。これで key を求める費用は capture あたり定数になり、転送の鎖の長さに依らない。作るときの費用（親の binding を 1 回引き、`Rc` を 1 つ写す）は、転送の引数を持つすべての frame に掛かるので、Criterion の `v2-forward` と深い転送のセルで測る。
- **frame の世代。** `FrameBindings` に整数の世代を持たせる。親が `None` か `CallFrame(None)`（bindings を持たない）の frame の世代は 0、それ以外は親の世代 + 1。転送は bindings を持つ親へしか進まないので、1 つの要求の元の frame はすべて、呼び出し側の frame から親をたどる 1 本の列の上にあり、その列の上で世代は呼び出し側へ向かって 1 ずつ増える。世代は、1 つの要求の候補の frame の間で最も近いものを選ぶための順序にだけ使う。別の要求の frame や、列の外の frame と比べることはなく、frame の同一性（key）にも使わない（key は元の引数の番地）。
- **記録の場所。** 候補のうち世代が最も大きい frame（呼び出し側に最も近いもの）にする。候補がない（capture がすべて `bound` か `old`）ときは、呼び出し側の frame にする。
- 呼び出し側の frame が `None` か引数・capture を持たない（`CallFrame(None)`）とき、元を持たない転送があるときは、記録の場所がない。今と同じ評価をし、エラーは今と同じ位置で出る。
- 両 frontend は、LET の capture に自由な束縛の参照（`parameter`・`capture`・`bound`・`old`）だけを置く（`docs/safety-ir-v2.md` の決定順の節）。ほかの式は手書きの IR にだけ現れる。

### 状態と事象

記録の場所の frame は、(定義, 用途) から引く表を持つ。用途は値と関数位置の 2 つ。表は最初の記録のときに確保する。各行は「key と、その key の記録」の組で、行ごとに独立する。同じ定義の値の用途と関数の用途は、別の行で、別の key を持つ（plan 0121 の call の記録と同じ）。

- （記録なし）: 行がない。
- `Evaluating`: 記録のための評価が進行中。
- `Memoized(v)`: 記録済み。
- `NotMemoizable`: 記録しない。

要求は次の順で 1 つの事象に分ける（排他）。

1. **`bypass`**: 上の「対象」を満たさない。
2. **`rekey`**: 1 でなく、その (定義, 用途) の行がないか、行の key が要求の key と違う。
3. **`demand`**: 1 でも 2 でもない。`Evaluating` の間に来た `demand` を `re-entry` と呼ぶ。

記録のための評価が終わったときの事象は、plan 0121 と同じく `done(flat)`・`done(next)`・`done(non-flat)`・`done(large)`・`error` に分ける。next を読んだかは `Arena::reads_next` で判定する（`reuse` の関数と同じ）。

### 遷移表

1 つの行の遷移。各セルは「次の状態：その要求で行うこと」。どのセルでも、要求ごとに先に call entry の 1 work を課金する。

| 状態 \ 事象     | `bypass`                   | `rekey`                                                                           | `demand`                                 | `done(flat)`  | `done(next / non-flat / large)` | `error`                        |
| --------------- | -------------------------- | --------------------------------------------------------------------------------- | ---------------------------------------- | ------------- | ------------------------------- | ------------------------------ |
| （記録なし）    | 今と同じ評価               | `Evaluating`（新しい key）：印を退避して評価する                                  | –                                        | –             | –                               | –                              |
| `Evaluating`    | 今と同じ評価               | 今と同じ評価。行に触れない                                                        | 今と同じ評価（`re-entry`）。行に触れない | `Memoized(v)` | `NotMemoizable`                 | 行を消す：エラーをそのまま返す |
| `Memoized(v)`   | 今と同じ評価。v と比べない | 行全体（key と記録）を置き換えて `Evaluating`（新しい key）：印を退避して評価する | v の写しを返す（評価しない）             | –             | –                               | –                              |
| `NotMemoizable` | 今と同じ評価               | 行全体を置き換えて `Evaluating`（新しい key）：印を退避して評価する               | 今と同じ評価                             | –             | –                               | –                              |

- `done(*)` と `error` を受け取るのは、その行を `Evaluating` にした評価だけ。
- 表を借りるのは、行を引く・置き換える・状態を書く瞬間だけで、評価の間は借りない（評価の中で同じ表に別の行が足されうる）。
- 1 つの要求が触れるのは、自分の (定義, 用途) の行だけ。別の用途の行の key と記録は変わらない。

### 状態ごとの不変条件

すべての状態で、**行の記録はその行の key に属する**。行の記録（`Evaluating` の評価、`Memoized` の値、`NotMemoizable` の判定）は、行の key を持つ要求の評価から作られたもので、key を置き換えるときは記録も一緒に置き換える。

- **（記録なし）**: その (定義, 用途) について、記録の場所の frame に値はない。
- **`Evaluating`**: この行を `Evaluating` にした評価が、ちょうど 1 つ、frame を持つ worker の stack にある。行の key は、その評価の key に等しい。
- **`Memoized(v)`**: v は、記録の場所の frame の今の寿命の間に、許された context での、行の key と用途を持つ成功した評価が、next を読まずに作った値。v は平らで、節の数は 256 以下。同じ key・同じ用途の許された要求を今の評価で行うと、v と等しい値を返す（資源の上限に当たる場合を除く）。
- **`NotMemoizable`**: 行の key と用途で、許された context の評価が、next を読んだか、平らでない値か、257 節以上の値になったことがある。`rekey` だけで出る。

### 寿命と同一性

- **元の引数の同一性。** key に入れるのは、元の引数の番地（比べるだけで、たどらない）。番地が別の引数に使い回されないことは、次の寿命の関係で保つ。
  - 元の frame はすべて、呼び出し側の frame から親をたどる 1 本の列の上にある（上の「frame の世代」）。
  - 記録の場所は、その列で呼び出し側に最も近い元の frame である。ほかの元の frame は、記録の場所の親か、さらにその親なので、記録の場所が生きている間は解放されない（子の `Argument` が親の frame の `Rc` を持つ）。
  - 記録は記録の場所の frame と一緒に解放される。番地が使い回されるのは解放の後だけなので、記録が古い番地を新しい引数と取り違えることはない。
- **元の引数の値は寿命の間変わらない。** 元の引数は、自分の式・locals・old・親の frame と、要求の current / next / prime で評価する。許された context（`reuse` が真、`prime` が偽）では、current は根の評価の current のまま変わらない（plan 0121 の「frame と寿命」）。next は action の評価の途中で増えるが、next を読んだ評価は `NotMemoizable` になるので記録に入らない。
- **定義の値は key で決まる。** 定義の本体は、locals を空、old を `None` にして評価が始まる（`eval_reference` の `Call` の腕）。本体が読めるのは、capture、状態、next、prime の印と、本体の中の束縛だけである。引数はない。capture は key の要素が決め、状態は寿命の間変わらず、next と prime は記録の条件で除く。
- **`Rc` の輪を作らない。** 記録が持つのは `Scalar` と平らな所有の値（`FlatFunction`）だけで、frame を持たない。遅延関数（`FunctionValue::Lazy`）は平らでないので記録しない（候補 5）。転送の `Argument` が持つ元の frame の `Rc` は親の向きだけで、親は子を持たない。
- **状態をまたぐ frame。** frame は、temporal の atom の `LexicalSnapshot` を除いて、1 つの根の評価より長く生きない（plan 0121）。`LexicalSnapshot` の frame は lowering で作られ、状態をまたいで atom の評価に使われる。atom の評価は `reuse` が偽なので、その frame の表を読みも書きもしない。lowering の文脈（`EvalContext::new(&[], &[])`）が表に書く値は、状態を読まない値だけである。primed の ENABLED も、next を current にした評価を外側の frame のまま行うが、`reuse` が偽で表に触れない。どちらも `reuse` の条件が健全性を担うので、対照と故障 F9 で検査する。

### 並列の評価器

frame は 1 つの worker の中で作られて捨てられ、thread をまたがない（plan 0121 の「並列の評価器」）。記録の表は frame の中の `RefCell` で、worker の中に閉じる。記録の `Scalar` は、その worker の arena（fork か base）で有効で、merge の前に frame はすべて drop されている。`Arena` には何も足さない。

### 実装の形

- 記録の判定・key を求める処理・表の操作は `#[inline(never)]` の関数に分け、`eval_reference` の再帰の経路の stack frame を大きくしない（plan 0121 と同じ）。
- 表は `RefCell<Option<HashMap<(定義, 用途), 行>>>` にし、記録しない frame では確保しない。

## 健全性

hit が返す値は、同じ位置で新しく評価した値と等しい。

1. **key が値を決める。** 上の「寿命と同一性」による。
2. **評価の順とエラー。** miss の評価は今と同じ手順で、同じ work とエラーになる。エラー（評価エラー、`Assert` の失敗、予算切れ、深さの上限）は記録せず、行を消すので、次の要求はもう一度評価して同じエラーを返す。`Evaluating` のまま残る行はない。成功をエラーに、エラーを成功に置き換えない。ただし深さの上限は下の 6。
   - エラーを捕まえて評価を続ける場所は、評価器の中では `temporal.rs` 1025〜1037 行だけである。`build_product` の分けた構成がエラー（`protocol`・`value`、予算の残る `evaluation-budget`）で終わると、元の構成で作り直す。その中で式を評価するのは atom と ENABLED で、どちらも `reuse` が偽なので表を読みも書きもしない。
   - selector fold（`eval_selector_fold`、1901・1902 行）はエラーを fold の拒否に書き換えるが、`Err` のまま返して検査を止める。`safety_values.rs` の `advance_selection`・`exempt_singleton`・`require_comparable_members` が捕まえるのは値の操作のエラーで、式を評価しない。
   - したがって、記録を使う評価の中で、エラーの後に同じ frame の評価を続ける場所はない。続けたとしても、エラーの行は消えているので、次の要求は評価し直す。
3. **遅延の性質。** 記録するのは要求された LET だけで、key を求めるときに capture も本体も評価しない。参照されない LET は今と同じく評価されず、その評価エラーも出ない。
4. **ENABLED・temporal の atom・prime。** ENABLED の中と temporal の atom（`reuse` が偽）、prime の中では記録を読みも書きもしない（TLC の `evalAppl` と同じ）。primed の ENABLED は next を current にして外側の frame のまま評価し、atom は状態をまたぐ frame を使うので、この条件がなければ古い値を返す（「寿命と同一性」の最後の項）。本体が prime を含むか next を読むと `NotMemoizable` になる。prime の外で記録した値を、prime の中の参照（`r'`）が読むことはない。
5. **初期状態。** Init では current が空で、変数の読み取りは next の読み取りになる。記録できるのは変数を読まない値だけで、TLC の初期状態での constant 水準に当たる。
6. **深さの上限。** hit は本体を評価しないので、本体の評価だけが入れ子の上限（`Safety evaluation nesting exceeds 256`、再帰の 128）に当たる参照が、hit で成功に変わりうる。この上限は rtlc の stack の制限で TLC にはない。plan 0121・0135 と同じく、深さの拒否が起きた要求だけは結果が変わってよく、そのときの期待値は TLC で決める。
7. **再帰。** 非再帰の定義だけを対象にする（再帰する定義の中で自分を呼ぶ LET は候補 8）。手書きの IR が capture の式に同じ定義の call を書いたときだけ再入が起こり、`re-entry` か `Evaluating` の `rekey` で今と同じ評価をする。再帰する operator の中の、再帰しない LET の記録の場所は、capture の元で決まる。capture が再帰の呼び出しの間そのまま転送される（再帰の呼び出しの実引数が parameter そのもの）なら、元は外側の最初の呼び出しの frame の引数で、記録の場所はその frame になり、再帰の各段の参照が同じ行を使う。key（元の引数）が同じなので値も同じである。capture が再帰の段ごとに変わる値（`n - 1` など）に着くなら、元はその段の frame の引数で、記録の場所は段ごとの frame になる。
8. **selector fold。** `eval_route` の routed call は記録を読みも書きもせず、今と同じ評価と work になる。routed call が作る frame は、その中で `eval` に戻った式の記録の場所になりうるが、それは通常の frame と同じ規則に従う。
9. **並列と fork。** 上の「並列の評価器」による。並列の検査の work は、今と同じく worker の分け方に依る。

## work の課金

#136・#156 と同じ規則にする。

- 要求のたびに、call entry の `consume(1)` を今と同じ位置で課金する。hit も 1 work。
- miss は今と同じ評価で、同じ work を課金する。key を求める処理と記録には work を使わない。
- hit で省くのは、本体の評価と、その中の capture の要求（hop ごとの `consume(1)` を含む）である。

上の鎖（`Init == x = Step(1)`）の after の work は、規則から次のように導ける。

- 段 k の本体の評価（段ごとに 1 回）: record の 2 つの field の `tick` が 2、前の段への参照 4 つの call entry が 4（1 回は miss、3 回は hit）。
- `n` の要求: `Base` の 2 つの field が `n` を 1 回ずつ要求する。転送の鎖は段ごとに 1 hop 長くなり、hop ごとに `consume(1)` を払うので、段ごとに 2 増える。
- したがって W(D) = W(0) + 8D。W(0) = 19 は before と同じ（D=0 は LET を 1 回しか参照しない）。
- 2 段前も読む形も、段ごとの参照が 4 つ（前の段へ 2、2 段前へ 2）で、2 段前は記録の場所が同じなので hit になる。W(D) = 19 + 8D。
- `Step` の本体で最後の段を R 回参照すると、W(D, R) − W(D, 1) = R − 1（参照ごとの call entry）。before では、この差は段の数とともに増える（D=2 で 478、D=6 で 188,414）。

## 仮説と予測

この節は「探索の試作」の観測の後に書いた。値は試作の出力ではなく、上の課金の規則から導き、after の評価を流す前に固定する。

- 再現の入力（N=20,000）の D=4〜7 で、状態・生成は before と同じ 5 / 60,004。
- 同じ入力で、after の W(D + 1) − W(D) は D=4〜6 で一定で、8 × 60,003 = 480,024 に等しい（`Step` の評価は x < 3 の 3 状態 × 20,001 回 = 60,003 回で、1 回あたり段ごとに 8）。
- 同じ入力の D=7 の after は、D=4 の before の work より小さい。
- `Init == x = Step(1)` の鎖と 2 段前も読む形で、D=1〜8 の after の work が 19 + 8D に等しく、maxWork をその値にすると complete、1 小さくすると bounded/work。
- 参照の数の恒等式 W(D, R) − W(D, 1) = R − 1 が、D=2 と 6、R=3 で成り立つ。
- #126 の V4 は 32N + 15 になる（plan 0121 の「候補」の表の 1 + 2 の式）。V1・V2・V3・`sharing-work-k` は before と同じ。
- 「対照」の入力は before と同じ応答で、work が同じと書いた入力は work も同じ。selector fold の routed call を含む既存の入力（`crates/rtlc/tests/fold_order.rs` と #142 の契約テスト）は、work も before と同じ。ただし、routed call の外で capture を持つ引数なしの LET を 2 回以上参照する入力は除く（その参照は記録の対象で、work が下がりうる）。

## テスト

テストを先に置き、af420a4de で意図した理由で失敗すること（Red）を記録する。対照は before でも通る。期待値は TLC と上の課金の規則から決め、after の出力を写さない。

### Red

`crates/rtla-compiler/tests/call_by_need.rs`（Rust frontend → rtlc、既存の `exact_work_cells` の形）に置く。

- `let_chains_that_read_a_parameter_cost_eight_work_per_level`: `Init == x = Step(1)` の鎖の D=1, 2, 4, 6, 8 が、19 + 8D で complete、1 小さい予算で bounded/work。before は D=1 で 60。
- `let_chains_that_read_two_earlier_levels_are_evaluated_once_per_declaration`: 2 段前も読む形の D=2, 4, 6, 10 が 19 + 8D。候補 1 の形（記録の場所を呼び出し側の frame にする）では成り立たない。
- `let_chain_references_cost_one_work_each`: W(D, 3) − W(D, 1) = 2 が D=2 と 6 で成り立つ。before は 478 と 188,414。
- `let_chains_in_an_action_body_stay_linear`: action の本体に直接置いた鎖（`Next == \E n \in 0..0 : LET r0 == Base(n) IN ... IN x' = rD.a % 2`、`Init == x = 0`）の W(D + 1) − W(D) が D=2〜6 で一定。frame の外から最後の段を 1 回参照し、内側は最後の段の capture を記録の場所にする。
- `let_chains_under_a_binder_stay_linear`: operator の中の `\A i \in 1..3 : LET v == i + n IN LET w == v + v IN ...` の形（capture が `bound`）で、W(D + 1) − W(D) が一定。
- 既存の V4 の 2 つのテスト（`v4_let_record_layers_cost_one_hundred_thirty_seven_work_per_level` と `layers_next_to_the_nesting_limit_keep_their_work_formulas` の V4 25）を、32N + 15（V4 25 は 815）に変える。名前も式に合わせる。

### 対照（before と同じ応答）

Rust のテストに置き、状態・生成は固定 TLC で採取する。work を「同じ」と書いたものは before の work と比べる。

| 入力                                                                                                                                                                                                                  | 確かめること                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| next を読む LET（`Op(n) == LET r == x' + n IN \/ (x' = 1 /\ r = 1 + n) \/ (x' = 2 /\ r = 2 + n)`）                                                                                                                    | 状態・生成と work が同じ                                            |
| prime の外と中で同じ LET を読む（`LET r == x + n IN r = x + n /\ x' = x + 1 /\ r' = x + 1 + n`）                                                                                                                      | 状態・生成が同じ                                                    |
| ENABLED の中の LET                                                                                                                                                                                                    | 状態・生成と work が同じ                                            |
| 状態を読み capture を持つ LET（`LET r == x + n IN LET s == r + r IN s + s`）                                                                                                                                          | 値が状態に従い、状態・生成が同じ                                    |
| 参照しない LET の評価エラー（`LET bad == CHOOSE y \in {} : TRUE IN LET ok == n + 1 IN ok`）                                                                                                                           | complete、work が同じ                                               |
| 参照した LET の評価エラー（`CHOOSE` の失敗と `Assert` の失敗）                                                                                                                                                        | 同じ文言のエラー                                                    |
| `RECURSIVE` の operator の中の LET                                                                                                                                                                                    | 状態・生成が同じ                                                    |
| 局所の束縛を capture する LET（`\A i \in 1..3 : LET v == i + n IN v = i + n`）                                                                                                                                        | 状態・生成が同じ（束縛の値ごとに別の key）                          |
| 同じ記録の場所に違う元が着く LET（`Op(a, b) == LET G(p) == LET q == p + 1 IN q + q IN G(a) + G(b)` を a ≠ b で。`q` の capture は `G` の引数を転送して `Op` の 2 つの引数に着き、記録の場所はどちらも `Op` の frame） | 値と状態・生成が同じ（`rekey` を通る）                              |
| EXCEPT の `@` を capture する LET（`Op(n, f) == \A k \in 1..2 : [f EXCEPT ![k] = LET r == @ + n IN r + r][k] = 2 * (f[k] + n)`。k ごとに `@` が違い、`n` の元は同じなので、記録の場所と行は同じで key だけが変わる）  | 状態・生成が同じ                                                    |
| 2 つの用途を持つ LET（`Op(n) == \A i \in 1..2 : LET r == [a \|-> i + n] IN r.a = i + n /\ r = [a \|-> i + n]`。`r.a` は関数位置、`r = ...` は値の用途）                                                               | 状態・生成が同じ                                                    |
| temporal の atom の中の LET（`Init == x = 0`、`Next == x' = (x + 1) % 4`、`Spec == Init /\ [][Next]_x /\ WF_x(Next)`、`P(c) == []<>(LET r == x + c IN r = c + 3)`、`PROPERTY P(1)` を `Prop == P(1)` として）         | complete（TLC も性質が成り立つ）、状態・生成が同じ                  |
| primed の ENABLED の中の LET（`A(n) == LET r == x + n IN r = x + n /\ x' = (x + 1) % 3 /\ (ENABLED (r = x + n /\ x' = x))'`、`Next == A(1)`。Rust frontend は受理する。TS frontend が拒否したら IR を直接組む）       | 状態・生成が同じ（3 状態・4 生成）                                  |
| selector fold の body の中で、累積値を含む call と含まない LET を参照する                                                                                                                                             | 状態・生成が同じ、routed call の work が同じ                        |
| 遅延関数を値に持つ LET（`LET f == [i \in 0..n \|-> ...] IN f[0] + f[n]`、参照しない key は評価エラー）                                                                                                                | 状態・生成と work が同じ                                            |
| 257 節以上の値の LET（256 要素の集合を 2 回参照）と、256 節の値（255 要素）                                                                                                                                           | 257 節は work が同じ、256 節は記録される                            |
| membership の用途の LET（`x \in S` の `S` が LET）                                                                                                                                                                    | work が同じ                                                         |
| capture のない定義（閉じたもの・状態を読むもの）を、引数を持つ operator の中、引数も capture もない frame、frame の外から 2 回ずつ参照する                                                                            | work が同じ（候補 7 を入れていない。#156・#161 の範囲は変わらない） |
| v1 の IR の同じ入力（鎖と 2 段前も読む形）                                                                                                                                                                            | work が同じ                                                         |

### 入れ子の上限

`crates/rtlc/tests/evaluation_stack.rs` に、IR を直接組んで置く。

- 浅い位置で LET を 1 回参照した後、本体の評価が上限を超える深い位置で同じ LET を参照する。after は complete（hit）、before は `Safety evaluation nesting exceeds 256`。期待値は TLC（深さの上限がない）で決め、「健全性」の 6 の変わってよい要求として扱う。
- 深い位置の参照が先なら、エラーは記録されず、after も before と同じ拒否になる。

### TS/Rust frontend と native/Wasm

- `evals/experiments/call-by-need/sources.ts` に鎖と 2 段前も読む形の入力を足し、`tests/call-by-need/contract-test.ts` で 4 つの経路（TS frontend → Wasm / native、Rust frontend → Wasm / native）に流す。各経路で W で complete、W − 1 で bounded/work、経路間で W が一致することを確かめる。TS frontend が入力を拒否したら、受理される形に替え、評価の前に条件の変更として追記する。
- `sources.ts` の `closedForm` の V4 を slope 32 に変える。
- `CheckSafetyParallel`（workers 2 と 4）で、再現の入力の D=4・N=1,000: complete、状態・生成が逐次と同じ。work は fork の分け方に依るので比べない。

### 期待値が変わる既存のテスト

V4 の 2 つのテストと、TS 側の契約テスト・golden のうち、capture を持つ引数なしの LET を 2 回以上参照する入力の work だけを更新する。更新するたびに、該当する参照を IR で示す。状態・生成・値・エラーの文言・上端の段数が変わる行が出たら、実装を直すか、評価の前に条件の変更として追記する。

### Criterion と確保

`v2-call-miss` と `v2-call-rekey`（`bench-inputs-0121.py`）は `Inv` から、引数も capture もない frame（`CallFrame(None)`）で呼ぶので、この計画の経路に着かない。r1 のセルの組では、新しい経路の費用を測れなかった。次のセルを足し、plan 0121 と同じ kernel の手順（before / after / after / before、3 回のうち 2 回の規則）で流す。

| セル             | 入力                                                                                 | 測るもの                                                                     |
| ---------------- | ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------- |
| `v2-let-miss`    | `Op(p) == \A i \in 1..64 : LET v == i + p IN v >= 0`、`Inv == Op(x)`、`x \in 0..255` | 毎回 key が変わる miss（`bound` と元の引数の key、行の置き換え、key の確保） |
| `v2-let-rekey`   | `Op(a, b) == LET G(q) == LET r == q + 1 IN r + r IN G(a) + G(b)` を 64 回並べる      | 同じ記録の場所で元が交互に変わる `rekey`                                     |
| `v2-let-forward` | 40 段の転送（`F1(a) == F2(a)` … `F40(a) == LET v == a + 1 IN v + v`）を 64 回呼ぶ    | 転送の `Argument` を作るときの元の解決と、深い位置の key                     |
| `v2-let-chain`   | 「再現と計測」の鎖の D=6、`Init == x \in 0..255`                                     | hit の経路                                                                   |

既存の `v2-hit`・`v2-call-miss`・`v2-call-rekey`・`v2-forward`・`v2-no-repeat`・`v2-function-argument` も流す。`v2-forward` は、転送の `Argument` を作るときの解決の費用をすべての call で払うので、後退を見る主なセルである。

**確保の予算（測る前に置く）。** `crates/rtlc/tests/` に、`argument_forwarding_allocations.rs` と同じ数える allocator を使うテストを置き、確保の回数を数える。

- `v2-let-miss` の形で、miss 1 回あたりの確保は before より 1 回以下だけ多い（行の key の確保）。
- 記録の場所 1 つあたりの表の確保は、最初の 1 回と、行の数が倍になるたびの 1 回だけ。
- 記録しない frame（記録の場所にならない frame）と、capture のない呼び出しの確保は before と同じ。
- hit は before より少ない（`CallFrame::new` を省く）。

**新しいセルの時間の予算（測る前に置く）。** `v2-let-miss`・`v2-let-rekey`・`v2-let-forward` の before には記録の処理がないので、after は必ず遅くなる。plan 0121 の call の記録は、同じ形の `v2-call-miss` に 10% の規則を当てて外れた。これらのセルには 10% の規則を当てず、次の予算を Criterion を流す前に決める。

- 確保のテストで、before の miss 1 回あたりの確保の回数 A を先に数える（`CallFrame::new` の `Rc` と binding の `Vec`、capture の `Argument` の locals の `Vec` と式の `Arc` など。A は 4 以上の見込み）。
- after が miss 1 回に足すのは、確保 1 回（key）・hash 1 回と表の探索 1 回・`reads_next` の退避と戻し・節の数の確認で、確保以外は定数の小さい操作である。
- 予算は after / before ≤ (A + 1) / A + 0.05。A = 4 なら 1.30。A は確保のテストの値をそのまま使い、Criterion の結果を見て変えない。
- `v2-let-chain`（hit の経路）と既存のセルには、今までどおり 10% の規則を当てる。

**後退したとき。** どの後退がどの代わりを選ぶかを、先に決めておく。後退は 3 回のうち 2 回で再現したものだけを数える。

| 後退                                                                                                                       | 原因の見込み                                                                                                                      | 代わり                                                                                                                                                      |
| -------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 既存のセル（主に `v2-forward`。ほかに `v2-hit`・`v2-no-repeat`・`v2-function-argument`）の 10% 以上の後退                  | 転送の引数を持つすべての `CallFrame::new` で元を解決する費用と、frame ごとの表の field（`RefCell<Option<HashMap>>` で約 56 byte） | (A) 元の解決を、最初に key を求めるときまで遅らせ、転送の `Argument` に一度だけ持つ（`OnceCell` の形）。表は 1 つの pointer（`Option<Box<…>>`）の後ろに置く |
| 新しい miss・`rekey` のセル（`v2-let-miss`・`v2-let-rekey`・`v2-let-forward`）が上の予算を超える、または確保の予算を超える | key の確保と、hash map の行                                                                                                       | (B) capture が 2 つ以下の key を確保せずに行の中に持ち、行は小さい `Vec` を線形に探す                                                                       |
| 両方                                                                                                                       | —                                                                                                                                 | (A) と (B) を両方入れる                                                                                                                                     |

- 代わりに切り替えたら、kernel の手順（全セル、before / after / after / before）、確保のテスト、故障 F7 と F10（key の作り方に依る故障）を流し直す。状態・事象・遷移表と、予測の work は変えない。
- 代わりでも後退が消えなければ、この形では採用しない。測った値と確保の回数を記録して設計に戻り、前提レビューを受け直す。

### stack

記録の処理と、転送の `Argument` の元の解決で、評価の 1 段あたりの stack が増えうる。0119・0120・0121 の条件を after で測り直す。

- 0119 の `evals/experiments/call-depth/stack-harness/` と `stack.ts` を after で流す。大きさは 0120 の境界（受理される最大と次）を使い、境界が動いたセルは記録して大きさを直す。
- 条件は 0119 と同じ: 受理される最大の大きさでの最小の stack が、release で 1,024 KiB 以下、debug で 6,144 KiB 以下。
- `crates/rtlc/tests/evaluation_stack.rs` の `calls_reach_the_nesting_limit_within_the_required_stack` と `forwarded_captures_reach_the_nesting_limit_within_the_required_stack`（と同じ file のほかのテスト、`parallel_stack.rs`）が、after で debug と release とも通る。この 2 つには、capture を持つ引数なしの LET を各段に置いた形（記録の経路を通る形）を足す。
- Wasm の上端は `evals/experiments/call-by-need/wasm-ceiling-0121.ts` と `browser-ceiling-0121.ts` の手順で測り、0119 の規則（上端の深さが 512 以上）を満たす。製品の after は、全セルで受理の最大を complete で受理し、次の大きさを型付きで拒否する（`RuntimeError` と `RangeError` は 0 件）。
- 記録の判定・key・表の操作は `#[inline(never)]` の関数に置く（「実装の形」）。stack の条件を満たさなければ採用しない。

## 人工故障

Green の後に scratch の写しへ 1 つずつ植え、Red と対照を流す。どれも commit しない。見逃した故障があれば採用せず、検出する対照を次の評価の前に追記する。

| 故障                                               | 植え方                                                                                                    | 期待する検出                                                                              |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| F1 記録の場所を呼び出し側の frame にする（候補 1） | 最も近い元の frame の代わりに、常に呼び出し側の frame を使う                                              | 2 段前も読む形の Red                                                                      |
| F2 `bound` の値を key に入れない                   | `bound` の capture の key の要素を定数にする                                                              | 局所の束縛を capture する対照で状態が変わる                                               |
| F3 hit を課金しない                                | hit の call entry の `consume(1)` を外す                                                                  | 鎖の Red の exact work                                                                    |
| F4 next を読んだ評価を記録する                     | `reads_next` の確認を外す                                                                                 | next を読む対照で生成が変わる                                                             |
| F5 prime の中でも記録を使う                        | `ctx.prime` の確認を外す                                                                                  | prime の外と中で同じ LET を読む対照で状態が変わる                                         |
| F6 大きさの上限を外す                              | `MEMO_NODE_LIMIT` の確認を外す                                                                            | 257 節の対照の work                                                                       |
| F7 転送をたどらず、capture の式を key にする       | 元の引数の代わりに、呼び出し側の capture の式（slot 番号）を key にする                                   | 同じ記録の場所に違う元が着く対照で値が変わる                                              |
| F8 `rekey` が要求した用途の記録だけを置き換える    | (定義, 用途) ごとの行をやめ、定義ごとに 1 つの key を持たせ、`rekey` で要求した用途の記録だけを初期化する | 2 つの用途を持つ LET の対照で、i = 2 の `r = ...` が i = 1 の record を返し、状態が変わる |
| F9 `reuse` の条件を外す                            | 対象の条件から `ctx.reuse` を外す                                                                         | temporal の対照が liveness-violation になる。primed の ENABLED の対照で状態が変わる       |
| F10 `old` の値を key に入れない                    | `old` の capture の key の要素を定数にする                                                                | `@` の対照で状態が変わる                                                                  |

エラーを記録する故障は数えない。評価器の中でエラーの後に評価を続けるのは temporal の `build_product` の後退だけで、そこは `reuse` が偽で表に触れない（「健全性」の 2）。F9 と F10 は、r2 の前に af420a4de の試作の写しで植え、上の対照が検出することを確かめた（「探索の試作」）。

## 変えないもの

- IR・wire・`contracts.ts`・両 frontend・v1 の評価。
- #136 の引数の記録、#156 と #161 の記録の対象と条件。
- 動的評価の上限（256 / 128）と数え方、0120 の転送の hop の手順。
- membership の用途の評価。
- `Arena` の field。`CallFrame` の確保は変わらないとは言えない。hit は `CallFrame::new`（引数か capture を持つ frame では `Rc` の確保 1 回と binding の `Vec`）を省くので減り、記録の場所ごとの表と、`rekey` ごとの key が増える。増える側の予算は「Criterion と確保」に置く。

## 記録と完了条件

run は追記のみ。`evals/runs/0136-*` に、source / binary の sha256、入力・driver・実行順・予算・host・終了コードを保存し、失敗も残す。記録する時点で、実行したホストの絶対パスとユーザー名を placeholder に置き換える。

予定する run:

- `0136-red`（af420a4de の Red と対照）
- `0136-tlc`（鎖・2 段前も読む形・対照の TLC のログ）
- `0136-repro`（再現の入力の D=4〜7 を before と after で。release の JSONL の実行ファイルを先にビルドし、build・test・計測を同時に流さない。after は各 3 回、before は D=4・5 を各 3 回、D=6・7 を各 1 回。work・状態・生成・elapsed time を記録する）
- `0136-paths`（4 経路と並列）
- `0136-faults`
- `0136-kernel`（Criterion と確保。「Criterion と確保」のセルと予算）
- `0136-stack`、`0136-wasm-ceiling`（「stack」の条件）
- `0136-audit`（期待値を変えたテストの一覧と、それぞれの参照の IR）

終了前に次を実行する。

- `cargo fmt --check` と `cargo clippy --all-targets --locked -- -D warnings`（rtlc・rtla-compiler・idealis-core）
- `just rtlc-test`、`just compiler-test`
- `just portable-build` / `just portable-test`
- `just safety-test`、`just wasm-test`、`just check`
- `just support-check`
- `evals/experiments/call-by-need/sources.ts` を変えるので `just evaluate` / `just replay-evaluation`

次の文書を更新する。

- `docs/safety-ir-v2.md`: 「評価と検証」の記録の段落（引数の値の記録と、引数のない呼び出しの記録）と、検証範囲の段落
- `docs/rust-frontend.md` の v2 の actual / capture の段落
- `crates/rtlc/SUPPORT.md` と `crates/rtlc/README.md` の記録の項目、`crates/idealis-core/README.md` の v2 の段落
- `evals/iterations/0136-let-values.md` と `evals/README.md` の索引

TS のライブラリの source（`packages/idealis/src`）は変えないので `just mutation` は対象外とし、その理由を記録する。PR の本文は #126 を参照し、候補 4〜9 を issue にしたらそれを参照する。

次がそろったときに採用する。

- Red から Green。「仮説と予測」がすべて成り立つ。
- 状態・生成・値・エラーの文言が、すべての入力で before と同じ（入れ子の上限の行を除く）。
- 対照の work が、「同じ」と書いた入力で before と同じ。
- F1〜F10 がそれぞれ、挙げたテストで検出される。
- 期待値を変えたテストが、すべて「期待値が変わる既存のテスト」の理由で説明できる。
- Criterion で、既存のセルと `v2-let-chain` に 10% 以上の後退が再現せず、新しいセルが時間の予算を守り、確保の予算を守る（代わりに切り替えたときは、切り替えた後の測り直しで）。
- stack の条件を満たす。
