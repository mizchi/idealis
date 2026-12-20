# 核の意味論（v0.1）

形式ツールを束ねる記述体系の、文法から独立した意味論。正本は参照評価器（`crates/idealis-semantics/src/reference.rs`）で、この文書はその説明。各検査器と写し方は、参照評価器との差分テストで同じ意味であることを示す（[0097](../evals/plans/0097-rmodel-reference.md)）。文法の正本は [`.ideal` の文法](grammar.md) で、この文書は文法に依らない意味だけを述べる。

## 値と範囲

- **sort**: 検査ごとに大きさを決めた、有限のatomの集合。enumは名前の付いた、ちょうど1つずつのatom。すべてのatomは互いに異なる。
- **関係**: atomのtupleの集合。単項（集合）と二項。
- **型**: 式の型は「sort Sの集合」か「sort Aからsort Bへの二項関係」で、静的に検査する（[0099](../evals/plans/0099-sorts-and-violations.md)）。和・差・積と比較は両辺が同じ型、joinは繋ぐsortが同じ、代入は変数と同じ型でなければ型エラー。`none`はどの型にも合う。sortの違う集合を混ぜる式は書けない。
- **和のsort**: `type Party = Person + Org`は子のatomの和で、自分のatomを持たない。子は和の部分型で、同じ和の子どうしの和・比較は和の型を持つ（[0100](../evals/plans/0100-sum-sorts.md)）。
- **整数の算術**は正確に評価する。型検査では中間式を含めて符号付き64ビットに収まるかを保守的に調べる。TLA+ 変換では対象の数値範囲でも確認する。両方とも範囲の確認を通ったモデルだけを検査する。状態や引数を列挙する `scope Int` は別に指定する。[算術の静的検査](../crates/idealis-syntax/src/numeric.rs) · [オーバーフローの回帰試験](../crates/idealis-model/tests/values.rs)
- **値**（[0103](../evals/plans/0103-values.md)）: `Int`、`Bool`（`true`と`false`のenum）、`data Money = { amount: Int, currency: Currency }`。値はatomではなく構造で等しい。関係は値を1つ（`one`）か高々1つ（`lone`）持つ。値の集合（`var seen: set Entry`）も宣言できる。scopeの`Int = lo..hi`は、初期状態・引数・recordで数え上げる整数。遷移が範囲の外の値を作った状態は探索せず（組み込みのcheck `Scope`の違反）、探索は完全でなくなる。witnessのないcheckは未確定になる。値のsortは量化しない。
- **算術**: 両辺がInt型の`+`・`-`・`*`は算術。被演算子と整数の比較（`<`など）は、静的に値が1つに決まる式（literal、`#`、束縛変数、`one`の単項の関係、値が1つの式の`one`の関係・fieldのjoin）に限る。空になりうる`lone`の値は型エラーで、実行時の部分的な演算は起きない。
- **部分的な演算**（0での除算、空の集合からの選択など）: 未定義のエラー。そこへ至るtraceをwitnessとして報告し、偽や空に読み替えない。

## 構造と状態

- **設定**: 状態とともに変わらない関係（`rel`）への割り当て。型（定義域の部分集合）と多重度を満たし、`fact`を満たすものすべてを考える。
- **状態**: 変わる関係（`var`）への割り当て。初期状態は型・多重度と`init`を満たすもの。
- **遷移**: actionと引数の値の組ごとに、条件が成り立つとき、代入の右辺を現在の状態で評価して次の状態とする。代入しない`var`は変わらない（暗黙のframe）。
- **更新の違反**を調べるときは、まず保存値が探索範囲に入るかを見る。範囲から出ると `Scope` 違反になる。範囲内で多重度または保存値の `data ... where` を破る更新は `Declarations` 違反になる。違反を起こす更新は組み込み検査の経路に残し、通常の状態検査は合法な到達状態を対象にする。[型と範囲を分ける回帰試験](../crates/idealis-check/tests/data_types.rs)
- **呼び出し**: 定義（predicate・関数・action）の呼び出しは、引数の式を本体に代入する。値として渡さない。
- **1歩の中の読み方**: 条件・代入の右辺・`let`・`if` の条件・`includes` の実引数は、すべて手の前の状態を読む。代入は同時に反映する。`includes` で取り込んだ操作のガードと更新は、取り込む操作のものと連言になり、取り込む側の `update` も手の前の状態を読む。ただし `update` の右辺（右辺の中の `if` の条件を含む）の `x'` は、取り込んだ操作がこの手で `x` に代入する値を読む（#312）。取り込んだ操作が代入しない変数の `x'` は誤り。取り込まれた操作は単独の手ではない。[取り込みの読み方](../crates/idealis-model/CHEATSHEET.md#既存の操作に条件と更新を足す) · [判断の記録](../crates/idealis-model/grammar-decisions.md#既存の操作を取り込む-includes247)
- **選択肢**: `when { c } includes a(…) or when { d } includes b(…)` は、選択肢ごとに1つの操作になる。`fairness` と `transition … on` で操作の名前を書くと、すべての選択肢を指す。[条件ごとに取り込む操作を選ぶ](../crates/idealis-model/CHEATSHEET.md#条件ごとに取り込む操作を選ぶ)

## 問いと結果

- `invariant`: すべての設定で、到達できるすべての状態で成り立つか。
- `reachable`: ある設定で、初期状態から条件を満たす状態に到達できるか。初期状態自身も候補とする。`transition ... on 操作` は、有効なその操作の前後を比較する。
- 結果は用語集（[glossary](glossary.md)）の語で返す。
  - **complete**で探した範囲で: 成り立つ・破れる・到達できる・到達できない。
  - **bounded**: 上限の中で反例・到達がないだけで、完全な検査ではない。
  - **empty**: `fact` を満たす設定と、その設定で `init`・型・多重度を満たす初期状態の組が一つもない。
  - **unreachable**: 初期状態が存在し、調べた範囲に到達条件を満たす状態がない。結果が `bounded` なら、そのトレース長までの未発見を表す。Alloy/SAT の到達性検査は候補がないとき、同じ範囲に初期状態があるかを残りの予算で確認する。確認できなければ `unknown` を返す。[検査器間の照合](../crates/idealis-check/tests/registry.rs)
  - **unknown**: 予算が尽きて判定を出せない。
- 破れる・到達できるの判定には、最短の深さとwitness（trace）を付ける。witnessは参照評価器で検査し直せる。
- **時相の性質**（`eventually`・`eventually always`・`leads_to`・`until`）は無限の実行で判定し、反例は lasso で返す。`unless 名前 { 前件 } { 続く条件 } { 終わりの条件 }` は `[](前件 => (続く条件 W 終わりの条件))` の安全性で、公平性を読まず、反例は有限の経路になる。`until` はそれに終わりの条件がいつか成り立つことを加えた `[](前件 => (続く条件 U 終わりの条件))`。[条件が続く間](../crates/idealis-model/CHEATSHEET.md#条件が続く間を書くunlessuntil)有効な操作がなくなって止まった実行は、止まった状態が続く無限の実行として扱い、どの公平性も満たす。公平性の判定では、状態を変えない1歩（何も変えない操作の実行を含む）を、その操作が起きたとも有効だったとも数えない。`deadlock` はこれと異なり、状態を変えない操作も有効と数える（`--ignore-stutter` で除く）。公平性は `weak`・`strong` で指定する。`weak a` は `a` の引数の組をまとめて1つの操作として扱い、ある組が起き続ければ別の組は起きなくてもよい。組ごとに起きることを求めるときは `weak a(*)` と書く。[公平性](../crates/idealis-model/CHEATSHEET.md#公平性)
- **詳細化**: 詳細なモデルが抽象的なモデルを詳細化するとは、抽象モデルの変数（詳細なモデルの同名の変数か引数のない `derive`）を通して見たとき、到達できるどの初期状態も抽象モデルの初期状態で、到達できるどの1歩も抽象モデルの1歩か、それらの変数を変えない1歩（stutter）であること（#323）。`idealis-check refines` が `refined`・`violated`・`empty`・`unknown` で答える。[詳細化の検査](../crates/idealis-check/README.md#check-that-a-detailed-model-refines-an-abstract-one)
- **仕様**: 用語・規則・境界コンテキストは `.spec.ideal` の仕様に書き、仕様がモデルを参照する。モデルの意味は仕様に依らない。仕様の `claim` は、モデルの性質の判定と期待判定を照らし合わせる（[仕様の書式](specification.md)）。
- **構成**: `config` は、列挙した `rel` とすべての `const` を固定した設定に名前を付ける。`const` は各構成で固定しなければならない。固定しない `rel` は構成の中でも自由で、`invariant` はそのすべての候補で、`reachable` はどれかの候補で答える。構成ごとに上の問いを答える。[一つのモデルを複数の構成で検査する](../crates/idealis-model/CHEATSHEET.md#一つのモデルを複数の構成で検査する)

## まだ決めていないこと

v0 で未決だった時相の性質と公平性、設定の固定、値（Bool・record・列）は、上の項目と [CHEATSHEET](../crates/idealis-model/CHEATSHEET.md) の定義で決まった。残るのは次のもの。

- sortの大きさを「まで」にする書き方（部分集合で表すか）。
