# 0140 呼び出しの引数と遅延関数の body を複製せず、frame の確保を減らす

[#163](https://github.com/mizchi/idealis/issues/163)を、[plan](../plans/0140-call-arguments.md)に従って 50c703bae（origin/main）の上で変えた。値・状態・生成・work・エラーの文言は変えていない。IR・wire・`contracts.ts`・両 frontend・v1 も変えていない。

## 変えたもの

- `Argument` と遅延関数（`LazyFunction`）は、式を複製した `Arc<Expression>` ではなく、検査の間借りている IR への参照 `&'p Expression` を持つ。`'p` は `Arena<'p>` の型引数（定義の表を借りている寿命）と同じにした。評価の文脈は `EvalContext<'a, 'p>`、frame は `CallFrame<'p>` になり、評価の関数は `&'p` の式と `&mut Arena<'p>` を取る。`unsafe` は使っていない。
- `FrameBindings` は、引数ごとに持っていた呼び出し側の `locals`・`old`・親の frame を frame に 1 つずつ持ち、引数と capture を 1 つの `Vec` に置く。転送の評価と元の引数の解決は、引数を持つ frame からそれらを読む。frame の確保は、locals が空でなければ 3 回（`Rc`・`Vec`・`locals`）、空なら 2 回。
- 変えたのは `crates/rtlc/src` の `safety_expressions.rs`・`safety_lazy.rs`・`safety.rs`・`safety_parallel.rs`・`safety_symmetry.rs`・`temporal.rs`・`temporal/fairness.rs`（寿命の型引数）と、unit test 2 か所の並べ替え（plan の追記）。

## 証拠

- Red（[0140-red](../runs/0140-red/README.md)）: 確保の回数のテスト 5 件が、意図した理由（確保の回数の表明）で失敗した。work の表明は基準で通った。
- Green（[0140-green](../runs/0140-green/README.md)）: 5 件が通った。1 回あたりの確保は、引数 3 の呼び出しが 8 から 3、引数が `Add` 8 段なら 56 から 3、引数 1・capture 2 が 9 から 3、locals が空の frame が 5 から 2、遅延関数が 8 から 7（body が `Add` 8 段なら 24 から 7）。plan の予測と同じ。
- 時間（[0140-time](../runs/0140-time/README.md)）: issue の `call_args` の user CPU は中央値で 12.65 秒から 7.56 秒（0.60）。TLC は 4.23 秒で、TLC との比は 2.99 倍から 1.79 倍になった。状態 22,801・生成 45,301 は before・after・TLC の 9 回で同じ、work は before と after で同じ。
- Criterion（[0140-kernel](../runs/0140-kernel/README.md)）: 42 関数、before / after / after / before、3 回。再現する後退（3 回のうち 2 回で 10% 超）はなかった。足したセル `v2-call-args` は 0.496〜0.557。既存の v2 のセルのうち、frame を状態ごとに作る `v2-let-forward`（0.607〜0.651）や `v2-hit`（0.706〜0.810）も速くなった。
- 検査（[0140-checks](../runs/0140-checks/README.md)）: すべて通った。

## 既存のテストへの影響

- `crates/rtlc/tests/let_value_allocations.rs` の `calls_without_captures_allocate_as_before` の定数を 508 から 506 にした（plan の追記）。減る方向の変化で、テストの表明は変えていない。
- unit test 2 か所（`leaf_evaluation_preserves_context_errors_and_lazy_branches` と `safety_set_operator_tests.rs` の `evaluate`）は、評価する式を `Arena` より先に作るように並べ替えた。`Arena<'p>` より短く生きる式を、同じ `Arena` で評価できなくなったため。表明は同じ。

## #161 との関係

open の #161 は、閉じた引数なしの定義の遅延関数の head（`domains` と `body: Arc<Expression>`）を `Arena` に覚える。この変更の後は、body が `&'p Expression` になるので、#161 の `FunctionHead` の body を `&'p Expression` にし、`Arena<'p>` の表に置けば重なる（覚える body は定義の本体の部分木なので、`'p` の間生きる）。後から merge する側が合わせる。

## 残り

- 遅延関数の `Snapshot` は、作るたびに `current`・`next`・`locals` を `Vec` に複製する。この iteration の対象外。

## レビューの追記

PR #174 のレビューの指摘（`time-0140.py`）: TLC の子 process は一時 directory で動くので、相対 path の `jar`（と path で与えた `java`）は解決できず、測定が止まる。指摘のとおりだったので、`jar` を絶対 path にし、`java` は path のときだけ絶対 path にした（command 名は PATH の探索のまま）。[0140-time](../runs/0140-time/README.md) の測定は、直す前の script に絶対 path を渡して流したもので、結果は変わらない。
