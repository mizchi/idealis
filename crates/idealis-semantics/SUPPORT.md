# idealis-semantics の対応範囲

- [x] 有限の設定・初期状態・有効な操作を探索し、状態と遷移の性質を判定する。空、予算切れ、スコープ逸脱、宣言違反を区別する。[参照評価器](src/reference.rs) · [単独利用の試験](tests/replay.rs)
- [x] `analyze_actions_within` は初期状態から `steps` 回までの遷移の経路だけを探す。上限の外の状態は展開せず、判定は上限の内側についてだけ述べる（#246、#284）。[遷移の数の試験](../idealis-check/tests/sat_steps.rs) · [回帰試験](../idealis-check/tests/depth_bound.rs)
- [x] `deadlock` の性質は、状態の操作をすべて調べた後、どの操作もある引数でガードが成り立たず `unless` が偽なら違反にする。範囲外・宣言違反・同じ状態を返す操作も有効に数える。`steps` の上限の探索では最後の段の操作を調べないので、違反がなければ `unknown`。`deadlock_witness_with_mode` は `--unless` の式を `unless` とする性質を足して同じ探索で答える。`Runtime::violated_deadlock` は外部の反例の最後の状態を確かめる（#272）。[回帰試験](../idealis-check/tests/deadlock.rs)
- [x] 二項関係に対する `all x: S | x.r = e`（`e` は閉じた式）を `r = S -> e` と同じ初期値の固定として扱い、候補を列挙しない。1 回の評価で調べる条件が 2^24 を超える量化のモデルは、探索せずに対応外と答える（0165）。[初期値](src/initial.rs) · [回帰試験](../idealis-check/tests/int_scope.rs)
- [x] `config` の固定（`rel = 値`、メンバーごとの固定を集めた `rel = M1 -> v1 + …`）を初期値の固定として束縛し、候補を列挙しない（0166）。[構成の試験](tests/configs.rs)
- [x] 固定済みの関係を参照する固定（`init { target = base }` で `base` を固定済み）は、参照を値で置き換えた閉じた式として固定し、候補を列挙しない（#244）。[初期値](src/initial.rs) · [回帰試験](../idealis-model/tests/pinned_constants.rs)
- [x] `sum(x: S | e)` を評価する。束縛ごとに `e` を足し、空の `S` は0。1 回の評価で調べる条件の見積もりは、量化と同じく `e` の条件数に sort の atom 数を掛ける（0166）。[回帰試験](../idealis-check/tests/sum.rs)
- [x] 集合の式で束縛した `all`・`some`・`select`・`sum` は、その式の要素だけを束縛して評価する。値（record・variant）や整数の集合も扱う（#242）。[回帰試験](../idealis-check/tests/set_literals.rs)
- [x] 範囲 `lo..hi` は `scope Int` の外も含めて両端の間の整数を並べ、`max`・`min` は集合の要素から選ぶ（空なら空集合）。リテラルを両端に持つ範囲で束縛した量化は、束縛の数の見積もりに範囲の要素数を使う（#267）。[回帰試験](../idealis-check/tests/int_ranges.rs)
- [x] sig の名前付きの個体（`sig Handler { H1, H2 }`）を、その sig の先頭の個体として評価する（#276）。[回帰試験](../idealis-check/tests/named_members.rs)
- [x] 範囲の sort `sig Month = lo..hi` の atom を `lo` から `hi` までの整数（`scope Int` の外も含む）にし、関係・量化・引数をその列から作る。範囲の sort を始点か終点に持つ `var` に範囲の外の整数を保存する遷移は、`data` の refinement と同じく `Declarations` の違反で、その状態は探索しない（#271）。[回帰試験](../idealis-check/tests/range_sorts.rs)
- [x] `enum` から始まる二項関係の全メンバーを `A.r = e` で固定した `fact` / `init` を、`A -> e` の和の固定として扱う。一部のメンバーだけなら候補を列挙する（0166）。[初期値](src/initial.rs) · [回帰試験](../idealis-check/tests/model_gaps.rs)
- [x] 反例の操作列を復元し、コマンドと状態を再生する。ソースの分岐情報を使った到達性検査と観測履歴の比較も扱う。[コマンドの再生](src/reference/input.rs) · [観測履歴](src/reference/history.rs)
- [x] 手書きの状態・遷移に、モデルの遷移を通さず invariant と transition の式だけを当てる。式が読む関係の欠落、型・scope・多重度の違反、遷移の操作と引数の不一致を invalid にし、読む関係を与えていない他の性質は判定しない（0145）。[例の評価](src/reference/examples.rs) · [試験](tests/examples.rs)
- [x] 複数の操作を持つ `transition`（選択肢を持つ操作への `on`、#275）は、そのどれかの手だけを判定する。手書きの遷移の操作が一覧にない場合は invalid。[回帰試験](../idealis-check/tests/includes.rs)

- [ ] SAT や TLA+ への変換、検査器の選択。[検査と照合](../idealis-check/SUPPORT.md)
