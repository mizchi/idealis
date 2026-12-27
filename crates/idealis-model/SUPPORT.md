# idealis-model の対応チェックリスト

チェック済みは、その項目に記載した検査経路で確認した範囲。構文・型検査、参照評価器、各検査器の対応範囲は個別に記載する。未チェックは未対応または対象外。

## 対応済み

- [x] アダプターは `Model::value_types_in_dependency_order` でレコード・列・variant の宣言を値型の依存順に取得できる。[有限値の lowering](../rprob/src/compile.rs)

- [x] `sig`（scopeでちょうどの大きさ、1〜7、`--limit entity` で64まで）、静的な`rel`と状態の`var`。単項（`set`・`lone`・`one`・`some`）と二項（`A -> m B`）の関係（0091）。
- [x] `entity` は個体を持つ sort と任意の説明を宣言する。1行の説明、`description = """…"""`、言語タグ付きの説明を扱う。型と意味は `sig` と共通。説明は Rust・TypeScript 型と用語集に反映する。[構文の照合テスト](tests/entity.rs)。
- [x] モデルの中の `term … for`・`belongs_to`・`rule` は構文エラーにし、仕様（`.spec.ideal`）での書き方を示す。用語と宣言の対応は仕様の用語の `model = [{ path, name }]` に書く（#326）。[構文の試験](../idealis-syntax/tests/rules.rs) · [辞書の CLI テスト](../idealis-check/tests/dictionary.rs)
- [x] `data Amount = Nat` は名前付きの値を定義し、`Amount(1)` と `.value` を使う。フィールド付きの `data` も既存のレコード表現に落とす。[支払申請のモデル](../../examples/model-patterns/payment-data/payment.ideal)
- [x] `data ... where` は、値自身の数値フィールドと整数リテラル、または二つの数値フィールドの比較を連言で指定する。参照評価器と Rust・TypeScript・Go・MoonBit の生成デコーダーで適用する。`scope` は有限探索の設定。TLA+ では絞り込んだ値域を使い、保存時の述語違反と整数スコープ逸脱を区別する。Alloy への変換は対象外。JSON Schema は構造を記述し、フィールド間の比較はデコーダーが検査する。[回帰試験](../idealis-check/tests/data_types.rs)
- [x] sig の名前付きの個体（`entity Handler { H1, H2 }`）は sig の先頭の個体で、個体の名前はその名前。TLA+ では `{"H1"}`、Alloy では `one sig e_H1, e_H2 extends s_Handler` に写す。SAT の対称性の削減は名前付きの個体を入れ替えない。生成コード（Schema・TypeScript・Rust・Go・MoonBit）は名前付きの個体を持つ sig の個体を名前の表で符号化し、名前のない個体は使われていない `{sig}{n}` にする（#276）。[回帰試験](../idealis-check/tests/named_members.rs)
- [x] `enum Name = A | B`: 名前の付いた、ちょうど1つずつのatom。scopeを書かず、sigと同じく量化と関係の型に使う（0093）。
- [x] `fact`（varを参照しない設定の制約）、`init`、引数付きの`action`。actionは連言で、`v' = 式`の代入は1つのvarに1回まで、右辺と条件にprimeを書けない。代入しないvarと`rel`は変わらない（0091）。
- [x] TLA+ 変換では、`fact` の静的関係と `init` の状態変数について、無条件の等式や空集合条件から初期値を直接束縛する。値の領域・多重度と元の条件も検査する。論理和の制約では従来の列挙を使う。
- [x] ほかの関係から計算する初期値 `r = e` は、TLA+ の `Init` で、読まれる関係とその条件の後に `r = e` として束縛し、値域の部分集合を列挙しない（#389）。[回帰試験](tests/values.rs)
- [x] 整数や値を持つモデルの操作は、TLA+ で、値があることを示すガード（`some e`・`one e`・`k in S`・`is(e, C)`、引数の定義域）を更新より先に書く。ガードが偽の状態で、更新の `sum` などが空の値を読んで評価エラーになることはない（#392）。[回帰試験](../idealis-check/tests/key_presence.rs)
- [x] `behavior 名前(引数) { guard { 条件 } update { v = 式 } }`。各ブロックは省略でき、両方を書く場合はguardが先。従来のactionと同じ型検査と同時更新を使う。[構文の照合テスト](tests/behavior.rs)。
- [x] `init`、`guard`、`invariant` などの条件ブロックでは、条件をカンマで区切れる。括弧で始まる次の条件を、直前の名前への呼び出しと区別する。[構文の照合テスト](tests/behavior.rs)。
- [x] `update` 内で `if { 条件 } then { 更新群 } else { 更新群 }` を使える。選ばれた枝にない代入は遷移前の値を保持する。入れ子と `else` の省略、`else if` の連鎖（#313）に対応する。[構文の照合テスト](tests/behavior.rs)。`else if` の連鎖は同じ試験で入れ子と同じ判定・TLA+・Alloy になり、[構文の試験](../idealis-syntax/tests/else_if.rs) で入れ子と同じ検査済みモデルになる。
- [x] 条件付き更新群と、代入の右辺で直接連なる条件式のソース位置・入れ子を保持する。参照探索は型付きモデルの更新と同じ条件で各枝への経路を取得する。[CLI の回帰試験](../idealis-check/tests/branches.rs)
- [x] 診断で追える分岐の腕には `expect unreachable "理由"` を置ける。理由は位置情報として保持し、評価する式には含めない。[構文の回帰試験](tests/behavior.rs) · [到達性の回帰試験](../idealis-check/tests/coverage.rs)
- [x] `update` の先頭の `let name = 式` は更新前の式を束縛し、後続の束縛と複数の代入から参照できる。型検査で式を展開する。[編集の再送](../../examples/model-patterns/offline-merge/retry.ideal)
- [x] `guard` の先頭の `let name = 式` は手の前の状態の式を束縛し、後続の束縛、ガードの残り、すべての `when` の条件とその `includes` の実引数、`update` から参照できる。`update` の `let` と同じく型検査で式を展開し、検査済みモデルと IR は手で置き換えたモデルと同じになる（#282）。[回帰試験](../idealis-check/tests/guard_let.rs) · [トレースの例](../../fixtures/guard-let/trace.ideal)
- [x] モデル直下の `derive 名 = 式` は、先に宣言した導出式とモデルの設定・状態を参照できる。型検査中に展開し、独立した構成候補や状態変数を作らない。遷移の `before` と `after` では参照箇所の位相で評価する。[スナップショットの復旧](../../examples/model-patterns/subscriptions/partition-repair.ideal) · [型検査の試験](tests/behavior.rs)
- [x] `derive` と `let` の展開では、選択式と量化式の束縛を参照先の名前と区別する。[IR の回帰試験](../idealis-check/tests/ir.rs)
- [x] 参照評価器は設定と状態のスナップショットから名前を指定して導出値を評価できる。[認証付き履歴](../../examples/model-patterns/auth-history/history.ideal) · [idealis-check の回帰試験](../idealis-check/tests/validation.rs)
- [x] 値の条件式 `if { 条件 } then 式 else 式`。両枝の型を検査し、条件と選ばれた枝を同じ状態で評価する。参照評価器と TLA+ で式として扱う。有限 atom の式は、等式や到達集合の中の条件式も Alloy に変換する。空関係の項数と要素数の既存の上限を保つ。[検査器間の照合](tests/engines.rs)。
- [x] `bool { 条件 }` は条件ブロックを Bool 値として使う。同じ条件に `then true else false` を指定した式と生成 IR が一致する。[IR の回帰試験](../idealis-check/tests/ir.rs)
- [x] 式: join（単項と二項、二項同士）、`->`、`+`・`-`・`&`、`none`、単項と二項の`#`と絶対値7以下のリテラル。論理式: `in`・`not in`・`=`・`!=`・多重度・`no`・`not`・`and`・`or`・`implies`・`all`・`some`（0091）。
- [x] `P iff Q` は二方向の含意の論理積に展開する。`implies` より弱く結合し、連鎖には括弧が要る。[配信競合](../../examples/model-patterns/subscriptions/delivery-race.ideal)
- [x] 二項関係の `#` は異なる順序対の個数を数える。宣言された整数の保存範囲は従来どおり検査する。Alloy 変換は個数の上界に応じて整数幅を選び、上限15を超えうる場合を対応外とする。[照合テスト](tests/engines.rs)
- [x] `reachableFrom(roots, edges)` は、両端の atom sort が同じか一方が他方に含まれる関係で、根を含む到達集合を求める。結果の型は根と辺の終点の両方を含む。参照評価器・TLA+・Alloy に変換する。[式を使ったグラフの例](../../examples/model-patterns/worker-transfer/reachability-expression.ideal)。
- [x] `closure(edges)` は、両端の atom sort が同じか一方が他方に含まれる関係で、1辺以上の経路がある順序対を返す。辺の始点・終点の sort を保持する。空の辺では空関係を返し、自分自身への順序対は循環がある場合に含む。参照評価器・TLA+・Alloy で照合した。[検査器の照合](tests/engines.rs)
- [x] TLA+ への変換では、`closure` と `reachableFrom` の不動点の各段が前の段の値を 1 回だけ読む。rtlc は引数も capture もない LET の値を覚えないので、前の段を要素ごとに読むと work が段の数の指数で増える（#287）。段の数は、関係の始点・終点の sort と式に現れる値の数で決め、model 全体の数は使わない。範囲の sort は整数の個数を、レコードは値の種類の数を数える（#470）。整数やレコードの関係で、束縛変数などのため数えきれない式は、最後の段が不動点かどうかを確かめ、まだ先があれば評価エラーにする。`reachableFrom` の段が 32 を超えるときは、rtlc の評価の入れ子の上限 256 に届かないよう `closure` の倍々の段から根の行き先を取る。[段を倍にしても work は 3 倍以内](tests/closure_cost.rs)、[大きい enum・範囲の sort・レコードの関係も explicit で答える](../idealis-check/tests/closure_lowering.rs)
- [x] `keys(relation)` は二項関係に現れる左側の値を重複なく求める。参照評価器と TLA+ でレコードへの関係を扱い、有限 atom の関係は Alloy にも写す。[検査器の照合](tests/engines.rs)。
- [x] 二項関係の `left ++ right` は、右辺に現れるキーの行をすべて右辺の値で置き換える。右辺が空なら左辺を保つ。参照評価器・TLA+・Alloy で照合した。[関係の置き換え](../../fixtures/rmodel/relations/override.ideal)。
- [x] `&` の両辺で対応する sort に包含関係があるとき、結果は狭い sort を採る。二項関係では左右の列ごとに判定する。[IR の回帰試験](../idealis-check/tests/ir.rs)
- [x] `invariant`（到達できる全状態）と`reachable`（到達できる状態がある）。関係の型と多重度を検査し、違反は組み込みの `Declarations` で報告する（0091）。
- [x] `scope` は個体数や整数域を指定する。有限値域の指定が不要なモデルでは省略できる。経路長は SAT が決め、従来の `scope steps = N` も任意の指定として読める。数値比較のリテラルを収める Alloy の整数幅と SAT の上限は lowering で判断する。[回帰試験](../idealis-check/tests/portable_syntax.rs)
- [x] Alloyへの写し方（ralloyのSATで有界、stepsのlasso）とTLA+への写し方（rtlcで完全、`rel`はInitで列挙）。

- [x] 参照評価器（`reference::evaluate`）: scopeの中を全列挙して、意味論の正本として判定を返す。空・成り立つ・破れる・到達できる・到達できない・未確定を区別し、破れる・到達できるには最短の深さを付ける（0097）。
- [x] 停止状態の探索では、ガードの有効性と、合法な状態変化の有無を選んで検査できる。状態変化を調べるモードでも、スコープ外や宣言違反があれば診断を残す。[バリアの回帰試験](../idealis-check/tests/deadlock.rs)
- [x] `deadlock 名前 unless { 条件 }` の性質。TLA+ 変換は `valid => (unless \/ \E 引数 : ガード \/ …)` の不変条件にする（`Next` の足踏みの手があるので TLC の停止検査は使わない）。Alloy 変換はこの性質の命令を出さない（#272）。[回帰試験](../idealis-check/tests/deadlock.rs)
- [x] `always reachable 名前 { 条件 }` の性質。TLA+ の時相式は実行1本ごとの式で書けないので、`to_tla` はこの性質を断る。`to_tla_goal` は条件を状態の式として書いた TLA+ を返し、explicit が到達グラフの上で判定する。引数の値1つごとに、値を入れた条件を `INVARIANT` の `Goal_番号`、`unless` があれば続く `LeftOut_番号` に書き（#442、#443）、値の表を `GoalTla::asked` に返す。値が 4,096 を超える性質は断る。Alloy 変換はこの性質の命令を出さない（#441）。[回帰試験](../idealis-check/tests/always_reachable.rs)
- [x] 参照評価器と操作の再生は、初期の候補列挙上限を超える関係でも、`fact` または `init` が閉じた式で値を固定していれば値を直接束縛する。値の領域・多重度と元の条件を検査する。操作の再生では上限に達する前でも固定値を優先する。[原本の切り替え](../../examples/model-patterns/lease/resync-source.ideal)・[回帰試験](../idealis-check/tests/witness.rs)。

- [x] sortの静的な型検査（集合と二項関係のsort、join・比較・代入のsortの一致）。多重度を破る遷移は組み込みのcheck `Declarations`で違反として報告し、違反した状態からは遷移しない（0099）。

- [x] 和のsort `type Party = Person + Org`: sig・enumをまとめた、自分のatomを持たないsort。和・比較・joinは部分型の関係で型を付け、Alloyでは`abstract sig`と`extends`、TLA+では子の集合の和に写す。1つのsigが属する和は1つまで、和の入れ子はない（0100）。

- [x] 値（0103）: `Int`（scopeの`Int = lo..hi`、範囲の外は組み込みのcheck `Scope`）、`Bool`、`record`（構造で等しい値、literal `R { f: e }`、field `x.f`。左辺の型でフィールドを解決する。別のレコード型や操作引数でも同じ名前を使える）。構造値や数値を持つ二項関係は`one`・`lone`、算術`+ - *`と整数の比較は値が1つに決まる式だけ。`some` による決定は後続の連言と含意の結論に適用し、更新前後は独立に確認する。TLA+へ写す。Alloyへは整数を写し（#322）、recordは写さない（`alloy_supports`）。

- [x] `some e` の成立を確認した後、`lone` の単項変数、単一キーの `lone` 行、列の `at` で読んだ値を単一値として使える。根拠は後続のガードと更新、または条件式の成立側で有効。[回帰試験](tests/behavior.rs) · [再同期モデル](../../examples/model-patterns/lease/resync-order.ideal)。
- [x] `one e` の成立を確認した後、導出した関係から読んだ値も一値として添字や算術に使える。[回帰試験](tests/values.rs) · [名前付きセーブポイント](../../examples/model-patterns/sqlite-transactions/savepoint-named.ideal)
- [x] ソースの数値比較で型や個数が不正なオペランドの位置を報告する。高々一値の場合は先に `some` で存在を確認するよう案内する。[CLI の回帰試験](../idealis-check/tests/numeric_diagnostics.rs)

- [x] `scope Int = lo..hi` は最大 65,536 個（`--limit integers` で変えられる）の整数を指定できる（0165）。rprob の宇宙（64 原子）を超える範囲は、rprob が整数を番号で持って答える（#450）。整数の集合など atom が要る宣言は `unsupported` を返し、参照評価器と explicit が答える。[回帰試験](../idealis-check/tests/int_scope.rs)
- [x] `Nat` は `Int` の部分型で、`scope Int = lo..hi` の0以上の値を使う。引き算の値は整数で、負の値を Nat の変数や record フィールドに保存しようとすると `Scope` の違反になる。
- [x] 論理式の `all` と `some` は有限 `Int` と `Nat` を束縛できる。参照評価器と TLA+ で `scope Int` の値域を使う。Alloy では `scope Int` の範囲の整数の集合を束縛する（#322）。[IR の回帰試験](../idealis-check/tests/ir.rs)
- [x] `sum(x: S | e)` は、atom の sort か atom の集合の式 `S` の各要素について整数 `e` を足す。同じ値でも束縛ごとに数え、空の `S` は0。TLA+ では sort の atom ごとに `S` への所属を調べて展開する。Alloy への変換は対象外（`sum(x: S | e) has no Alloy lowering`）。[回帰試験](../idealis-check/tests/sum.rs)
- [x] `scope Int` の整数を Alloy の `Int` に写す（#322）。`Int`・`Nat` の関係・引数・量化は Alloy の `Int` に写し、引数と量化は範囲 `{i: Int | i >= lo and i <= hi}`（`Nat` は 0 から）に限る。算術と整数の比較は `plus`・`minus`・`mul` と比較のまま書き、集合の文脈では `{i: Int | i = e}` で包む。範囲 `lo..hi` は `{i: Int | i >= lo and i <= hi}` に写す。整数の幅は、範囲・リテラル・各算術の結果と範囲の端の上下界（個数は容量、ほかは `integer_bounds`）がすべて収まる 4 bit か 5 bit。範囲の内側の状態からの 1 手では桁あふれしない。5 bit に収まらないモデルと、整数への関係の組が、写した Alloy の整数の幅で数えて ralloy の上限 64 を超えるモデル、引数の集合が範囲の外の整数を含みうるモデル（#321）は対応外。TLA+ の `InScope` と同じく、変数の整数が範囲の外に出た状態で trace を止め（`valid` は宣言と `InScope` の両方）、性質は `valid` の状態だけで判定する。初期状態は範囲の内側に限る。`Scope` の命令を足し、`Declarations` は `InScope implies 宣言` にする。範囲の sort、`max`・`min`、record・列・payload は従来どおり対応外。[回帰試験](../idealis-check/tests/sat_integers.rs)
- [x] `map(k: K | e)` は、`K` の各キー `k` と `e` の各値 `v` の行 `k -> v` からなる二項関係。`e` が空のキーと `K` の外のキーには行がない。TLA+ では `UNION {{<<k, y>> : y \in e} : k \in K}` に変換する。Alloy への変換は対象外（`map(k: K | e) has no Alloy lowering`）（#318）。[回帰試験](../idealis-check/tests/map.rs)
- [x] `fold(x: S, acc = init | e)` は、TLA+ では1段ごとの `LET` の定義に変換する。前の段の値を1回だけ束縛するので、本体が累積値を何度読んでも評価は段数に比例する。見積もった段数より長い範囲（端が別の `fold` の累積値を読む場合など）は、途中で止めた値を返さず評価エラーにする。Alloy への変換は対象外（`fold(x: S, acc = init | e) has no Alloy lowering`）（#386）。関係と集合を持ち回るときは、1段ごとに組の集合を1つの値として束縛する（#440）。[値1つの回帰試験](../idealis-check/tests/fold.rs)と[関係と集合の回帰試験](../idealis-check/tests/fold_relations.rs)
- [x] 集合の式で束縛した量化と `select` は、TLA+ では `\A v \in 式 : …`・`{v \in 式 : …}`、Alloy では `all v: 式 | …` に写す。値や整数の集合の `sum` は、項の値ごとの要素数を掛けて足す再帰の補助演算子 `idealis_sum` に写す。明示検査器は record の `CHOOSE` の順序を持たないため、補助演算子は整数の対だけから選ぶ（#242）。[回帰試験](../idealis-check/tests/set_literals.rs)
- [x] 範囲 `lo..hi` は TLA+ の `UNION {{x..y : y \in hi} : x \in lo}`、`max(S)`・`min(S)` は `S` の要素のうち他のどの要素にも越えられないものの集合に写す。`e in lo..hi`・`e not in lo..hi` は範囲を作らず、`e` の各要素を両端と比べる式に写す（[TLA+ の形](tests/range_membership.rs)）。`select(x: Nat | …)` の `Nat` は量化と同じく `scope Int` の非負部分に写す。SAT（Alloy）は範囲を整数の集合に写し（#322）、`max`・`min` を `max and min have no Alloy lowering` で対応外と答える。`scope Int` のないモデルで数の `max`・`min` を書いた場合も同じ（#267）。[回帰試験](../idealis-check/tests/int_ranges.rs)
- [x] `choose` は TLA+ で、atom なら宣言順の列で最小の位置、整数なら最小の数だけが満たす述語の `CHOOSE` に写す。TLC の選ぶ要素に依存せず、空集合では rtlc が評価エラーで止まる。`choose` を含む操作はガードを先に書く。Alloy では sort ごとの狭義の全順序 `World.o_T`（名前付きの個体が先頭）で `S - S.o_T` に写し、空でないと分からない集合、和の sort、整数は対応外（#320）。[回帰試験](../idealis-check/tests/choose.rs)
- [x] `deadlock … unless` の条件は TLA+ でガードの選言の後ろに置き、どの操作も有効でない状態でだけ評価する。`choose` を含む操作の引数は宣言順の列でたどり、評価エラーの前に生成する状態を参照評価器とそろえる（#320）。[回帰試験](../idealis-check/tests/choose.rs)
- [x] 行の置き換え `r[k] = e` は型検査で `withoutKeys(r, k) + k -> e` になってから届く（#318）。関係は対の集合なので、TLA+ では `EXCEPT` ではなく `withoutKeys` の集合の内包と `\cup` に、Alloy では `r - (k -> univ)` と和に写す。[回帰試験](../idealis-check/tests/row_assignment.rs)
- [x] 範囲の sort `entity Month = lo..hi` は TLA+ の `s_Month == lo..hi` に写し、関係は sig と同じく `T_r` で定義域に照らすので、範囲の外の整数の保存は `Declarations` の違反になる。整数の値を終点に持つ関係の始点が範囲の sort なら、キーは `T_r` で、値だけを `InScope` で検査する。範囲の sort のフィールドを持つ値は、`InScope` をそのフィールドを除く述語 `w_T` に写す（#385）。端は構成ごとに `Model::range_bounds` で求める。SAT（Alloy）は `range sorts have no Alloy lowering` で対応外（#271、#322）。[回帰試験](../idealis-check/tests/range_sorts.rs)
- [x] `select(atom: Sort | predicate)` は有限 atom の条件に合う集合を返す。参照評価器と TLA+ 変換で遷移前の選択を照合した。Alloy へは集合の内包 `{v: 範囲 | 述語}` に写し、整数の sort は量化と同じく scope の範囲にする（0184）。[一括削除](../../examples/model-patterns/offline-merge/batch-retention.ideal) · [回帰試験](../idealis-check/tests/ir.rs) · [SAT](../idealis-check/tests/sat_select.rs)
- [x] `withoutKeys(relation, keys)` は二項関係から左側のキーで行を取り除く。同じ値を持つ別のキーは残る。関係に存在しないキーには削除対象がない。[回帰試験](../idealis-check/tests/ir.rs)
- [x] 単項の `set Int`・`set Nat`・`some Int`・`some Nat` は、有限スコープ内の整数を複数保持できる。`union`・`difference` は集合演算を明示し、`1 in pending` のようにリテラルで所属を調べられる。[再訪モデル](../../examples/model-patterns/browser/navigation-activation.ideal) · [IR の回帰試験](../idealis-check/tests/ir.rs)

- [x] 名前付きの有限列と値付き variant。列は最大長1〜32（`--limit sequence` で256まで）。`tail(列)` は先頭を除き、空列には空列を返す。`take(列, 件数)` は先頭から指定件数を取り、件数を0から列の長さまでに収める。`removeAt(列, 添字)` は0始まりの指定位置を取り除き、範囲外では列を保つ。`removeAll(列, 除外集合)` は指定した値の出現をすべて取り除き、残りの順序と重複を保つ。`elements(列)` は列に出現する値を集合で返す。参照評価器と TLA+ で検査する。型検査では有限の値域の大きさを計算する。参照評価器は固定した初期値と更新を構造で検査し、候補列挙が要るときだけ値域を展開する。参照探索の単項 `one`・`lone` の自由な初期値は、候補を一件ずつ生成して状態予算に計上する。参照探索の操作引数も一件ずつ生成して予算に計上する。引数に依存しない先頭のガードで拒否した操作は、その状態の候補を生成しない。一括の状態生成、引数一覧の出力、TLA+ 変換には個別の上限がある。variant の各ケースは値なしまたは1値で、値型の再帰は拒否する。[有限列の例](../../fixtures/rcheck/structured/ordered-log.ideal) · [決済の例](../../fixtures/rcheck/structured/payment.ideal)。
- [x] TLA+ 変換の実体化上限は、explicit が値域全体を並べる型（引数、量化と `select`、固定していない `rel`、`var`、絞り込んだレコードと、それらが含む値型）に課す。構成や `fact` で固定した `rel` だけが持つ型は上限を超えてもよく、固定した値を構造で検査する演算子 `m_T` で値域を並べずに調べる。[回帰試験](../idealis-check/tests/pinned_values.rs)
- [x] `const`（#319）は固定した `rel` と同じく変換する。TLA+ は固定した値を `Init` で束縛し、Alloy は `fact` に書き、同じ値を固定した `rel` と同じ出力になる。[変換の試験](tests/pinned_constants.rs)
- [x] TLA+ 変換は、一つの操作のガードと更新に 2 回以上現れ、操作の中で束縛した変数を読まない式を、操作の `LET` で一度だけ定義する。`update` の `let` は変換前に式へ置き換わるため、同じ束縛を何度も読む更新は式を繰り返していた。rtlc は `LET` の定義を最初に読んだときに評価して値を保つので、評価の順序は変わらない。[回帰試験](tests/pinned_constants.rs)
- [x] `eventually`、量化できる `leads_to`、操作に対する弱／強公平性を TLA+ に写す。問いごとに公平性を上書きできる。[配信の評価](../../evals/iterations/0116-structured-temporal.md)。

- [x] `weak serve(*)` と `strong serve(*)` は操作の各引数の組に公平性を課す。引数を書かない `weak serve` と `strong serve` は操作全体に適用する。rtlc と TLC で照合した。[ロックの公平性](../../examples/model-patterns/worker-fairness/competitive.ideal)。
- [x] `eventually always` を TLA+ の `<>[]P` に、`weak (a | b)` と `strong (a | b)` を `WF_vars(A \/ B)`・`SF_vars(A \/ B)` に写す。グループの中の `(*)` は構文エラー。生成した TLA+ と手書きの同等の仕様を TLC 1.8.0 で照合した。[回帰試験](../idealis-check/tests/persistence_and_groups.rs) · [判断と TLC の判定](grammar-decisions.md)
- [x] `unless 名前 { 前件 } { 続く条件 } { 終わりの条件 }` を `[] (前件 => (続く条件 W 終わりの条件))`、`until` を `[] (前件 => (続く条件 U 終わりの条件))` として TLA+ に写す（#323）。その問いの TLA+ にだけ監視の変数を足し、各操作と足踏みの手が手の前の状態から更新する。`unless` は不変条件、`until` はその安全性と `leads_to` の形の連言。公平性の添字はモデルの変数だけ、`[][Next]_` の添字は監視を含む。`deadlock … unless { … }` の `unless` は従来どおり。[判断の記録](grammar-decisions.md#条件が続く間を書く-unless-と-until323) · [回帰試験](../idealis-check/tests/until.rs)
- [x] `unless` と `until` を Alloy に写す（#323）。`always { 前件 implies ((valid implies 続く条件) until 終わりの条件) }` を引数ごとの `all` で囲み、`unless` には `or always (valid implies 続く条件)` を足す。公平性は書けないので、`until` は公平性が空のときだけ命令を出し、`alloy_temporal_supports` が理由を返す。[判断の記録](grammar-decisions.md#条件が続く間を書く-unless-と-until323) · [回帰試験](../idealis-check/tests/until.rs)
- [x] 参照評価器は再生した循環経路の閉路・進行性・公平性を調べる。外部の `eventually` と `leads_to` の反例を検査し、予算切れを区別する。[外部検査器の回帰試験](../idealis-check/tests/external_checker.rs)

- [x] `transition` は実行可能な各操作の前後を比較する。式の `before` と `after`、対照のプライムを型検査し、参照評価器と TLA+ で検査する。[出荷の例](../../fixtures/rcheck/structured/shipped-transition.ideal)。
- [x] `transition 名前 on 操作 { ... }` は指定した操作の合法な呼び出しに適用する。操作の引数を前後で同じ値として参照できる。参照評価器、TLA+、rprob、idealis-check の操作前検査で扱う。Alloy の対象範囲では各引数の遷移を steps まで検査する。[再送の例](../../examples/model-patterns/retry/delivery.ideal)。
- [x] `transition 名前 on 操作` が選択肢を持つ操作を指すとき（#275）、検査済みモデルの `transition` は選択肢の操作の一覧を持つ。TLA+ はその和 `a_t_a(p) \/ a_t_b(p)`、Alloy は呼び出しの `or` を前提にする。[回帰試験](../idealis-check/tests/includes.rs)
- [x] `transition` の先頭で `let` に式を束縛できる。明示した前後状態は型検査時の展開で保持する。束縛名は位相指定の外から参照し、`ticket.after(claimed)` のように前後の値を結合できる。[リングのスロット再利用](../../examples/model-patterns/worker-deque/ring-reuse.ideal)。
- [x] `transition` 内の `unchanged(式)` を前後の等値比較へ展開する。引数は位相指定を含まない状態式。[構文の照合テスト](tests/behavior.rs)。

- [x] Rust の生成器は予約語の識別子をエスケープし、JSON の名前をモデルと一致させる。[回帰試験](../idealis-check/tests/portable_syntax.rs)
- [x] 実装のためのbindings（`bindings`、0102）: JSONの形（atomは名前、Boolはboolean、recordはobject、二項関係は定義域のatomを鍵にしたobject）、JSON Schema（draft 2020-12）、Rustのtraitと型、TypeScriptの型とJSON Linesのdriver、Goのinterfaceと厳密なdecoder・`Serve`（0104、出力はgofmtの書式）、MoonBitのtraitと厳密なdecoder・`Server::handle`（0105、targetに依存しない）。参照評価器を1歩ずつ進める`reference::Machine`。 コマンド JSON では `kind` 引数を `$kind` に写し、操作タグの `kind` と区別する。[契約](src/bindings.rs)。
- [x] 結果のある操作の bindings（#395）: Schema に操作名ごとの `Results` を足し、メソッドは Rust と MoonBit で `Option`、Go で値と受理の2つ、TypeScript の `apply` で `boolean | Returned` を返す。結果のないモデルの生成物は変わらない。4言語の実装を同じモデルと照合し、返す値だけの誤りを検出する。[モデル](../../fixtures/results/shop.ideal)
- [x] 構成のあるモデルの Rust の束縛（`bindings::rust_configs`）は、構成ごとに型を生成して比べ、既定の構成と同じ型の構成を `CONFIGS` に挙げて `conformance_in` を出す。sig の大きさや名前付きの個体が違う構成は挙げない。既定の構成がなければ、すべての構成の型が同じときだけ生成する（#315）。`CONFIGS` を出す束縛では、`CONFIGS`・`conformance_in` という名前の sig の型は `__idealis_` を付けた名前にし、個体と JSON の名前は変えない。`rust`・`rust_api` の束縛では sort の名前のまま。[回帰試験](../idealis-check/tests/generated_configs.rs)
- [x] Rust の束縛は、生成する module が定義・import・参照する名前と衝突する sort の型を `__idealis_` を付けた名前にする（#342）。名前は一度すべての sort を改名して生成した module の字句から読むので、出す項目（`MODEL`・`Driver`・`CONFIGS`、列や和の `Vec`、各 codec の局所変数）に従う。sig の型は値でもある tuple struct なので、局所変数・関数・定数を含む名前と衝突する。ほかの sort の型は型の名前空間の名前（生成する型・trait、import、crate、prelude の型、基本型）とだけ衝突する。メソッド・フィールド・列挙子・マクロ・path の途中・項目の総称引数（`I`）は module の名前に数えない。`Result` という名前の sort は改名せず、束縛が `std::result::Result` と書く。ただしモデルの名前も `Result` のときは、module が trait `Result` を定義するので改名する。衝突しない sort、個体、JSON の名前は変えない。[名前の試験](tests/rust_names.rs) · [生成した束縛の試験](../idealis-check/tests/generated_names.rs)
- [x] JSON Schema の `$defs` は、構成・状態・コマンドの定義を `Config`・`State`・`Command` の鍵に置き、その名前の sort の定義を `__idealis_` を付けた鍵に置く（#345）。`__idealis_` で始まる名前の sort にも付けるので、二つの sort が同じ鍵になることはない。sort への `$ref` はその鍵を指す。ほかの sort の鍵と、すべての値の名前は変えない。[回帰試験](../idealis-check/tests/schema_names.rs) · [ajv との照合](../../tests/idealis-check/schema.test.ts)
- [x] 構成が内部の名前に置き換えた引数（#227）は、Schema・Rust・TypeScript・Go・MoonBit の束縛で書いた名前のフィールドと引数になる。生成した Rust の `conformance` は結合したソースを読んだモデルに書いた名前を戻し、同じ鍵のコマンドで照合する（正しい実装は一致し、誤った実装は `{"kind":"a_bump","r":"R1"}` で不一致になる）。[構成の試験](../idealis-check/tests/composition.rs) · [生成した束縛](../idealis-check/tests/generated/counters.rs)

- [x] `validate`（0108）: parserを通らない構文木（核のIRのJSONなど）を、parserと同じ型検査と大きさの上限で検査する。Boolは名前が現れたときに足す。

## 照合

- [x] corpusの5モデル・20 checkで、ralloyのSAT・rtlc・Alloy 6.2.0・TLC 1.8.0の判定が、結果の前に書いた期待とすべて一致する。明示状態の深さはstepsの内側（0091）。

[評価0091](../../evals/iterations/0091-rmodel-language.md)を参照。

## 非対応・対象外

- [x] 引数の集合（#321）を TLA+ では `\E p_d \in (集合)` で量化する（`a(*)` の公平性は型全体）。`scope Int` の外に出うる集合は explicit の対応外。Rust・TypeScript・Go・MoonBit のバインディングは操作のコメントに範囲を書く。[検査器の比較](../idealis-check/tests/set_domain.rs)

- [ ] Rust の束縛で、関係・操作・引数・モデルの名前が生成する項目と衝突すること、TypeScript・Go・MoonBit の束縛で sort の名前が衝突すること（#342 は Rust の sort の名前だけを扱う）。
- [ ] 3項以上の関係、任意の時相論理式、三状態以上を直接参照する性質、module、sig の階層。
- [ ] Pklの仕様との結びつけ（0092）、Quint IRからの写し方。
- [ ] SATの有界な結果（stepsの外）を完全な検査として扱うこと。

## 制約と根拠

- [x] 未知の名前、fact での var の参照、transition の外にある式の prime、二重の代入、arityの違い、名前の隠蔽はエラーにする。
- [x] 2つの写し方は構文木だけを共有し、互いの出力を使わない。
- [x] 列挙範囲と演算の表現範囲を分ける。参照評価器は符号付き64ビットで表現できる算術を正確に評価する。TLA+ lowering は TLC に移植できる範囲 `-2147483647..=2147483647` を使う。型検査された式の範囲を各上限と比較し、超えうるモデルや lowering を拒否する。[0115 の結果](../../evals/iterations/0115-nat-validation.md)

[構文と型](../idealis-syntax/src/syntax.rs)、[写し方](src/emit.rs)、[照合テスト](tests/engines.rs)を参照。
