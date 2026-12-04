# 0140: 呼び出しの引数と遅延関数の body を複製せず、frame の確保を減らす

[#163](https://github.com/mizchi/idealis/issues/163)の計画。基準は 50c703bae（origin/main、#162・#166・#167 の後）。

v2 の評価器は、呼び出しのたびに引数の式（IR）を深く複製し、`CallFrame` を作るたびに何度も確保する。引数の多い呼び出しを状態ごとに繰り返すモデルでは、malloc / free と IR の破棄が実行時間の大きな割合を占める。この iteration は、準備済みの IR を借用で共有して複製をやめ、frame の確保を減らす。値・状態・生成・work・エラーの文言は変えない。

open の [#161](https://github.com/mizchi/idealis/pull/161)（plan 0135）の上には重ねず、main から分ける。#161 は `safety_lazy.rs` の `LazyFunction` の body（`Arc<Expression>`）を `FunctionHead` として `Arena` に覚える。この計画は同じ body を借用（`&'p Expression`）にするので、後から merge する側は `FunctionHead` の body を `Arena<'p>` の寿命の借用にすれば重ねられる（`Arena` は定義の表を同じ寿命で借りている）。

## 観測

issue の再現入力 `call_args`（`evals/experiments/call-arguments/call_args.tla`）は、状態ごとに `Pick` を 401 回、record・tuple・集合の引数で呼ぶ。基準の release の `idealis-core`（JSONL の `check-tla`、IR v2、1 worker）で、状態 22,801・生成 45,301・work 159,081,677、user CPU 12.97 秒（1 回、load 6〜8）。TLC は issue の記載で 5 秒、状態・生成は同じ。

基準の確保の回数（`crates/rtlc/tests/call_argument_allocations.rs`、`\A i \in 1..K` の本体で 1 回ずつ、K = 64 と 128 の差を 64 で割った値）。

| 呼び出し                                              |                               1 回あたりの確保 | 内訳                                                                             |
| ----------------------------------------------------- | ---------------------------------------------: | -------------------------------------------------------------------------------- |
| `Pick(i, i, i)`（引数 3、locals `[i]`）               |                                              8 | `Rc<FrameBindings>` 1、引数の `Vec` 1、引数ごとに `Arc` 1 と `locals.to_vec()` 1 |
| 同じ呼び出しで、引数が `i + (i + … i)`（`Add` 8 段）  |                                             56 | 上の 8 に、引数ごとの深い複製 16（`Box` 2 × 8 段）× 3                            |
| 引数 1・capture 2（locals `[i]`）                     |                                              9 | `Rc` 1、引数と capture の `Vec` 2、項目ごとに 2                                  |
| 本体の中の `Pick(y, y, y)`（locals が空、引数は転送） |                                              5 | `Rc` 1、`Vec` 1、`Arc` 3                                                         |
| `[j \in 1..2 \|-> body][1]` の遅延関数                | 8（body が `Bound`）、24（body が `Add` 8 段） | body の深い複製 16                                                               |

## 原因

- `Argument::new`（`safety_expressions.rs` 269〜272 行）は `Arc::new(expression.clone())` で引数の式を毎回深く複製する。`safety_lazy.rs` の `Expression::Function` の腕（220 行）も `Arc::new(body.as_ref().clone())` で body を複製する。
- `CallFrame::new`（398〜421 行）は frame ごとに `Rc<FrameBindings>` と `Vec` を 2 つ確保し、引数ごとに `Arc` と `locals.to_vec()` を確保する。ところが `locals`・`old`・親の frame は、同じ frame の引数と capture のすべてで同じ値（`CallFrame::new` の `context` と `parent`）である。

`Argument` が式を所有するのは、frame が式の借用より長く生きうるからである。frame は遅延関数の `Snapshot` に入って、その関数を作った評価より外へ返る（`select` の `locals` のように、呼び出し側の一時的な借用より長く生きる）。ただし、式はすべて検査の間借りている準備済みの IR（`SafetyProgram` の述語・分岐と、`Arena::definitions` の定義の本体）の部分木で、frame はその検査の中でしか生きない。評価器は式を作らない（`Expression` を作るのは frontend と、テスト・benchmark だけ）。

## 設計

### 寿命 `'p`

`'p` を、評価する IR を借りている寿命とする。`Arena<'p>` は定義の表を `&'p [Definition]` で借りているので、`'p` は `Arena` の型引数と同じにする。

- `Argument<'p>` は式を `&'p Expression` で持つ。複製も `Arc` もない。
- `safety_lazy.rs` の `LazyFunction<'p>` は body を `&'p Expression` で持つ。`FunctionValue<'p>` も寿命を持つ。`FlatFunction`（記録に入る形）は遅延関数を含まないので寿命を持たない。記録（`Memo`、`RowState`）は変わらない。
- `CallFrame<'p>`、`FrameBindings<'p>` と、評価の文脈 `EvalContext<'a, 'p>`（`frame: Option<&'a CallFrame<'p>>`）。`OriginAddress` が `OnceCell` の中に `Rc<FrameBindings<'p>>` を持つので、`CallFrame<'p>` は `'p` について不変になる。そのため文脈の一時的な借用（`locals` など）の寿命 `'a` と `'p` を分ける。
- 評価の関数は `&'p self`（式）、`EvalContext<'_, 'p>`、`&mut Arena<'p>` を取る。定義の本体は `arena.definitions` から `&'p` で読める。

借用の検査が、すべての式が `'p` の間生きることを保証する。`unsafe` は使わない。

### frame の形

`FrameBindings<'p>` は次を持つ。

| field                | 今                                                    | 変更後                                                            |
| -------------------- | ----------------------------------------------------- | ----------------------------------------------------------------- |
| 引数と capture       | `arguments: Vec<Argument>`、`captures: Vec<Argument>` | `bindings: Vec<Argument<'p>>`（引数のあとに capture）と、引数の数 |
| 親の frame           | 引数ごとの `frame: Option<CallFrame>`                 | frame に 1 つの `parent: Option<CallFrame<'p>>`                   |
| 呼び出し側の束縛     | 引数ごとの `locals: Vec<Scalar>`                      | frame に 1 つの `locals: Box<[Scalar]>`（空なら確保しない）       |
| `old`                | 引数ごと                                              | frame に 1 つ                                                     |
| `generation`、`rows` | 変わらない                                            | 変わらない                                                        |

`Argument<'p>` は `expression: &'p Expression` と `resolution`（転送か元の引数か）だけを持つ。転送の評価（`evaluate_forwarded`）と元の引数の解決（`resolve_origin`）は、引数の代わりに、引数を持つ frame から `locals`・`old`・親を読む。読む値は今と同じ。

frame あたりの確保は、`Rc` 1・`Vec` 1・`locals` が空でなければ 1 になる。引数や capture の数と、引数の式の大きさに依らない。

### 変えないもの

- 値・状態・生成・work・エラーの文言。`arena.consume` / `tick` / `descend` の位置と回数、入れ子の上限の検査（`check_nesting`）、記録（引数の `Slots`、LET の行、`OriginAddress` の key と世代）を変えない。
- IR・wire・`contracts.ts`・両 frontend・v1。公開 API（`EvalContext`・`CallFrame`・`Arena` は crate の内部）。
- 既存のテストと golden。確保の回数の定数を持つ既存のテストが、減る方向で変わった場合は、plan 0137 と同じく、その定数と理由を記録する。

## 証拠

### 確保の回数（Red → Green）

`crates/rtlc/tests/call_argument_allocations.rs`。plan 0137 と同じ thread-local の確保の数える allocator。`check` 1 回の確保の回数を、K = 64 と 128 で測った差を 64 で割り、1 回あたりの値にする（検査の準備の確保を除くため）。不変条件は `x` を読む（定数の不変条件として 2 回評価されないように）。同じテストが各 program の work（K = 64 と 128）を基準の値で固定する（Red でも通る、work を変えない対照）。

| テスト                                                           | 表明                                                                 |    基準 | 変更後の予測 |
| ---------------------------------------------------------------- | -------------------------------------------------------------------- | ------: | -----------: |
| `a_call_does_not_copy_its_argument_expressions`                  | 引数が `Add` 8 段のときと `Bound` のときで、1 回あたりの確保が等しい | 56 と 8 |       3 と 3 |
| `a_lazy_function_does_not_copy_its_body`                         | body が `Add` 8 段のときと `Bound` のときで、等しい                  | 24 と 8 |       7 と 7 |
| `a_call_frame_with_locals_allocates_three_times`                 | 引数 3 の呼び出しと、同じ式を展開した本体の差が 3 以下               |       8 |            3 |
| `a_call_frame_with_arguments_and_captures_allocates_three_times` | 引数 1・capture 2 の呼び出しと、展開した本体の差が 3 以下            |       9 |            3 |
| `a_call_frame_without_locals_allocates_twice`                    | 本体の中の `Pick(y, y, y)` を挟む定義と、挟まない定義の差が 2 以下   |       5 |            2 |

Red は意図した理由、つまり確保の回数の表明で失敗しなければならない。work の表明の失敗・panic・構文や型の失敗は Red に数えない。

### 時間と TLC との一致

- issue の `call_args` を、before（基準の木）と after（実装の木）の release の `idealis-core` に JSONL の `check-tla`（IR v2、1 worker）で流し、TLC（`tla2tools.jar`、`-workers 1`）と並べる。`evals/experiments/call-arguments/time-0140.py` が before / after / TLC の順を 1 回ごとに入れ替えて各 3 回流し、子 process の user CPU を記録する。
- 状態・生成は before・after・TLC の 9 回で同じ、work は before と after で同じであること。違えば止めて原因を調べる。
- 時間は予算の対象ではない。issue の試作（引数の複製だけをやめたもの）は 13.2 秒から 7.7 秒だった。結果はそのまま記録する。

### Criterion

plan 0137 と同じ手順（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before、`oracle-tuning/kernel.js`、`temporary-allocations/freeze-0137.sh` で凍結）で 3 回測る。入力は plan 0136 の `inputs.json`（sha256 `d109076fcc3d75d3b19f9f228f94db066e3a3958eae062b2cd354ba0e0b5f622`、元の 14 関数と v2 の 13 セル）に、`evals/experiments/call-arguments/bench-inputs-0140.py` が足す `v2-call-args`（`call_args` の範囲を `s, t < 6`、`i \in 0..300` に縮めたもの）を重ねる。

規則: 既存のセルは 10% を超える後退を許さない（3 回のうち 2 回で超えたら後退と数える）。後退が出たら、原因を調べてその場所だけを元に戻し、記録する。`v2-call-args` は後退しないこと。

## 検査

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`（rtlc と、`EvalContext` を使う crate）、`just rtlc-test`、`compiler-test`、`portable-test`、`safety-test`、`wasm-test`、`check`、`support-check`、`evaluate`、`replay-evaluation`。実験の記録は run の ID を新しくして残し、上書きしない。

## 計画の変更

この計画の条件を変えるときは、末尾に日付つきの節を追記する。上の本文は編集しない。

## 追記 2026-12-02: 実装の後に変えたテスト

実装の後、条件（設計、変えないもの、検査）は変えずに、既存のテスト 3 か所を直した。表明は変えていない。

- `crates/rtlc/src/safety_expressions.rs` の unit test `leaf_evaluation_preserves_context_errors_and_lazy_branches` と、`crates/rtlc/src/safety_set_operator_tests.rs` の `evaluate`: `Arena<'p>` が評価する式の寿命を持つので、1 つの `Arena` を、作ったあとに作る一時的な式の評価へ使い回せなくなった（借用の検査で compile できない）。式を `Arena` より先に作るように並べ替えた。`evaluate` は、作っておいた演算子の式を名前で引く。評価する式・値・work の表明は同じ。
- `crates/rtlc/tests/let_value_allocations.rs` の `calls_without_captures_allocate_as_before`: 不変条件の呼び出し 1 つ（引数 1、locals が空）の frame が、引数の `Arc` を確保しなくなり、固定していた確保の回数が 508 から 506 に減った（不変条件は 2 回評価される）。このテストは確保が増えないことを守るので、plan 0137 の追記と同じく、定数だけを減った値に置き換えた。
