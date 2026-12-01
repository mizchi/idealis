# 0130: 要素を選ぶ形（selector）の集合 fold を、record・文字列を含む要素でも受理する

[#139](https://github.com/mizchi/idealis/issues/139)の計画。基準は 0d2fca12（origin/main）。[#101](https://github.com/mizchi/idealis/pull/101)（[plan 0089](0089-record-fold-order.md)、[iteration 0089](../iterations/0089-record-fold-order.md)）は、TLC の intern ID がなくても結果が TLC と同じになる 3 つの形（S・R0・R1）だけを受理した。step が `IF` / `CASE` で、選ばれない枝が累積値をそのまま返し、選ばれる枝が累積値を読まない fold は `Dependent` に分類され、要素が 2 個以上で文字列・record を含むと拒否される。この iteration では issue の候補 1 だけを入れる。変えるのは rtlc の fold の分類と評価だけで、IR・wire・`contracts.ts`・両 frontend は変えない。今受理される入力の結果・work・IR も変えない。push と remote merge は含めない。

#139 の「期待」のうち、再現 1・2 の形はこの iteration で受理し、再現 3（数える・`/\`・max）は拒否のまま残る。そのため、この変更の PR は #139 を参照するだけで閉じない。候補 2 は、再現 3 の 3 つの例を載せた follow-up の issue を立てて #139 から参照する（前提レビューの後、指摘 6）。

## 観測

### 今の拒否

0d2fca12 の Rust の API（parse → `compile_with_options` の v1 / v2 → `SafetyProgram::check`）で、使い捨ての probe（commit しない）を流した。

- issue の再現 1（`PickOne`、選ばれる要素は 1 個）、選ばれる要素が 0 個の同じ形、再現 2（`PickMany`、同じ tag の要素が 2 個で値は整数）、Quint の `match` を下ろした形（下の「selector と認める形」）、variant を `[tag |-> ..., value |-> ...]` の record で書いた同じ形、文字列を含む tuple の集合で選ぶ形は、v1・v2 とも `check` が順序の拒否を返した（record の文言、tuple だけ文字列の文言）。
- issue の対照（`PickRecord`）と、累積値を捨てて要素を返す `Last(a, e) == e` も、同じ文言で拒否される。
- 拒否は `check_fold_order` の走査で body を評価する前に起きる。`classify` は今の 3 分類（`Constant`・`Union`・`Dependent`）で、これらの body はすべて `Dependent` になる。

IR の形（両 frontend の IR は `goldenFrontendParity` の検査で正規化して一致する）:

- v1: `CASE p -> e [] OTHER -> g` は `if(p, e, bound 0)`。`OTHER` のない `CASE` は最後の `alternative` が `unmatched-case` の `if` の連鎖。入れ子の `IF` は入れ子の `if`。LET の定義と LET の lambda は呼び出し位置に展開され、`LET λ(id) == g IN λ(VariantGetUnsafe("T", e))` は `bound 0` になる（引数は消える）。
- v2: fold の body は `call(d, [bound 0, bound 1], [])` で、定義 d の body が上と同じ木を `parameter 0`（累積値）・`parameter 1`（要素）で持つ。LET の値は使う位置の `call(d', [], [captures])`、Quint の腕の lambda は `call(λ, [at(parameter 1, "T")], captures)` になる。累積値を返す腕は `call(λ, [...], [parameter 0])` で、λ の body は `capture 0` だった。Quint の `_ =>` の腕（`[] OTHER -> (LET λ(id) == g IN λ({}))`）は、v1 で `bound 0`、v2 で `call(λ, [set []], [parameter 0])`（λ の body は `capture 0`）になる（前提レビューの probe）。
- `Variant(t, v)` は `{t}` を domain とする `function`、`VariantTag(e)` は `variant-tag`、`VariantGetUnsafe("T", e)` は `at(e, "T")` に下りる。
- v1 は operator と LET の lambda を展開し、v2 は `call` のまま残す。そのため、`call` の中まで見ない分類は v1 と v2 で分かれる。前提レビューの probe で次の 3 つを確かめた（指摘 2）。
  - 条件のある Quint の腕（`LET L0(v_1) == IF v_1 > 0 THEN v_1 ELSE g IN L0(...)`）。v1 は `bound 0` を葉に持つ入れ子の `if`、v2 は body が `if(gt(parameter 0, 0), parameter 0, capture 0)` の `call`。
  - 累積値を受け取って捨てる `call`（`K(u, w) == w` で `K(acc, e.p)`）。v1 は `at(bound 1, "p")` に展開され、v2 は `call(K, [parameter 0, ...])` のまま。
  - (累積値, 要素) を別の operator へそのまま渡す callback（`Pick(g, e) == Inner(g, e)`）。v2 では定義の body が `call(Inner, [parameter 0, parameter 1])` になる。

### frontend と module

- TS frontend は `EXTENDS` を Naturals・Integers・Sequences・FiniteSets・Apalache に限り、`Variants` を `modules or EXTENDS` で拒否する（`packages/idealis/src/tla-safety.ts`）。`Variants` を使う入力は Rust frontend だけで検査できる。TS の経路は、variant を `[tag |-> "T", value |-> v]` の record で書いた入力で確かめる。
- Apalache の `src/tla/Apalache.tla` は、v0.62.4 の tag でも、固定済みの 0.56.1 と同じ sha256 `a9115b404e72c58fd085f81bc59cc918f8adac49feabfb57f8e285bc7ab5cfac` だった。`ApaFoldSet(Op, v, S)` は `CHOOSE x \in S: TRUE` の要素 w を取り、`ApaFoldSet(Op, Op(v, w), S \ {w})` へ進む。TLC の正規化した順の先頭から畳むので、TLC の比較の昇順に処理する（`fold-set-integers` のログは `<<-7, -2, 0, 1, 3>>`）。
- `src/tla/Variants.tla` は v0.62.4 と v0.63.0 で byte 単位で同じで、sha256 は `d29b8c6b11703c69a0b930b2ef09aa3f16a82ef7a7b74aac276cdd9801f239b0`。`Variant(__tagName, __value) == [t \in {__tagName} |-> __value]`、`VariantTag(__variant) == CHOOSE __tag \in DOMAIN __variant: TRUE`、`VariantGetUnsafe(__tagName, __variant) == __variant[__tagName]`。TLC の variant は、domain が文字列 1 個の関数である。EXTENDS は持たない。
- Quint の `fold` は `LET __QUINT_LAMBDAn(acc, e) == ... IN ApaFoldSet(__QUINT_LAMBDAn, init, S)`、`match` は `CASE VariantTag(e) = "T" -> LET λ(x) == ... IN λ((VariantGetUnsafe("T", e))) [] ...` に下りる（`fixtures/quint-generated/generated/SetFold.tla`・`Match.tla`、`fixtures/dead-bindings/NondetTagsRead-safety.tla`）。網羅した `match` には `OTHER` がなく、`_ =>` の腕は `OTHER -> (LET λ(id) == ... IN λ({}))` になる。
- rquint（Quint IR を直接読む frontend）は集合 fold を局所の再帰 operator にし、`ApaFoldSet` を出さないので、この変更の対象にならない。
- TLC は operator の引数を遅延して評価する（前提レビューの probe、指摘 7）。
  - `Op(g, e) == IF e = 2 THEN 5 ELSE Head(<<>>)` を `{1, 2}` で畳むと、TLC は `x = 5` を返し、0d2fca12 は `Head of an empty sequence` を返す。
  - 初期値を `Head(<<>>)` にした selector（`Pick` を `{Variant("ClearX", 7), Variant("StoreX", 3)}` で畳む形）は、TLC が `x = 7` を返し、rtlc は before でも after でもエラーを返す。rtlc は初期値を `fold_members` の前に評価する。

### リポジトリの中の形

`crates/rtlc/tests/fold_order.rs` の拒否の対照（「branch that is not the accumulator」「condition that reads the accumulator」「last element」など）、`fixtures/tlc-apalache-folds` の 85 入力、0089 の観測の 84 入力（`evals/experiments/fold-order/grid.rs`）、`safety_definition_tests.rs` の fold の検査に、selector の形の body はない。下の分類を入れても、今の対照の分類と期待値は変わらない。

## 候補

範囲は issue の候補 1 に決まっている。候補 2・3 を採らない理由と、実装の選択肢を記録する。

1. **候補 1（採る）。** 選ぶ形を静的に分類し、評価のときに選ばれた要素の数と形で受理を決める。
2. **候補 2（採らない）。** 数える・`/\`・`\/`・max / min の body は、選ばれる枝が累積値を読む。下の「TLC と同じ結果になる理由」の議論（選ばれる枝の値が要素だけで決まる）も、R1 の和集合の議論も当てはまらず、演算ごとに別の証明が要る。数える形は途中の和の overflow、`/\`・`\/` は短絡で評価する要素と評価エラー、max / min は累積値と要素の値の比較（その比較自体が intern ID に依りうる）を扱う必要がある。#101 は数える形を意図して外していた。issue の再現 3 のうち数える形（`Cnt`）は拒否の対照として置き、今の境界を記録する。
3. **候補 3（採らない）。** intern の順の表を IR に載せる案（#98 の案 A）は、IR・wire・`contracts.ts`・両 frontend を変え、TLC の字句解析と意味解析の順（標準 module と Apalache の module を含む）を再現する必要がある。plan 0089 の「候補」に書いた未検証の仮説がそのまま残る。selector の形には要らない。

選ばれた要素の数え方は次の 3 案から選ぶ。

- **採る: 経路の評価。** selector の fold では、要素ごとに `if` の木を条件から評価し、どの葉に着いたか（累積値を返す葉か、選ばれる葉か）を値と一緒に返す。経路を明示した型で返すので、数え方が値に依らない。
- **採らない: 値の変化で数える。** step の結果が累積値と違うときだけ選ばれたと数える。選ばれる葉の値が偶然に累積値と等しいと数え落とす。例えば初期値 7 で、tag の違う 2 要素の選ばれる葉が 7 と 9 なら、rtlc の順で最初の要素を数え落とし、1 個と判定して 9 を受理するが、TLC は intern ID の順によっては 7 を返す（`equal-leaf-reversed`）。健全でない。
- **採らない: 番兵の累積値。** 累積値の slot に、どの式も作れない値を入れて普通に評価し、結果が番兵なら選ばれないと判定する。評価器を共有できるが、経路を値に隠し、無効な参照を評価器に流す。

`call` の扱いは次の 2 案から選ぶ（前提レビューの後、指摘 2）。

- **採る: `call` の葉の中を代入でたどる。** 累積値の参照を引数・capture に渡す `call` の中へ入り、callee の body を「どの `parameter` と `capture` が累積値か」の文脈でたどる。v1 の展開と同じ木を見るので、v1 と v2 の分類が揃う。今の「body がちょうど `capture j` / `parameter j`」は深さ 1 の場合、転送する callback は引数が (累積値, 要素) の場合に当たる。
- **採らない: v2 の差を範囲外に書くだけ。** 条件のある Quint の腕が v2 で拒否のまま残り、#139 の動機の形を v2 で受理できない。

## 状態の設計

### 分類（fold の node ごとの状態）

`OrderIndependence` は step の形の状態で、prepared program が fold の node ごとに 1 回だけ計算して持つ（`OnceLock`、今と同じ）。新しい状態 `Selector` を足す。flag や `Option` の組み合わせは使わない。

| 状態        | 条件（上から順に判定）                     | 評価のときの扱い                                         |
| ----------- | ------------------------------------------ | -------------------------------------------------------- |
| `Constant`  | body が要素を読まない（R0、今と同じ）      | rtlc の順で評価し、エラーはそのまま返す                  |
| `Union`     | 累積値に `\union` で足す形（R1、今と同じ） | エラーを順序の拒否に置き換え、結果の比較可能性を確かめる |
| `Selector`  | 下の「selector と認める形」（新規）        | 経路を評価し、選ばれた要素の数と形で受理を決める         |
| `Dependent` | それ以外                                   | 順序の拒否                                               |

不変条件: 今 `Constant`・`Union` に分類される body の分類は変わらない（判定の順で `Selector` は `Union` の後）。`Selector` と `Union` は交わらない（`Union` の葉は累積値・`cup`・`unmatched-case` だけで、`Selector` が要る「累積値を読まない葉」を持たない）。`Selector` は今の `Dependent` の部分集合である。

### 評価のときの受理

`check_fold_order` が返す `Option<&'static str>`（`Some` は R1 の置き換えの文言）を、受理の種類の enum に替える。今の 2 つの意味を名前で分け、selector を 3 つ目に足す。

- `Plain`: rtlc の順で評価し、エラーをそのまま返す（文字列・record を含まない集合、S、R0）。
- `Union { refusal }`: 今の R1 の経路。
- `Selector { refusal }`: 新しい経路。`refusal` は走査が最初に見つけた文字列・record の文言。

`Plain` と `Union` の要素ごとの loop は今のコードのまま使い、`Selector` は別の関数で畳む。

### selector の fold の状態遷移

前提: 元の集合の要素は 2 個以上（1 個以下は S のまま）、走査が文字列・record の理由を見つけ、ほかの理由（model value、整数でない key、整数 key の幅）がなく、元の集合の比較可能性の確認（`same_kinds_within` と `walk_nested_kinds`、今の R0・R1 と同じ）を通った。ここまでは今のコードで、`Selector` は R0・R1 と同じく `Dependent` でない分類として扱う。

要素を rtlc の集合の順に 1 つずつ処理する。状態は選ばれた要素の集まりで、累積値は別に持つ。

| 状態                  | 事象 `Kept`（累積値を返す葉） | 事象 `Selected(y, 値)`                                                                                                                                                                              | 事象 `Error`                                                                                                                                                      |
| --------------------- | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `NoneSelected`        | そのまま                      | `OneSelected { y }`、累積値 := 値                                                                                                                                                                   | 予算切れ・`evaluation-budget`・v2 の入れ子の上限（protocol の `Safety evaluation nesting exceeds 256`）・`Unsupported TLA input` はそのまま返す。ほかは `Refused` |
| `OneSelected { x }`   | そのまま                      | x と y から形を決める。形があれば `ManySelected { 形 }`、累積値 := 値。形がなければ `Refused`。形の確認が予算切れ・`evaluation-budget` で止まれば、そのエラーを返す。確認のほかのエラーは `Refused` | 同上                                                                                                                                                              |
| `ManySelected { 形 }` | そのまま                      | y が形に合えば `ManySelected { 形 }`、累積値 := 値。合わなければ `Refused`。形の確認の予算切れ・`evaluation-budget` はそのまま返し、ほかのエラーは `Refused`                                        | 同上                                                                                                                                                              |

要素の終わりでは、`NoneSelected`・`OneSelected`・`ManySelected` のどれでも累積値を結果として受理する。`Refused` は `refusal`（走査の文言）の protocol エラーを返す。形の確認の中の予算切れの欄は、前提レビューの後に足した（指摘 3）。0089 の 3 回目のレビューで直した、比較の途中の予算切れを拒否に置き換える誤りと同じ形を防ぐ。`Error` の欄の v2 の入れ子の上限は、再確認の後に足した（R3）。資源の上限で、順序の拒否ではないので、`evaluation-budget` と同じくそのまま返す。

選ばれた要素の形（`OneSelected` から `ManySelected` へ移るときに x と y から決め、以後の y を確かめる）:

| 形                      | 条件                                                                                                                                                      |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IdFree`                | 選ばれた要素がどれも、どの深さにも文字列と record（key がすべて文字列の空でない関数）を含まない                                                           |
| `SharedDomain { x, k }` | 選ばれた要素がどれも関数で、domain が x と同じ。key k 以外の値は x と等しく（`Arena::equal`）、k の値は文字列と record を含まない。x と y は k だけで違う |
| （どちらでもない）      | `Refused`                                                                                                                                                 |

両方に当てはまるときは `IdFree` を選ぶ。その後に x と 1 つの key だけが違う z が来ても、`SharedDomain` に合う z は k 以外が x と等しく、k の値も文字列と record を含まないので `IdFree` にも合う。選び方で受理は変わらない。走査が model value と整数でない key の関数を先に拒否しているので、「文字列と record を含まない」値は、整数・Boolean・集合・整数 key の関数（列を含む）だけで組み立てられ、整数 key の幅は走査が元の集合全体で確かめている。

形の確認は 2 個目の選ばれた要素が来たときに初めて走る。確かめる要素ごとに 1 tick、たどる cell ごとに 1 tick を使い、予算はその都度確かめる。値が整数だけの要素でも予算を使うので、上の予算切れの欄に届く。0・1 個の selector は形の確認の費用を払わない。

状態ごとの不変条件:

- `NoneSelected`: 処理した要素はどれも累積値を返す葉に着いた。累積値は初期値。
- `OneSelected { x }`: 処理した要素のうち選ばれる葉に着いたのは x だけ。累積値は x の葉の値。
- `ManySelected { 形 }`: 選ばれた要素は 2 個以上で、どの 2 つの TLC の比較も intern ID に依らず、rtlc の `total` と同じ符号になる。累積値は rtlc の順で最後に選ばれた要素の葉の値。
- 受理: 初期値の評価が成功する入力では、結果は、TLC のどの intern ID の割り当てでも TLC の結果と等しい（下で示す）。
- `Refused`: 文言は今の拒否と同じ。

判定は rtlc の順で途中まで進んだ所で `Refused` になりうるが、同じ入力なら同じ順で同じ所に着くので、native と Wasm の status と文言は一致する。v1 と v2 の分類は、下の「v1 と v2 で分類が分かれる形」に挙げた形で分かれ、一覧がすべてであることは示していない（再確認の後、R1）。新しい 30 行と Rust のテストの入力では、予算切れと入れ子の上限を除き、v1 と v2 の status と文言の一致を要求する。work は v1 と v2 で違ってよい（今の R0・R1 と同じ）。

## selector と認める形

判定は IR だけを見る。形に合わなければ `Dependent` のまま（過小に受理する方向で誤る）。この節は、前提レビューの後に `call` の中をたどる規則へ書き直した（指摘 2・8）。

- **body の取り出し**: 今の `classify` と同じ。v1 は fold の `body`、v2 は `call` の `arguments` がちょうど `[bound accumulator, bound accumulator + 1]` で、`captures` が 2 つの slot を読まないときだけ、定義の body を見る。
- **文脈**: 累積値を表す参照の集合 R。v1 の body は R = {`bound accumulator`}、v2 の callback の body は R = {`parameter 0`}。
- **たどる規則**（node ごとに上から順に当てはめる）:
  1. node が R の参照そのもの → `Kept`（累積値を返す葉）。
  2. `if(c, t, f)` → c は R を読まない（`mentions` は今の数え方で、`frame` は引数と capture、`enabled` は branch の式と subscript を探す）。t と f を同じ R でたどる。`alternative` が続く `if` の連鎖は loop で進み、連鎖の段ごとに深さを使わない（`eval_if` と同じ）。`CASE` は frontend が `if` の連鎖と `unmatched-case` へ下ろすので、同じ規則で扱う。
  3. `unmatched-case` → どの腕にも合わない要素が着く葉。評価エラーなので、着いた要素があれば `Error` になる。
  4. R を読まない node → `Selected`（選ばれる葉）。要素は読んでよい。Quint の選ばれる腕（`call(λ, [at(parameter 1, "T")], [])`）はこの形。規則 2 と 4 の「R を読まない」は今の `mentions` の構文の数え方で、累積値を `call` に渡せば、callee がその引数を読まなくても読むと数える（「v1 と v2 で分類が分かれる形」の 4）。
  5. `call(d, A, C)` で、d が式の定義で `recursive` でないとき → callee の文脈 R' = {`parameter j` : `A[j]` ∈ R} ∪ {`capture j` : `C[j]` ∈ R} を作る。R の参照そのものでない A・C の要素は、どれも R を読まない。d の body を R' でたどる。(d, R') の組の結果（形に合うか、`Kept` と `Selected` の葉を持つか、その組から下の `call` の入れ子の高さ）は要約として 1 回だけ計算し、同じ組に着いたら使い回す。入れ子の高さが 64 を超える組は形に合わない。上限は `call` に入る入れ子の深さ 64 段で、入る回数の合計ではない（再確認の後、R2）。高さは組だけで決まるので、どこから着いても要約は同じになる。
  6. それ以外 → 形に合わない（`Dependent`）。
- **木全体の条件**: `Kept` の葉と `Selected` の葉が 1 つ以上ずつある（callee の中の葉も数える）。要素を読まない body は先に `Constant` になる。
- **分類の費用**（再確認の後、R2）: (定義, R') の組ごとに body を 1 回だけたどり、`if` の連鎖は loop で進む。
  - R' は d の parameter と capture の部分集合なので、定義 d に着く組の数 k_d は 2^(parameterCount + captureCount) を超えない。node の訪問は Σ_d k_d × |body(d)| 以下である。
  - 共有する callee を経路ごとにたどり直さないので、`D_i(u, e) == IF ... THEN D_{i+1}(u, e) ELSE D_{i+1}(u, e)` のような共有の連鎖でも、費用は経路の数（2^段数）に比例しない。
  - probe と frontend の出力では k_d ≤ 1 で、費用は IR の node 数に比例する。分類は今と同じく prepared program に 1 回だけ持つ。
- **この規則で受理する形の例**:
  - Quint の累積値を返す腕（`LET λ(id) == g IN λ(...)`、body が `capture 0`）。
  - `_ =>` の腕（`λ({})`）。
  - 累積値を名前に束ねた LET（`LET k == g IN ... ELSE k`）。
  - 条件のある腕（λ の body が `if(..., parameter 0, capture 0)`）。
  - 累積値を受け取って捨てる `call`（`K(acc, e.p)`、`K(u, w) == w`。callee の葉 `parameter 1` は R' にない）。
  - 転送する callback（`Inner(g, e)`）。
  - 使われない引数は、rtlc v2 の `CallFrame` が参照されたときにだけ評価するので、値に影響しない。
- **認めない形**:
  - 累積値を読む葉（`g + 1`、`VariantGetUnsafe("T", e) + g`）。
  - 累積値を読む条件（max の `VariantGetUnsafe("A", e) > a`、`IF g < 0 THEN ...`）。
  - `if` を持たない body（`Last(a, e) == e` は `Kept` の葉がない）。
  - `/\`・`\/` の body。
  - 累積値から計算した値を束ねた LET（`LET k == acc + 1 IN ... ELSE k`。callee の body `add(capture 0, 1)` は規則 6）。
  - 累積値でない引数を返す callee の葉は `Kept` にならない（`K(acc, e.p + 100)` の葉 `parameter 1`）。
  - 累積値を読むが参照そのものでない引数（`K(Id(acc), e)`）。
  - 累積値を、それを捨てる `call` に渡す形が、条件か選ばれる葉の中にあるもの（`IF K(acc, el).s = 1 THEN ...`。v2 だけ。分かれる形の 4）。
  - 入れ子が 65 段以上になる `call`。
  - 再帰する定義への `call`。v1 は RECURSIVE の式を compile で拒否するので、分類の差にならない。
  - `frame`。fold の body の中の `frame` は probe の出力に現れなかった。v2 の anonymous frame は action と temporal の helper に使われる。

経路の評価: `Selector` の fold では、要素ごとに上の規則と同じ順で木を評価する。

- 条件を評価して `boolean` にし、`if` の連鎖は loop で進む。
- R の参照に着けば、評価せずに `Kept` を返す。
- 規則 5 の `call` に着けば、普通の `call` の評価と同じく `descend` と work 1 を使い、`CallFrame::new(A, C)` の frame に入る。そこから callee の body を R' で続ける。
- それ以外の葉は普通に評価して `Selected(要素, 値)` を返す（`unmatched-case` はそのエラー）。
- `descend` と work は、評価した node について今の評価器と同じ所で使う。v2 は fold の `call` と同じ frame に入ってから始める。
- 葉の形の判定と R' の作り方は、分類と同じ関数を使う。

### v1 と v2 で分類が分かれる形

v1 の展開は `call` を引数で置き換えた body である。規則 5 は `call` が木の node のときだけ代入し、規則 2・4 の「R を読まない」は構文で数えるので、v2 がたどる木の分類は v1 と分かれうる。分かれると分かっている形は次の 4 つで、一覧がすべてであることは示していない（再確認の後、R1）。どれも Rust の IR テスト `the_known_ir_version_differences_are_pinned` で、v1 の展開した木と v2 の `call` の両方を組んで固定する。

1. `call` の入れ子が 65 段以上の連鎖。v1 は展開した木で分類し、v2 は `Dependent`。v1 frontend は 40 段を超える式・operator の入れ子を compile のときに `expression or operator nesting exceeds 40` で拒否するので、この差に着くのは IR を手で組んだ場合だけである（R3）。対照は 64 段の転送で両方とも受理（同じ値）、65 段で v1 は受理、v2 は順序の拒否。累積値を返す腕が多い幅の広い木は、上限が入れ子の深さなので分かれない（`a_wide_match_with_many_kept_arms_is_accepted`）。
2. 累積値を読むが参照そのものでない引数。`K(u, w) == IF w.s = 1 THEN w.p ELSE u` を `K(Id(acc), el)`（`Id(z) == z`）で呼ぶ形で、v1 は `bound accumulator` に展開して分類し、v2 は `Dependent`。対照は v1 で受理、v2 で順序の拒否。
3. 要素を捨てられる引数でだけ読む body（`IF c THEN K(acc, e) ELSE acc`、`K(u, w) == 5`、c は要素を読まない）。v1 は `Constant`（R0）、v2 は `Selector`。値は同じで、body のエラーの扱いだけが違う。対照は c が `Head(<<>>) = 1` の形で、v1 は `Head of an empty sequence`、v2 は順序の拒否。
4. 累積値を、それを捨てる `call`（`K(u, w) == w`）に渡す形が、木の条件か選ばれる葉の中にある。v1 は `call` を展開して累積値が消えるので `Selector`、v2 は規則 2・4 が構文で読むと数えるので `Dependent`。対照は `IF K(acc, el).s = 1 THEN el.p ELSE acc`（TLC は 3）と `IF el.s = 1 THEN K(acc, el.p) + 1 ELSE acc`（TLC は 4）を `Rs` で畳む形で、v1 で受理（3 と 4）、v2 で順序の拒否。TLC の値は再確認の probe で見た。規則 2・4 を代入に合わせる変更はしない（R1）。

ほかに、入れ子の上限の今の差がある（再確認の後、R3）。v2 の評価は `call` ごとに入れ子の深さを 1 つ使い、再帰しない文脈では 256 を超えると protocol エラー `Safety evaluation nesting exceeds 256`、再帰する文脈では 128 を超えると `evaluation-budget` を返す。v1 の program は実行時の入れ子の上限を持たず、v1 frontend が compile のときに `expression or operator nesting exceeds 40` で拒否する。fold に限らない差で、`Selector` の経路は v2 の 2 つのエラーをどちらもそのまま返す（遷移の表の `Error` の欄）。R0 と R1 の分類は `call` の中をたどらないままで、転送する callback の v1・v2 の差も今のまま残る（「範囲外と未決の問い」）。

## TLC と同じ結果になる理由

元の集合を S（要素 2 個以上）、TLC の intern ID の割り当てを ι とする。TLC の比較の規則は [iteration 0089 の「レビューへの対応（6 回目）」](../iterations/0089-record-fold-order.md)の表（固定 TLC `5a47802b5c391f59ecdd44117981f4ff8c0656ba` の `compareTo` と `equals` の読み）による。

1. **step は要素だけで決まる。** 分類から、木の条件と選ばれる葉は累積値を読まず、累積値を返す葉は累積値をそのまま返す。`call` の中では、累積値の参照は R' の `parameter` と `capture` だけで、ほかの引数と capture は累積値を読まないので、同じことが callee の body でも成り立つ。要素 e の経路 route(e)（`Kept`・`Selected(葉の値 g(e))`・`Error`）は e と fold の外の値だけで決まり、処理の順にも累積値にも依らない。Sel = {e ∈ S : route(e) が `Selected`} とする。どの順 σ で畳んでも、エラーがなければ結果は Sel が空なら初期値、そうでなければ g(σ の順で Sel の最後の要素) になる。
2. **選ばれた要素が 1 個以下。** 結果は初期値か、ただ 1 つの e の g(e) で、σ に依らない。
3. **選ばれた要素が 2 個以上。** TLC は S を ι の下の `compareTo` の昇順に畳む（`CHOOSE x \in S: TRUE` が正規化した順の先頭を取る）。`compareTo` は ι を固めれば比較できる値の全順序で（整数 key の区間の引き算の桁あふれは、走査の幅の制限が元の集合全体で除いている）、整列した列の中の Sel の部分列は、Sel の中の比較の順に並ぶ。Sel のどの 2 つ x, y についても `compareTo(x, y)` の符号が ι に依らず、rtlc の `total(x, y)` と同じなら、TLC の Sel の最大と rtlc の Sel の最大は同じ要素で、結果は同じ g の値になる。
   - `IdFree`: 文字列と record を含まない値（整数・Boolean・集合・整数 key の関数と列）の比較は intern ID を使わない。rtlc の `total` はこの範囲で TLC の順に合わせてあり、`fixtures/tlc-apalache-folds` の整数・Boolean・tuple・集合・関数・再帰の対照で一致している（`fixtures/tlc-apalache-folds/README.md`）。
   - `SharedDomain { x, k }`: TLC は record・関数を、両方の domain を intern ID の順に並べ、位置ごとに名前（domain の要素）を比べ、名前が等しい位置でだけ値を比べて、最初の 0 でない結果を返す（表の record・関数の行。record と関数の相互の変換も同じ比較へ行く）。domain が同じなので、どの位置でも名前は同じ値で、同じ文字列は同じ `UniqueString` だから比較は 0 になる。k 以外の位置の値は等しく、等しい値の `compareTo` は ι に依らず 0 になる。結果は k の位置の比較 `compareTo(x[k], y[k])` で決まり、k が何番目に来ても同じで、k の値は `IdFree` の範囲なので ι に依らない。rtlc の `total` も、関数の大きさ、位置ごとの key と値の順に比べ、key はすべて等しく、k 以外の値は等しいので、`total(x[k], y[k])` で決まる。2 つの key の値が逆の向きに違う 2 要素では、TLC の答えが field 名の intern の順で変わる（前提レビューの probe で 2 と 1。`record-two-keys-*`）。この形は `SharedDomain` に入らない。
4. **エラー。** rtlc は S のすべての要素の経路を評価し、予算切れ・`evaluation-budget`・v2 の入れ子の上限・`Unsupported TLA input` 以外のエラーがあれば拒否する。素通しするエラーは値ではないので、受理の結果にならない。TLC は累積値を遅延して評価するので、最後の要素から最後に選ばれた要素までの step だけを評価する（観測の「frontend と module」）。各 step の評価は 1 から順序に依らないので、TLC が評価エラーになる入力では rtlc もエラーに着いて拒否する。逆に、TLC が評価しない要素のエラーで rtlc が拒否することがある（過小な受理）。`error-zed-first` では TLC が `x = 7` を返し、rtlc は拒否する。
5. **元の集合の比較と初期値。** TLC は fold の間に S の正規化と `S \ {w}` で S の要素どうしを比べる。この比較がある ι で評価エラーになる入力は、今の R0・R1 と同じ確認（`same_kinds_within` と `walk_nested_kinds`）で拒否する。selector の step は要素どうし・要素と累積値を比べないので、R1 の結果の比較可能性の確認（`require_comparable_members`）は要らない。初期値はどの比較にも現れない。rtlc は初期値を fold の前に評価し、TLC は選ばれた要素があれば初期値を評価しない。そのため、ここでの等しさは初期値の評価が成功する入力に限る（指摘 7）。

1〜5 から、初期値の評価が成功する入力では、`Selector` の受理の結果は、どの ι でも TLC の結果と等しい。選ばれる葉の値の評価そのもの（`VariantTag`、`at`、算術など）が TLC と一致することは、fold の順序と独立な今の rtlc の対応範囲による。

TLC の遅延評価と rtlc の即時の評価の差（`Plain` の経路の body のエラー、初期値のエラー）は、この変更と独立な既存の差である。別の issue に、上の probe の入力を載せて立てる（指摘 7）。

## 仮説と予測

`Selector` を入れると、下の新しい入力のうち受理の行は before で順序の拒否、after で固定 TLC と同じ判定・値になり、拒否の行は before と after で今と同じ文言で拒否される。今受理される入力は、IR・結果・work が before と完全に一致する。

予測（結果を見る前に固定する）。TLC の値は、文字列の literal の中身が root module の中で最初に現れた順に intern されるという plan 0089 の読みと、issue に書かれた値による。TLC の採取の結果が予測と違えば TLC の値を期待値にし、外れを iteration に記録する。拒否の行の TLC の値は記録するだけで、採用の条件にしない。

値の出所を表の「出所」の列に書く（指摘 5）。

- 「予測」は、結果を見ずに書いた値。
- 「予測・一致」は、最初の版で結果を見ずに書き、前提レビューの probe（固定 TLC）で一致を確かめた値。
- 「観測」は、前提レビューの probe で TLC の値を見てから書いた値で、結果を見ずに予測したものではない。
- 「観測（レビュー）」は、前提レビューの後の版で結果を見ずに書き、再確認の probe（固定 TLC）で一致を確かめた値。
- 「issue」は、issue の本文の値。

## 固定条件と対照

- before は 0d2fca12 の source / binary、after は before にこの変更だけを加えたもの。それぞれの sha256 を記録する。`crates/rtla/src`、`crates/rtla-compiler/src`、`crates/rtlc/src/ir.rs`、`packages/idealis/src`、`crates/idealis-core/src` が before・after・評価の終了時で同じことを sha256 で確かめる。変わる source は `crates/rtlc/src` の `safety_fold_order.rs`・`safety_values.rs`・`safety_expressions.rs`（と、必要なら `safety_prepared.rs`）だけとする。
- テストを先に置き、before で意図した理由（順序の拒否の文言）で失敗すること（Red）を記録する。拒否の行は before でも通る。それらの感度は下の人工故障で確かめる。
- 期待値が変わる既存のテストはない。分類と違うテストが失敗したら、実装を直すか、評価の前に条件の変更として plan に追記する。
- 期待値は固定 TLC から取る。既存のログと同じ TLC v1.7.4（revision `5a47802b`、表示は `TLC2 Version 2.19 of 08 August 2024`、jar の sha256 `936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88`）を使う。`Apalache.tla`（sha256 `a9115b40…`、0.56.1 と 0.62.4 で同じ）を使い、`Variants` を使う行だけ Apalache v0.62.4 の `src/tla/Variants.tla`（sha256 `d29b8c6b11703c69a0b930b2ef09aa3f16a82ef7a7b74aac276cdd9801f239b0`、v0.63.0 と同じ byte 列）も使う。`fixtures/tlc-apalache-folds/README.md` と同じ command・置換・1 つずつの JVM で採取し、既存の 85 ログのバイト列は変えない。
- 採取の駆動は `evals/experiments/fold-order/capture.mjs` を広げる。
  - 採取する一覧を引数で選ぶ。
  - `TLC_VARIANTS` の sha256 を確かめ、`EXTENDS Variants` の入力のケースディレクトリにだけ `Variants.tla` を置く。
  - 採取済みの名前があれば止まる今の動作は残す。
  - `expected.json` には Variants の版・path・sha256 を top-level に足し、新しい行を末尾に足す。既存の 85 行は変えない。
  - TLC の値の行を capture の parser が読めなければ、その行は `values` を持たせず、生の行を run に残す（拒否の行だけに許す）。
- 新しい入力は `evals/experiments/tlc-differential/corpus.ts` に 2 つの一覧で置く。module は `Differential`、`VARIABLE x`、`Next == UNCHANGED x`、`Prop == x # x`、設定は `foldValue` と同じ。issue の再現は、module 名・変数名・`Prop` だけをこの形に揃え、定義・集合・初期値は issue の本文のまま使う。
  - `foldSelectorVariantControls`（`EXTENDS Integers, Sequences, FiniteSets, Apalache, Variants`）。TS frontend は `Variants` を拒否するので `goldenFrontendParity` を持たない。Rust frontend の Wasm（`compileTlaSource`）と native で、v1 / v2 を検査する。
  - `foldSelectorControls`（`foldValue` と同じ module。`goldenFrontendParity`）。TS / Rust frontend、native / Wasm、v1 / v2 の今の 2 つの loop に足す。TS frontend がどれかの行を拒否したら、その行を Rust frontend だけの一覧へ移し、評価の前に plan に追記する。
- 拒否の行は、人工故障ごとの組（下の「人工故障」の表）にまとめる。TLC で採取する組は、故障版の出力が TLC の値と違う intern の順を少なくとも 1 つ含む（指摘 5）。例外は F11 で、理由は同じ節に書く。

定義の略記:

- `Pick` は issue の `Pick(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] OTHER -> g`。
- `Effs` は issue の `{Variant("ClearX", 7), Variant("StoreX", 3), Variant("ClearX", 9)}`。
- `QArms` は、Quint の形の LET callback。`L2(g, e) == CASE VariantTag(e) = "ClearX" -> LET L0(v_1) == v_1 IN L0((VariantGetUnsafe("ClearX", e))) [] OTHER -> (LET L1(id__2) == g IN L1({}))`。
- `Rs` は `{[s |-> 1, p |-> 3], [s |-> 2, p |-> 7]}`。
- `Rm` は `{[tag |-> "ClearX", value |-> 7], [tag |-> "StoreX", value |-> 3], [tag |-> "ClearX", value |-> 9]}`。

`foldSelectorVariantControls`（名前は `fold-selector-` の後）:

| 名前                   | 定義と式                                                                                                                                                                                                                                                                                                                  | 判定                                       | 予測する TLC の結果   | 出所             |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ | --------------------- | ---------------- |
| `pick-one`             | `Pick`、`ApaFoldSet(Pick, -1, {Variant("ClearX", 7), Variant("StoreX", 3)})`（再現 1）                                                                                                                                                                                                                                    | 受理（選ばれる要素 1 個）                  | `x = 7`               | 予測・一致       |
| `pick-none`            | `Pick`、`ApaFoldSet(Pick, -1, {Variant("StoreX", 7), Variant("StoreY", 3)})`                                                                                                                                                                                                                                              | 受理（0 個）                               | `x = -1`              | 予測・一致       |
| `pick-many`            | `Effs`、`Pick`、`ApaFoldSet(Pick, -1, Effs)`（再現 2）                                                                                                                                                                                                                                                                    | 受理（2 個、`SharedDomain`）               | `x = 9`               | 予測・一致       |
| `quint-match`          | `Effs`、`LET __QUINT_LAMBDA2(g, e) == (CASE VariantTag(e) = "ClearX" -> LET __QUINT_LAMBDA0(v_1) == v_1 IN __QUINT_LAMBDA0((VariantGetUnsafe("ClearX", e))) [] VariantTag(e) = "StoreX" -> LET __QUINT_LAMBDA1(id__2) == g IN __QUINT_LAMBDA1((VariantGetUnsafe("StoreX", e)))) IN ApaFoldSet(__QUINT_LAMBDA2, -1, Effs)` | 受理（網羅した `match`、`Kept` の `call`） | `x = 9`               | 予測・一致       |
| `quint-default-arm`    | `Effs`、`LET QArms IN ApaFoldSet(L2, -1, Effs)`                                                                                                                                                                                                                                                                           | 受理（`_ =>` の腕。指摘 4）                | `x = 9`               | 観測             |
| `quint-arm-if`         | `QArms` の `L0` を `L0(v_1) == IF v_1 > 0 THEN v_1 ELSE g` にした callback で `ApaFoldSet(L2, -1, {Variant("ClearX", 7), Variant("StoreX", 3), Variant("ClearX", -9)})`                                                                                                                                                   | 受理（条件のある腕。-9 は `Kept`。指摘 2） | `x = 7`               | 観測             |
| `pick-record`          | issue の対照そのもの（`Intern == <<"Alpha", "Beta">>`、初期値 `Variant("Alpha", 0)`）                                                                                                                                                                                                                                     | 拒否（2 個、値が record）                  | `x = [Beta \|-> 1]`   | 予測・一致       |
| `pick-record-reversed` | 同じで `Intern == <<"Beta", "Alpha">>`                                                                                                                                                                                                                                                                                    | 拒否                                       | `x = [Alpha \|-> 1]`  | issue            |
| `pick-string`          | `Intern == <<"Alpha", "Beta">>`、`Pick(g, e) == CASE VariantTag(e) = "Write" -> VariantGetUnsafe("Write", e) [] OTHER -> g`、`ApaFoldSet(Pick, "none", {Variant("Write", "Alpha"), Variant("Write", "Beta"), Variant("Other", "Alpha")})`                                                                                 | 拒否（2 個、値が文字列）                   | `x = "Beta"`          | 予測・一致       |
| `pick-string-reversed` | 同じで `Intern == <<"Beta", "Alpha">>`                                                                                                                                                                                                                                                                                    | 拒否                                       | `x = "Alpha"`         | 観測             |
| `equal-leaf`           | `Pick(g, e) == CASE VariantTag(e) = "ClearX" -> 7 [] VariantTag(e) = "StoreX" -> 9 [] OTHER -> g`、`ApaFoldSet(Pick, 7, {Variant("ClearX", 0), Variant("StoreX", 0)})`                                                                                                                                                    | 拒否（2 個、domain が違う）                | `x = 9`               | 予測・一致       |
| `equal-leaf-reversed`  | 同じで先頭に `Intern == <<"StoreX", "ClearX">>`                                                                                                                                                                                                                                                                           | 拒否                                       | `x = 7`               | 観測             |
| `first-wins`           | `Pick(g, e) == CASE g < 0 /\ VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] g < 0 /\ VariantTag(e) = "StoreX" -> VariantGetUnsafe("StoreX", e) [] OTHER -> g`、`ApaFoldSet(Pick, -1, {Variant("ClearX", 7), Variant("StoreX", 3)})`                                                                         | 拒否（条件が累積値を読む）                 | `x = 7`               | 観測（レビュー） |
| `first-wins-reversed`  | 同じで先頭に `Intern == <<"StoreX", "ClearX">>`                                                                                                                                                                                                                                                                           | 拒否                                       | `x = 3`               | 観測（レビュー） |
| `other-changes`        | `Pick(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] OTHER -> g + 1`、`ApaFoldSet(Pick, -1, {Variant("ClearX", 7), Variant("StoreX", 3)})`                                                                                                                                                    | 拒否（選ばれない枝が累積値でない）         | `x = 8`               | 予測・一致       |
| `reads-acc`            | issue の再現 3 の `Cnt(a, e) == IF VariantTag(e) = "A" THEN a + 1 ELSE a`、`ApaFoldSet(Cnt, 0, {Variant("A", 1), Variant("B", 2), Variant("A", 3)})`                                                                                                                                                                      | 拒否（選ばれる枝が累積値を読む。候補 2）   | `x = 2`               | 予測・一致       |
| `last`                 | `Last(a, e) == e`、`ApaFoldSet(Last, Variant("A", 0), {Variant("ClearX", 7), Variant("ClearX", 9)})`                                                                                                                                                                                                                      | 拒否（選ばれない枝がない）                 | `x = [ClearX \|-> 9]` | 予測・一致       |
| `error`                | `Pick(g, e) == CASE VariantTag(e) = "ClearX" -> VariantGetUnsafe("ClearX", e) [] VariantTag(e) = "StoreX" -> g`、`ApaFoldSet(Pick, -1, {Variant("ClearX", 7), Variant("StoreX", 3), Variant("Zed", 1)})`                                                                                                                  | 拒否（body のエラーの置き換え）            | CASE の評価エラー     | 予測・一致       |
| `error-zed-first`      | 同じで先頭に `Intern == <<"Zed">>`                                                                                                                                                                                                                                                                                        | 拒否（TLC は Zed の step を評価しない）    | `x = 7`               | 観測             |

`foldSelectorControls`（名前は `fold-selector-` の後）:

| 名前                     | 定義と式                                                                                                                                                                                                                                                                                              | 判定                                               | 予測する TLC の結果                   | 出所             |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- | ------------------------------------- | ---------------- |
| `record-pick-one`        | `Op(a, b) == IF b.tag = "ClearX" THEN b.value ELSE a`、`ApaFoldSet(Op, -1, {[tag \|-> "ClearX", value \|-> 7], [tag \|-> "StoreX", value \|-> 3]})`                                                                                                                                                   | 受理（1 個）                                       | `x = 7`                               | 予測・一致       |
| `record-pick-many`       | 同じ `Op`、`ApaFoldSet(Op, -1, Rm)`                                                                                                                                                                                                                                                                   | 受理（2 個、`SharedDomain` の k は `value`）       | `x = 9`                               | 予測・一致       |
| `record-pick-record`     | `Op(a, b) == IF b.tag = "Write" THEN b.value ELSE a`、初期値 `[tag \|-> "Alpha", value \|-> 0]`、`{[tag \|-> "Write", value \|-> [tag \|-> "Alpha", value \|-> 1]], [tag \|-> "Write", value \|-> [tag \|-> "Beta", value \|-> 1]], [tag \|-> "Other", value \|-> [tag \|-> "Alpha", value \|-> 5]]}` | 拒否（2 個、値が record）                          | `x = [tag \|-> "Beta", value \|-> 1]` | 予測・一致       |
| `tuples`                 | `Op(a, b) == IF b[1] < 3 THEN b[2] ELSE a`、`ApaFoldSet(Op, -1, {<<1, 5>>, <<2, 6>>, <<3, "x">>})`                                                                                                                                                                                                    | 受理（2 個、`IdFree`。文字列は選ばれない要素だけ） | `x = 6`                               | 予測・一致       |
| `record-quint-arms`      | `LET L2(g, e) == CASE e.tag = "ClearX" -> LET L0(v_1) == IF v_1 > 0 THEN v_1 ELSE g IN L0((e.value)) [] OTHER -> (LET L1(id__2) == g IN L1({})) IN ApaFoldSet(L2, -1, {[tag \|-> "ClearX", value \|-> 7], [tag \|-> "StoreX", value \|-> 3], [tag \|-> "ClearX", value \|-> -9]})`                    | 受理（Quint の腕を TS の経路で。指摘 4）           | `x = 7`                               | 観測（レビュー） |
| `record-forward`         | `Inner(a, b) == IF b.tag = "ClearX" THEN b.value ELSE a`、`Op(a, b) == Inner(a, b)`、`ApaFoldSet(Op, -1, Rm)`                                                                                                                                                                                         | 受理（転送する callback。指摘 2）                  | `x = 9`                               | 観測（レビュー） |
| `record-ignored-operand` | `K(u, w) == w`、`Op(acc, el) == IF el.s = 1 THEN K(acc, el.p) ELSE acc`、`ApaFoldSet(Op, -1, Rs)`                                                                                                                                                                                                     | 受理（累積値を捨てる `call`。指摘 2）              | `x = 3`                               | 観測（レビュー） |
| `record-alias-plus`      | `Op(acc, el) == LET k == acc + 1 IN IF el.s = 1 THEN el.p ELSE k`、`ApaFoldSet(Op, -1, Rs)`                                                                                                                                                                                                           | 拒否（累積値から計算した LET。指摘 1）             | `x = 4`                               | 観測             |
| `record-index-mismatch`  | `K(u, w) == w`、`Op(acc, el) == IF el.s = 1 THEN el.p ELSE K(acc, el.p + 100)`、`ApaFoldSet(Op, -1, Rs)`                                                                                                                                                                                              | 拒否（`Kept` の葉がない。指摘 1）                  | `x = 107`                             | 観測             |
| `record-two-keys-p`      | `Order == <<[p \|-> 0], [q \|-> 0]>>`、`Op(acc, el) == IF el.s = 1 THEN el.p ELSE acc`、`ApaFoldSet(Op, -1, {[s \|-> 1, p \|-> 1, q \|-> 2], [s \|-> 1, p \|-> 2, q \|-> 1], [s \|-> 0, p \|-> 0, q \|-> 0]})`                                                                                        | 拒否（2 つの key が逆の向きに違う。指摘 5）        | `x = 2`                               | 観測             |
| `record-two-keys-q`      | 同じで `Order == <<[q \|-> 0], [p \|-> 0]>>`                                                                                                                                                                                                                                                          | 拒否                                               | `x = 1`                               | 観測             |

before の予測: 受理の 12 行は、v1・v2 とも順序の拒否で失敗する。`tuples` は文字列の文言、ほかは record の文言。

- 0d2fca12 の probe で、`record-pick-one` 以外の最初の 6 行と同じ形が、この文言で拒否されることを確かめた。
- 前提レビューの probe は、最初の 7 行のすべてと `quint-default-arm`・`quint-arm-if` を、v1・v2 で同じ文言で拒否した。
- `record-quint-arms`・`record-forward`・`record-ignored-operand` は、走査が body を見る前に拒否するので同じ文言になると予測する。

拒否の 18 行は before と after で同じ文言で拒否される。`pick-string` も、走査が最初に見つける record の文言になる。`error` は after でも走査の文言で、CASE のエラーの文言を返さないことも確かめる。

Rust の回帰は `crates/rtlc/tests/fold_order.rs` に置き、IR v1 の展開と v2 の `call` を直接組んで両方を検査する（v2 だけと書いたものを除く）。

| テスト                                                                 | 内容                                                                                                                                                                                                                                                          | before                |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------- |
| `a_selector_with_at_most_one_selected_element_is_accepted`             | variant の集合で選ばれる要素 0 個・1 個。`OTHER` のある形と、`unmatched-case` で終わる形（着かない）                                                                                                                                                          | 失敗（record の文言） |
| `selected_elements_that_differ_in_one_entry_are_accepted`              | 同じ tag の variant 2 個（整数）、同じ domain の record で 1 つの field だけ違う 2 個                                                                                                                                                                         | 失敗                  |
| `selected_elements_without_strings_or_records_are_accepted`            | `tuples` と同じ形                                                                                                                                                                                                                                             | 失敗（文字列の文言）  |
| `calls_in_the_step_are_walked_with_their_operands`                     | v1 の展開した木と v2 の `call` で、Quint の累積値を返す腕（`capture` と `parameter` の両方）、`_ =>` の腕、条件のある腕、累積値を捨てる `call`、転送する callback、累積値を名前に束ねた LET                                                                   | 失敗                  |
| `a_wide_match_with_many_kept_arms_is_accepted`                         | 累積値を返す腕が 70 個ある網羅した `match`（v2 は 70 個の `call`。入れ子ではなく幅）を v1 と v2 で受理（R2）                                                                                                                                                  | 失敗                  |
| `a_shared_callee_is_classified_once_per_context`                       | v2 だけ（v1 の IR は木で共有を表せない）。60 段の `D_i(u, e) == IF e.s = i THEN D_{i+1}(u, e) ELSE D_{i+1}(u, e)` の最後に `IF e.s = 1 THEN e.p ELSE u` を置き、`Rs` で受理（3）。要約を共有しなければ 2^60 の経路をたどって終わらない（R2）                  | 失敗                  |
| `a_long_case_chain_is_walked_in_a_loop`                                | 300 個の腕の `CASE`（動的評価の上限 256 を超える）を v1 と v2 で受理。最後の腕か `OTHER` まで進む要素を含める（R3）。JSON の要求の decoder の深さ 128 に掛かるので fixture にはしない（指摘 8）                                                               | 失敗                  |
| `a_selector_fold_reports_its_budget_instead_of_a_refusal`              | 完了する work 未満のすべての予算で `bounded`（R1 の対照と同じ形）、再帰の深さで `bounded` / `evaluation`。v2 で、選ばれる葉の評価が入れ子の上限に届く形（300 段の `D_i(z) == D_{i-1}(z) + 1`）は `Safety evaluation nesting exceeds 256` をそのまま返す（R3） | 失敗（走査の拒否）    |
| `selector_shape_checks_report_their_budget`                            | 選ばれた要素が 2 個以上の入力を `SharedDomain`（`pick-many`）と `IdFree`（`tuples`）で用意し、完了する work 未満のすべての予算で `bounded` を返し、順序の拒否を返さない（指摘 3）                                                                             | 失敗                  |
| `the_known_ir_version_differences_are_pinned`                          | 「v1 と v2 で分類が分かれる形」の 4 つの対照（64 段と 65 段の転送、`K(Id(acc), el)`、捨てられる引数だけで要素を読む body、捨てる `call` に累積値を渡す条件と選ばれる葉）                                                                                      | 失敗（受理の側）      |
| `selected_elements_whose_order_needs_intern_ids_are_refused`           | 選ばれた 2 個が tag 違い（`equal-leaf` の形を含む）、値が文字列、値が record。同じ domain で 2 つの key が逆の向きに違う 2 個（`record-two-keys-*` の値、field の順の両方）                                                                                   | 通る                  |
| `a_selector_branch_or_condition_that_reads_the_accumulator_is_refused` | 選ばれる葉が累積値を読む（`Cnt`）、条件が累積値を読む（issue の `Mx`、`first-wins` の形）                                                                                                                                                                     | 通る                  |
| `an_unselected_branch_that_changes_the_accumulator_is_refused`         | `OTHER -> acc + 1`                                                                                                                                                                                                                                            | 通る                  |
| `near_misses_of_a_kept_call_are_refused`                               | v1 と v2 で `record-alias-plus` と `record-index-mismatch` の形（指摘 1）                                                                                                                                                                                     | 通る                  |
| `a_body_without_an_unselected_branch_is_not_a_selector`                | `Last` を同じ tag の整数の variant 2 個に                                                                                                                                                                                                                     | 通る                  |
| `a_selector_body_error_turns_into_the_order_refusal`                   | `unmatched-case` に着く要素がある。文言は走査の文言で、CASE の文言ではない                                                                                                                                                                                    | 通る                  |
| `a_selector_over_a_source_with_mixed_field_kinds_is_refused`           | 元の集合の field の種類が食い違う、選ばれない要素に model value がある（走査の最初の理由を返す）                                                                                                                                                              | 通る                  |

`the_known_ir_version_differences_are_pinned` の before は、v1 の受理の側（64 段・65 段の転送、`K(Id(acc), el)`、分かれる形の 4 の 2 つ）が順序の拒否で失敗する。`a_long_case_chain_is_walked_in_a_loop`・`a_wide_match_with_many_kept_arms_is_accepted`・`a_shared_callee_is_classified_once_per_context` の before も同じ拒否で失敗する。`crates/rtlc/src/safety_prepared.rs` の今のテストと同じ形で、`Selector` の分類が prepared program に 1 回だけ計算されることも確かめる。

TS の回帰は `tests/tlc-differential/regression-test.ts` に置く。

- `foldSelectorControls` は今の 2 つの loop（fixture との照合と、frontend・IR の版・checker の一致）に足す。
- `foldSelectorVariantControls` には新しい loop を足し、次を確かめる。
  - fixture の digest。
  - Rust frontend の v1 / v2 の program を Wasm と native で `check-safety` した応答の一致。
  - fixture の `values` と `unsupported` の照合。
  - v1 と v2 の status・値・拒否の文言の一致。

- 経路: Rust frontend の native / Wasm を両方の一覧で、TS frontend の native / Wasm を `foldSelectorControls` で、v1 / v2 の before と after を流す。frontend を変えないので、両 frontend の IR は before と after で byte 単位で同じになることも要求する。
- 許す差: 新しい 30 行だけ。それ以外の差は 0 件を要求する。
- build・test・benchmark は同時に流さない。

## 人工故障

実装が Green になった後に、scratch の写しへ 1 つずつ植え、上の Red・対照の組を流す。どれも commit しない。検出は、名前を挙げたテストが期待どおりに失敗することとする。見逃した故障があれば採用せず、その故障を検出する対照を次の評価の前に plan へ追記する。F8〜F13 は前提レビューの後に足した（指摘 1・3・8）。

| 故障                                              | 植え方                                                                       | 期待する検出（TLC と違う順の行）                                                                                                                                                                                              |
| ------------------------------------------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 2 個以上選ばれても受理する                     | `OneSelected` から形を見ずに `ManySelected` へ進める                         | `pick-record`・`pick-record-reversed`・`pick-string`・`equal-leaf`・`record-pick-record` と `selected_elements_whose_order_needs_intern_ids_are_refused` が値を返して失敗（`pick-record-reversed` で `[Beta \|-> 1]` を返す） |
| F2 文字列を intern ID に依らないとみなす          | 「文字列と record を含まない」の確認から文字列を外す                         | `pick-string`・`pick-string-reversed`（`"Beta"` を返す）と同じテストの文字列の行                                                                                                                                              |
| F3 値の変化で数える                               | 選ばれる葉の値が累積値と等しい要素を `Kept` と数える                         | `equal-leaf`・`equal-leaf-reversed`（9 を返す）と同じテストの `equal-leaf` の形                                                                                                                                               |
| F4 選ばれない枝が累積値そのものかを見ない         | 累積値を読む葉も `Kept` とする                                               | `other-changes`（7 を返す。TLC は 8）と `an_unselected_branch_that_changes_the_accumulator_is_refused`                                                                                                                        |
| F5 k 以外の値が等しいかを見ない                   | `SharedDomain` で domain と 1 つの key の値だけを確かめる                    | `record-two-keys-q`（2 を返す。TLC は 1）と同じテストの 2 つの key の行                                                                                                                                                       |
| F6 body のエラーを置き換えない                    | `Selector` の経路でエラーをそのまま返す                                      | `error`・`error-zed-first`（CASE の文言を返す。TLC は 7）と `a_selector_body_error_turns_into_the_order_refusal`                                                                                                              |
| F7 元の集合の比較可能性を確かめない               | `Selector` で `same_kinds_within` と `walk_nested_kinds` を飛ばす            | `a_selector_over_a_source_with_mixed_field_kinds_is_refused`（Rust だけで、TLC の行はない）                                                                                                                                   |
| F8 累積値を渡す `call` を中を見ずに `Kept` とする | A か C に累積値の参照がある `call` を、callee の body を見ずに `Kept` にする | `record-alias-plus`（3 を返す。TLC は 4）と `near_misses_of_a_kept_call_are_refused`                                                                                                                                          |
| F9 R' を位置で作らない                            | ある引数が累積値なら、callee のどの `parameter` も累積値とみなす             | `record-index-mismatch`（3 を返す。TLC は 107）と同じテスト                                                                                                                                                                   |
| F10 条件が累積値を読んでよい                      | 規則 2 の「c は R を読まない」を外す                                         | `first-wins`・`first-wins-reversed`（7 を返す。reversed の TLC は 3）と、同じテストの `Mx` の形                                                                                                                               |
| F11 選ばれる葉が累積値を読んでよい                | 規則 4・6 で、累積値を読む葉を `Selected` とする                             | `reads-acc` と同じテストの `Cnt` の形（機械的な検出だけ。下の注）                                                                                                                                                             |
| F12 形の確認の予算切れを `Refused` にする         | 形の確認のエラーをすべて「形なし」とする                                     | `selector_shape_checks_report_their_budget`（予算の一部で順序の拒否を返す）                                                                                                                                                   |
| F13 `if` の連鎖を段ごとに深さを使ってたどる       | 経路の評価で `alternative` ごとに `descend` を使う                           | `a_long_case_chain_is_walked_in_a_loop` の v2（最後の腕まで進む要素で `Safety evaluation nesting exceeds 256` を返す）。v1 には実行時の入れ子の上限がないので、検出は v2 だけ（R3）                                           |

F11 の注: 選ばれる葉が累積値を読んでも、条件が累積値を読まず、選ばれた要素が `IdFree` か `SharedDomain` なら、選ばれた要素は TLC と rtlc で同じ順に合成される。選ばれた要素が 1 個以下なら、その葉が読む累積値は初期値である。そのため、F11 の出力はどの intern の順でも TLC の値と等しく、TLC と違う順の行は作れない。F11 は健全性の故障ではなく、設計で決めた範囲（選ばれる枝は累積値を読まない）の境界の故障で、検出は拒否を期待する対照による機械的なものに限る。前提レビューの再確認がこの議論を確かめた（F11 の下でも規則 2 は条件に累積値を許さないので経路は累積値に依らず、`Cnt` は TLC と同じ 2 で受理される）。

## 互換性

今受理される入力と今の拒否は、新しい 30 行を除いて byte 単位で変わらないことを要求する。変わってよいセルは新しい行の before のセル（順序の拒否）だけで、既存のセルの予測される変化は 0 件。

| 対象                     | recipe                                                                    | 比べるもの                                                                          | 予測する変化                     |
| ------------------------ | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------- |
| fold の fixture          | `just safety-test`（`regression-test.ts`）                                | 既存 85 ログの digest、`expected.json` の既存 85 行、各行の status・値・文言・trace | 0（新しい 30 行の追加だけ）      |
| rtlc の回帰              | `just rtlc-test`                                                          | `fold_order.rs` と `safety_definition_tests.rs` の既存のテスト                      | 0                                |
| compiler・Quint の生成物 | `just compiler-test`、`just quint-test`                                   | 既存のテスト                                                                        | 0                                |
| 0089 の観測の 84 入力    | `evals/experiments/fold-order/grid.rs`（README の手順で before と after） | v1・v2 の 168 セルの status・work・拒否の文言                                       | 0（selector の形の body がない） |
| 完全応答 corpus          | `just evaluator-corpus`（0089 と同じ 264 比較）                           | IR の版、program、work を含む結果、拒否の応答                                       | 0                                |
| 時間論理                 | `just temporal-parity`（156 モデル・1,560 要求）                          | native / Wasm の応答                                                                | 0                                |
| 変えない source          | sha256                                                                    | 上の 5 つの path                                                                    | 0                                |

grid は 0089 の保存済みの run と比べず、before と after を同じ手順で新しく測って比べる（0089 の後の変更で work が変わっている可能性があるため）。

## 性能

- 分類: `Selector` の判定は、今と同じく走査が最初の文字列・record を見つけた時だけ、fold の node ごとに 1 回計算する。今受理される fold はこの経路を通らない。
- 経路の評価と形の確認: `Selector` の受理でだけ走る。要素ごとの状態の更新は定数の work、形の確認は 2 個目以降の選ばれた要素の値の大きさに比例する。元の集合の比較可能性の確認（要素数の 2 乗）は R0・R1 と同じ費用を引き継ぐ。
- `Plain` と `Union` の要素ごとの loop と、`check_fold_order` の走査は、今のコードを変えない。受理の型を enum にする変更は、loop の前に 1 つの `match` を置く形にする。`Plain`・`Union` からは今の `Option` を作り、`Selector` からは別の関数を呼んで返す。loop の中に分岐は足さない。

Criterion を流すかは、次の機械的な条件で決める（前提レビューの後、指摘 9）。

- 条件: `eval_fold` と `check_fold_order` の差分に、上の 1 つの `match`（受理の型の写しと `Selector` の分岐の呼び出し）と、`check_fold_order` が返す値を enum に写す行以外の変更がある。
- 条件に当たれば、0089 と同じ条件（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before）で、rtla-compiler の `quint_generated` の SetFold と NestedFold の v1 / v2 を流す。10% 以上の後退は同じ条件の ABBA で再確認し、再現する後退を残したまま採用しない。
- 条件に当たらなければ Criterion は流さない。どちらの場合も、上の互換性の表の work の完全一致を決定的な確認とする。

新しい経路の費用は閾値を置かずに記録する（run `0130-new-path`、`evals/experiments/fold-order/fold_cost.rs` と同じ手順）。

- 64 要素の variant の集合を Next で `Pick` の形の body で畳むモデルを使い、選ばれる要素が 1 個のものと、64 個すべてが同じ tag で整数の値のもの（`SharedDomain`）の 2 つを測る。
- 同じ大きさの整数の集合の fold を並べて測る。
- 状態数 1 と 64、v1 と v2 で、`check` の work と中央値時間を測る。時間は判定に使わない。
- 状態数 64 / 1 の比で、判定を状態ごとにやり直していないことを確かめる（0089 と同じ）。

## 記録と完了条件

run は追記のみ。`evals/runs/0130-*` に、source / binary / 入力・driver・実行順・予算・host・終了コードを保存し、失敗も残す。commit するのは iteration が引用する summary だけにし、大きな出力は消した数・バイト数・digest を `reduced.json` に残す。記録する時点で、実行したホストの絶対パスとユーザー名を placeholder に置き換える。

予定する run は次のとおり。

- `0130-red`（before の Red）
- `0130-tlc`（新しいログの採取）
- `0130-paths`（新しい 30 行の全経路）
- `0130-grid`
- `0130-corpus`
- `0130-temporal-parity`
- `0130-new-path`
- `0130-faults`
- `0130-evaluate`
- `0130-audit`
- 性能の条件に当たった場合は `0130-abba-N`

終了前に次の recipe を実行する。

- `just check`、`just wasm-test`、`just safety-test`、`just rtlc-test`、`just compiler-test`、`just quint-test`
- `just portable-build` / `just portable-test`
- `just evaluate` / `just replay-evaluation`
- `just support-check`

次の文書を更新する。

- `crates/rtla-compiler/README.md` の集合 fold の段落
- `fixtures/tlc-apalache-folds/README.md`（入力の件数、Variants の固定、selector の説明と対照の表）
- `docs/rust-frontend.md` と `docs/rust-safety.md` の fold の順序の記述
- `crates/rtlc/SUPPORT.md` と `crates/rtla-compiler/SUPPORT.md` の集合 fold の項目

TS のライブラリの source（`packages/idealis/src`）は変えないので `just mutation` は対象外とし、その理由を記録する。`just browser` は任意で、流したら記録する。PR の本文は #139 を閉じない書き方にし、候補 2 と遅延評価の差の 2 つの issue を参照する。

次がそろったときに採用する。

- Red から Green。受理の 12 行と Rust の受理のテストは、before で順序の拒否、after で TLC と同じ判定・値。native と Wasm、v1 と v2 の status・値・文言が一致する。「v1 と v2 で分類が分かれる形」の対照は、書いた差のとおりになる。
- 拒否の 18 行と Rust の拒否のテストが、今と同じ文言で拒否される。
- F1〜F13 がそれぞれ、挙げたテストで検出される。
- 許す差の外で、before と after の結果・work・IR に差がない。
- 性能の条件に当たった場合は、再現する 10% 以上の後退がない。

## 範囲外と未決の問い

範囲外:

- 候補 2（数える・`/\`・`\/`・max / min）と候補 3（intern の順の表）。理由は「候補」のとおり。issue の再現 3 は `reads-acc` と Rust の対照で拒否のまま記録し、#139 は閉じない。候補 2 は follow-up の issue で扱う。その issue には F11 の注の観察（選ばれる枝が累積値を読んでも、条件が累積値を読まず、選ばれた要素の形の規則を満たせば順序に依らない合成になる）を材料として載せる。この観察は、前提レビューの再確認が議論として確かめた（F11 の注）。実装と対照では確かめていない。
- 選ばれない枝を持たない step（`Last`）。すべての要素が選ばれる場合の受理は、元の集合全体の比較が intern ID に依らないことを求め、#101 の候補 D になる。
- 選ばれた葉の値がすべて等しい（`Arena::equal`）なら、形の確認なしに受理する拡張（`IF p(e) THEN TRUE ELSE acc` など）。前提レビューの任意の提案で、健全だが今回は入れない。
- `SharedDomain` の入れ子（k の値がさらに 1 つの field だけ違う record など。Quint の record の payload で起こる）と、2 つ以上の key が同じ向きに違う組（前提レビューの probe では TLC の値が field の順に依らなかった）。今回は k の値に文字列と record を許さず、違う key は 1 つに限る。
- 「v1 と v2 で分類が分かれる形」の 4 つと、`frame`、再帰する定義への `call`。
- R0・R1 の分類は `call` の中をたどらないままで、転送する callback の v1・v2 の差は今のまま。
- TLC の遅延評価と rtlc の即時の評価の差（`Plain` の経路の body のエラー、初期値のエラー）。別の issue にする。
- TS frontend の `EXTENDS Variants` 対応、rquint の fold、集合の構築の比較可能性（#113）。

未決の問い（owner に確認したいこと。推奨の既定を添える）:

1. R0・R1 にも `call` の中をたどる規則を入れて、転送する callback の v1・v2 の差をなくすか。推奨: 別の issue にする。今の受理を広げる変更で、この iteration の範囲を越える。
2. Variants の固定の版の表記。推奨: issue が使った 0.62.4 を記録し、v0.63.0（frontend の対象）と同じ byte 列であることを README に書く。

最初の版の未決の問いのうち、次の 3 つはここで決めた。

- 1（候補 2）: follow-up の issue にする（指摘 6）。
- 3（Quint の `_ =>` の腕）: Red の行にした（指摘 4）。
- 5（TLC が評価しない要素のエラー）: 前提レビューの probe で TLC の遅延評価を確かめ、過小な受理として残し、即時の評価の差を別の issue にする（指摘 7）。

## 前提レビューの後に変えた条件

前提レビューは、直すことを条件に受理した（指摘 9 件: major 2、medium 4、low 3）。測る前に、次をこの plan の中で直した。レビューの probe（固定 TLC、0d2fca12 の v1 / v2）で見た値は、表の「出所」に「観測」と書いた。

1. **指摘 1（major。`call` を通る `Kept` に負の対照と故障がない）**
   - 直したこと:
     - frontend が出す 2 つの近い形を、`foldSelectorControls` の拒否の行と Rust の `near_misses_of_a_kept_call_are_refused` に足した。`record-alias-plus`（`LET k == acc + 1`、TLC は 4）と `record-index-mismatch`（`K(acc, el.p + 100)`、TLC は 107）である。
     - 故障 F8（中を見ずに `Kept`）と F9（R' を位置で作らない）を足した。
     - 対照はあるが故障がなかった 2 つの規則に、F10（条件が累積値を読んでよい）と F11（選ばれる葉が累積値を読んでよい）を足した。F10 には `Mx` の値が TLC と変わらないので、TLC と違う順を持つ `first-wins` の組を足した。F11 は出力が常に TLC と等しいことを注に書いた。
   - 理由: 経路の評価は `Kept` の葉を評価しないので、`call` の認め方の誤りはそのまま誤った受理の値になる。今の対照はどれもその誤りを検出しなかった。
2. **指摘 2（major。v1 と v2 で分類が分かれる）**
   - 直したこと:
     - レビューの (a) を選び、「selector と認める形」と「経路の評価」を、`call` の中を代入でたどる規則に書き直した（規則 5）。
     - 誤っていた v1・v2 の一致の記述を、「v1 と v2 で分類が分かれる形」の 3 つを除く形に直し、3 つを対照で固定した（`the_ir_versions_differ_only_in_the_listed_shapes`）。
     - 条件のある Quint の腕（`quint-arm-if`、`record-quint-arms`）、累積値を捨てる `call`（`record-ignored-operand`）、転送する callback（`record-forward`）を受理の行と Rust のテストに足した。
     - 「範囲外」から、転送する callback と 2 段以上の `call` を外した。
   - 理由: v1 は operator と LET の lambda を展開し、v2 は `call` のまま残す。そのため、同じ TLA の入力が版で違う分類になっていた。Quint は `match` の腕をすべて LET の lambda に下ろすので、条件のある腕は v2 で #139 の拒否のまま残っていた。
3. **指摘 3（medium。形の確認の中の予算切れの欄がない）**
   - 直したこと:
     - 遷移の表の `OneSelected`・`ManySelected` の `Selected` の欄に足した。形の確認の予算切れと `evaluation-budget` はそのまま返し、確認のほかのエラーは `Refused` にする。
     - 形の確認が要素ごとと cell ごとに tick を使うことを書いた。
     - 選ばれた要素が 2 個以上の入力で両方の形の予算の掃引（`selector_shape_checks_report_their_budget`）と、故障 F12 を足した。
   - 理由: エラーを「形なし」と扱う実装は、予算切れを順序の拒否に変える。0089 の 3 回目のレビューで直した誤りと同じ形である。今の掃引は形の確認に届く入力を持たなかった。
4. **指摘 4（medium。`_ =>` の腕が未決の問いのまま）**
   - 直したこと: `quint-default-arm`（Rust frontend、TLC は 9）を Red の行にし、v2 の IR テストに `_ =>` の腕を入れた。Quint の腕を record で書いた `record-quint-arms` を TS の経路に足し、未決の問い 3 を閉じた。
   - 理由: #139 の動機の Quint の使い方はこの形で、規則は覆っていたが、どの対照も通っていなかった。TS の LET の lambda の lowering も、どの行も通っていなかった。
5. **指摘 5（medium。拒否の対照が 1 つの intern の順でしか採取されていない）**
   - 直したこと:
     - 逆の intern の順の行を足した: `pick-string-reversed`（`"Alpha"`）、`equal-leaf-reversed`（7）、`error-zed-first`（7）。
     - 2 つの key が逆の向きに違う組を、field の順の両方で足した: `record-two-keys-p`（2）、`record-two-keys-q`（1）。
     - TLC で採取する拒否の組は、故障版の出力が TLC の値と違う順を少なくとも 1 つ含むことを条件にした。
     - これらの値はレビューの probe で見てから書いたことを、「出所」の列と「仮説と予測」に書いた。
   - 理由: 1 つの順だけでは、故障版の出力が TLC の値と一致し、なぜ拒否が要るかを fixture が示さなかった。
6. **指摘 6（medium。#139 をどう扱うかが書かれていない）**
   - 直したこと: 冒頭と「範囲外」と「記録と完了条件」に、PR は #139 を参照するだけで閉じないことを書いた。期待の 3（数える・and・max）が残ること、候補 2 の follow-up の issue を立てることも書いた。
   - 理由: 期待の 1・2 だけを満たす変更で、PR や iteration が #139 を解決済みと報告するおそれがあった。
7. **指摘 7（low。TLC の遅延評価と初期値）**
   - 直したこと:
     - 等しさの主張を、初期値の評価が成功する入力に限った（不変条件、理由の 5）。
     - 理由の 4 の「確かめていない」を、レビューの probe の結果に替えた。
     - 未決の問い 5 に答えて閉じた。
     - 即時の評価の差（`Plain` の経路と初期値）を別の issue にすることを書いた。
   - 理由: TLC は選ばれた要素があると初期値も前の step も評価しない。rtlc は初期値を fold の前に評価するので、この差は before からあり、この変更の範囲ではない。
8. **指摘 8（low。長い `CASE` の連鎖）**
   - 直したこと: 分類と経路の評価のどちらも `if` の連鎖を loop でたどり、段ごとに深さを使わないことを書いた。300 個の腕の対照 `a_long_case_chain_is_walked_in_a_loop` と故障 F13 を足した。`call` に入るのは 64 回までとした。
   - 理由: 連鎖を再帰でたどると、網羅した `match` の腕の多い fold が、入れ子の上限で拒否か `evaluation` の `bounded` になる。
9. **指摘 9（low。Criterion の条件が機械的でない）**
   - 直したこと: Criterion を流す条件を、`eval_fold` と `check_fold_order` の差分が受理の型の写し以外の行を含むことにした。条件に当たれば `quint_generated` の SetFold・NestedFold の v1 / v2 を ABBA で流す。64 要素の variant の集合の費用を整数の fold と並べて記録する run `0130-new-path` を足した。
   - 理由: 「要素ごとの loop に触れたか」は判断に依っていた。0089 が記録した新しい経路の費用に当たる記録もなかった。

レビューの任意の提案のうち、累積値を状態の payload に持たせる形（`NoneSelected { initial }` など）は入れていない。遷移の表と不変条件は変えずに残した。選ばれた葉の値がすべて等しい場合の拡張は「範囲外」に書いた。

### 再確認の後（R1〜R3）

前提レビューの再確認は、直すことを条件に受理した（指摘 3 件: medium 2、low 1）。再確認の probe（固定 TLC）は、前の版で予測した 5 行の値（`first-wins` 7、`first-wins-reversed` 3、`record-quint-arms` 7、`record-forward` 9、`record-ignored-operand` 3）と F11 の注の議論を確かめた。5 行の「出所」を「観測（レビュー）」にし、F11 の注と「範囲外」にそのことを書いた。測る前に、次をこの plan の中で直した。

1. **R1（medium。分かれる形の一覧が足りず、一致とすべてを挙げたという記述が誤っていた）**
   - 直したこと:
     - 累積値を、それを捨てる `call` に渡す形が条件か選ばれる葉の中にある場合を、分かれる形の 4 にした（v1 は `Selector`、v2 は `Dependent`）。
     - 再確認の probe の 2 つ（`IF K(acc, el).s = 1 THEN el.p ELSE acc` は TLC で 3、`IF el.s = 1 THEN K(acc, el.p) + 1 ELSE acc` は TLC で 4）を、Rust の IR テストの対照として固定した。
     - v1・v2 の一致の記述と、一覧がすべてだという記述を狭めた。テストの名前も、一覧がすべてだと読めないように `the_ir_versions_differ_only_in_the_listed_shapes` から `the_known_ir_version_differences_are_pinned` に替えた。
     - 規則 2・4 は構文の数え方のまま残す。
   - 理由: 規則 5 は `call` が木の node のときだけ代入する。規則 2・4 の `mentions` は、callee が読まない引数に渡した累積値も読むと数える。v1 は展開でその引数を消すので、同じ入力が版で分かれる。
2. **R2（medium。64 の上限の意味が決まっていなかった）**
   - 直したこと:
     - 上限を `call` の入れ子の深さ 64 段と決めた。
     - (定義, R') の組の要約（形に合うか、`Kept` と `Selected` を持つか、下の入れ子の高さ）を 1 回だけ計算して使い回すことにした。
     - 分類の費用の上限を書いた。node の訪問は Σ_d k_d × |body(d)| 以下で、k_d ≤ 2^(parameterCount + captureCount)。frontend の出力（k_d ≤ 1）では IR の node 数に比例する。
     - 対照を 2 つ足した。累積値を返す腕が 70 個の網羅した `match`（v1・v2 で受理）と、共有する callee の 60 段の連鎖（v2 で受理）。
   - 理由: 入る回数の合計で数えると、累積値を返す腕の多い幅の広い木が v2 だけ拒否された。深さで数えて要約を使わないと、共有する callee を経路ごとにたどり直し、予算の外で 2^段数 の時間がかかった。高さは組だけで決まるので、要約を共有しても上限の判定は変わらない。
3. **R3（low。入れ子の上限の記述が誤り、v2 の上限を順序の拒否に変えていた）**
   - 直したこと:
     - 入れ子の上限の記述を直した。v2 は再帰しない文脈で protocol の `Safety evaluation nesting exceeds 256`、再帰する文脈で 128 を超えると `evaluation-budget` を返す。v1 は実行時の上限を持たず、frontend が compile のときに 40 段で拒否する。
     - `Selector` の経路は `Safety evaluation nesting exceeds 256` を `evaluation-budget` と同じくそのまま返すことにし、遷移の表の `Error` の欄と理由の 4 に足した。
     - 選ばれる葉の評価がこの上限に届く v2 の対照を、予算のテストに足した。
     - 分かれる形の 1 は、IR を手で組んだ場合にだけ着くと書いた。
     - F13 の検出を v2 だけにした。
     - 300 個の腕の対照に、最後の腕か `OTHER` まで進む要素を入れることにした。
   - 理由: 入れ子の上限は資源の上限で、順序の拒否に置き換えると、別の理由の拒否として報告してしまう。v1 には実行時の上限がないので、F13 は v1 では観測できない。最後の腕まで進む要素がなければ、v2 でも上限に届かない。

## Stage T で見つけた条件の変更

テストを書く途中で、実装の前に次の 4 つが分かった。採取した 30 行の TLC の値は、すべてこの plan の値と一致した。ほかの Red は、この plan の before の列のとおりに失敗した。次を Stage I の前の条件の変更とする。

1. **300 個の腕の `CASE` の連鎖は組めない。**
   - 静的な検査（`validate_with`）が、fold を評価する前に `Safety expression nesting exceeds 48` で拒否する。`if` の `alternative` を 1 段ずつ数え、v1 と v2 のどちらでも同じだった。
   - 検査は変えない。
   - 300 個の腕の要件と故障 F13 を外す。R3 で足した「最後の腕か `OTHER` まで進む要素」の要件は、F13 を観測するためのものだったので、一緒に外れる。
   - 長い連鎖の対照は、Stage T が書いた 40 個の腕の連鎖とする（`a_long_case_chain_is_walked_in_a_loop`。Red は順序の拒否）。
   - `if` の連鎖を loop でたどる規則は、設計の要件として残す。その証拠は、40 個の腕の対照と code review である。
   - F13 には、実行して検出できる対照がない。検査を通る program の `if` の連鎖は 48 段までで、動的評価の上限（256）に届かない。そのため、`alternative` ごとに `descend` を使う誤りは、どの入力でも結果に現れない。
   - 採用の条件の「F1〜F13」は「F1〜F12」と読む。
2. **70 個の腕の幅の広い `match` は、釣り合った `if` の木として組んだ。**
   - 70 段の連鎖にすると、同じ検査の上限に掛かる。
   - 木は累積値を返す `call` を 70 個持ち、`call` の入れ子は浅い。そのため、`a_wide_match_with_many_kept_arms_is_accepted` は、入れ子の深さの上限を幅の広い木で確かめる対照のまま残る。
3. **入れ子の深さの数え方を決める。**
   - 上限の深さは、fold の callback の body より下で 1 つの経路に入れ子になる `call` の node の数と定義する。v2 で fold の body から callback を呼ぶ `call` は数えない。
   - 深さ 64 は v1 と v2 で受理し、深さ 65 は v1 で受理、v2 で順序の拒否とする。これは Stage T が `the_known_ir_version_differences_are_pinned` に書いたとおりで、規則 5 の「64 段」と分かれる形の 1 はこの定義で読む。
4. **prepared program で `Selector` の分類が 1 回だけ計算されることのテストは、Stage I で書く。**
   - このテストは product の source（`crates/rtlc/src/safety_prepared.rs` の test module）にあり、新しい状態 `OrderIndependence::Selector` が要る。
   - Stage T の後に足すテストは、これだけである。

## CodeRabbit のレビューの後に変えた条件

2026-11-30。PR #142 への CodeRabbit のレビューのうち、次の 2 つが plan の条件を変える。変えない指摘と理由は iteration の「レビュー（PR #142）への対応」に書く。

1. **fold の body が `call` のとき、引数と capture の並びを問わない。**
   - 「body の取り出し」の「v2 は `call` の `arguments` がちょうど `[bound accumulator, bound accumulator + 1]` で、`captures` が 2 つの slot を読まないときだけ」を、次に置き換える。この並びのときの分類（`Constant`・`Union`・`Selector`）は今のまま。
   - 並びが違うとき（累積値と要素を入れ替えた引数、累積値を capture で渡す形、引数が要素から計算した式の形）は、`Constant` の判定（どの引数・capture も 2 つの slot を読まない）の後に、body の `call` そのものを R = {`bound accumulator`} で規則 5 に当てはめる。要素を読み、`Kept` と `Selected` の葉があるときだけ `Selector`、それ以外は `Dependent` のまま。`Union` と、要素を読まない形（`Constant`）は広げない。
   - 理由: 規則 5 の R' は引数・capture の位置ごとに作るので、「TLC と同じ結果になる理由」の 1〜5 は root の並びに依らない。経路の評価は、すでに body の `call` に `callee_references` を使っている。分類だけが並びを限っていた。今受理される入力の結果・work・IR は変わらない（今は `Dependent` で拒否される入力だけが対象）。
   - 両 frontend は並びが違う callback を出さない。この変更で受理が増えるのは手で組んだ IR だけである。
2. **形の確認の費用に、走査する集合の members と関数の key・値の数を足す。**
   - 「形の確認は 2 個目以降の選ばれた要素の値の大きさに比例する」を満たすため、`without_text` が cell をたどるとき、その cell の members と関数の key・値の数だけ work を使う。値が整数だけの列も、幅に比例して予算に届く。
   - 理由: 共有する値は 1 回だけ展開する（`visited`）が、cell の幅の走査に work がなく、残りの予算が少ないときに幅に比例する確保と走査が予算の外で走る。

### 2 回目のレビューの後（2026-11-30）

1. **並びの違う root の `call` は、root の下を深さ 0 から解析する。** root の引数・capture から R を作り（`callee_references`）、callee の body を R で規則 5 に従ってたどる。root の `call` は上限の深さに数えない。並びが正規の場合と同じで、root を数えるのは誤りだった。
2. **選ばれる形の分類がたどる (定義, R') の組の数に上限を置く。**
   - 上限は 4 × 定義の数 + 64 とし、超えたら `Dependent` にする。上限は正規の並びと並びの違う root の両方に使う。
   - 理由: 要約は (定義, R') の組ごとに持つので、定義の連鎖で各段が次の段を R' の違う 2 通りで呼ぶと、組の数が段数の 2 乗の指数で増える。入れ子の深さの上限は組の数を抑えない。両 frontend の出力は、各定義に着く R' が高々 1 つで、組の数は定義の数以下になる。上限は frontend の出力の 4 倍の余裕を持つ。
3. **形の確認は、cell の幅を work に使ってから、その幅の確保と走査を始める。** 残りの予算が少ないとき、幅に比例する確保が予算の前に走らないようにする。`differing_key` の組の確保にも同じ順を使う。
