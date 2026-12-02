# 0136 引数のない LET の値を、capture の元の引数ごとに frame の寿命の間だけ再利用する

[#126](https://github.com/mizchi/idealis/issues/126)の提案 2 のうち、operator や action の本体の中で、parameter や局所の束縛（`\E n` の `n` など）に依る引数なしの LET の値を扱う。[plan](../plans/0136-let-values.md)（sha256 `997de0cfee374aa599da18e380ebbfbc40e673b1fe7530c60e5444e9875836b0`、r3。前提レビュー 3 回の後の値）を af420a4de（origin/main）の上で評価した。plan に追記した条件はない。

## 結果

再現の入力（`Step(n)` が LET の鎖 D 段を持ち、各段が前の段の record を 4 回読む。n は 20,001 値）を、release の `idealis-core` に JSONL の `check-tla`（IR v2、maxWork 2^53 − 1）で流した（[0136-repro](../runs/0136-repro/README.md)）。状態・生成は D によらず 5 / 60,004 で、before と同じ。時間は参考値で、判定に使わない。

|   D |    work before | work after | before / after | 時間 before | 時間 after |
| --: | -------------: | ---------: | -------------: | ----------: | ---------: |
|   4 |    292,074,617 |  2,800,154 |            104 |     3.63 秒 |    0.12 秒 |
|   5 |  1,290,524,537 |  3,280,178 |            393 |    14.88 秒 |    0.14 秒 |
|   6 |  5,652,982,649 |  3,760,202 |          1,503 |    60.07 秒 |    0.16 秒 |
|   7 | 24,577,448,825 |  4,240,226 |          5,796 |   247.54 秒 |    0.18 秒 |

after の work は段ごとに 480,024（= 8 × 60,003）ずつ増え、段の数に線形になった。plan の予測（D=4〜6 で W(D + 1) − W(D) が一定で 480,024、D=7 の after が D=4 の before より小さい）が成り立つ。work・状態・生成は 3 回とも同じだった。

`Init == x = Step(1)` の鎖と 2 段前も読む形は、D=1〜10 で work が `19 + 8D`、参照の数の恒等式 W(D, 3) − W(D, 1) = 2 が D=2 と 6 で成り立つ（before は 478 と 188,414）。#126 の V4 は `32N + 15` になった。

## Red

af420a4de の上でテストを先に置いて、意図した理由で失敗することを記録した（[0136-red](../runs/0136-red/README.md)）。

- `crates/rtla-compiler/tests/call_by_need.rs` の 8 件が失敗した。鎖と 2 段前も読む形の work、参照の数の恒等式、action の本体と束縛の下の鎖の線形性、V4 の 2 件（`v4_let_record_layers_cost_thirty_two_work_per_level`、`layers_next_to_the_nesting_limit_keep_their_work_formulas`）、255 要素の集合を持つ LET（256 節）の記録。
- `crates/rtlc/tests/evaluation_stack.rs` の 1 件（記録した LET が、評価すると入れ子の上限を超える深い位置で成功する）。`crates/rtlc/tests/let_value_allocations.rs` の 1 件（記録した参照の確保が、再評価より少ない）。
- TS の契約テストは 275 件のうち 64 件が 4 経路で失敗した。
- 対照（next・prime・ENABLED・temporal atom・状態を読む LET・参照しない / 参照した LET のエラー・RECURSIVE・束縛と `@` の capture・同じ記録の場所に違う元が着く LET・2 つの用途を持つ LET・遅延関数・257 節の値・membership・capture のない定義・selector fold・v1）は、基準でも通った。状態・生成は固定 TLC で採取した（[0136-tlc](../runs/0136-tlc/README.md)）。

## 実装

`crates/rtlc/src/safety_expressions.rs` と `safety_lazy.rs` だけを変えた。IR・wire・`contracts.ts`・両 frontend・v1 は変えていない。

- `Argument` の転送（式が `parameter` / `capture`）は、元の引数の住所（元の frame の `Rc`・slot・capture か）を `OnceCell` に持つ。最初に key を求めるときに、親の frame を 1 本たどって解決し、元を持たない転送は `None` になる。作るときには解決しない（plan の (A)）。
- `FrameBindings` に `generation`（親が `None` か `CallFrame(None)` なら 0、それ以外は親の世代 + 1）と、(定義, 用途) の行の表を足した。表は `RefCell<Option<Box<Vec<Row>>>>` で、記録しない frame では確保しない。行は key・状態（`Evaluating`・`NotMemoizable`・`Value`・`Function`）を持ち、線形に探す（plan の (B)）。
- `Reusable` に `LET_USE`（値は `Value`、関数位置は `Function`、membership は `None`）と、行の状態への変換を足した。
- `eval_reference` の `Call` の腕は、引数がなく capture があり、`ctx.reuse` が真・`ctx.prime` が偽・定義が非再帰のときだけ `eval_let_call` へ進む。それ以外の経路は変えていない。
- `eval_let_call` は `let_request`（key と記録の場所を求める。評価も課金もしない）、`let_begin`（行を引く・置き換える）、`let_finish`（行の状態を書く・エラーなら消す）を呼ぶ。key は capture が 2 つ以下なら確保せずに行の中に持つ。記録の場所は、capture の元の frame のうち世代が最大のもので、元がなければ呼び出し側の frame。key が求まらない capture（`parameter` / `capture` / `bound` / `old` 以外、元を持たない転送、呼び出し側が引数も capture も持たない frame）は今と同じ評価をする。
- 評価の間は表を借りない。評価が終わったとき、`Evaluating` にした評価だけが行を書く。エラーは行を消す。次状態を読んだ評価、平らでない値、257 節以上の値は `NotMemoizable`。

## 性能と後退の代わり

Criterion（plan 0121 と同じ kernel の手順、20 samples、before / after / after / before）と確保は [0136-kernel](../runs/0136-kernel/README.md)。測る前に置いた予算は、確保のテストの A = 6（before の miss 1 回あたりの確保）から、新しい miss・`rekey` のセルが after / before ≤ (6 + 1) / 6 + 0.05 = 1.2167、`v2-let-chain` と既存のセルが 10% の規則。

最初の実装（行の表が hash map、転送の `Argument` が作るときに元を解決）では、`v2-let-miss` が 1.66・1.62、既存の `v2-call-rekey` が 1.22 になり、plan の表の両方の行（既存のセルの 10% 以上の後退、新しい miss のセルの予算超過）に当たった。(A) と (B) を入れて測り直した。

- `v2-call-rekey` の後退は、呼び出し側の frame が引数も capture も持たず記録の場所がないのに、key を確保してから判定していたためだった。判定を先にして、確保を無くした（この iteration の経路ではない呼び出しの費用で、設計は変わらない）。
- (B) key を行の中に持ち（capture 2 つ以下）、行を `Vec` にしても `v2-let-miss` は 1.41・1.33 だった。(A) 元の解決を最初の key まで遅らせ、`Resolution::Forwarding` の中に持たせ、記録の場所を借用にし、key の部品を小さくして、最終の実装になった（k5〜k7）。plan が見積もった費用は確保 1 回と hash だったが、実際は hash と確保を除いた後も、key の組み立て・行の探索・状態の書き込みが残り、`v2-let-miss`（1 回の miss が約 100 ns）では 16〜24% になった。
- 最終（k5〜k7）の `v2-let-miss` は 1 worker が 1.195・1.176・1.242、8 worker が 1.159・1.191・1.206。1 worker の 1.242 は 3 回のうち 1 回で、予算を満たす 2 回が再現する。予算の線（1.2167）は近いので、host の雑音（k4 では既存のセルも最大 1.16 まで揺れた）を考えると余裕は小さい。
- `v2-let-rekey` は 0.954〜0.975、`v2-let-forward` は 1.059〜1.078、`v2-let-chain` は約 1/340。既存のセルは `v2-call-rekey` の 1.028〜1.080 が最大で、10% の規則を満たす。元の 14 関数は 0.953〜1.023。

確保（debug、thread-local の数える allocator）: miss 1 回あたり 6 回（before と同じ）、同じ LET の 2 回目の参照は 6 回から 0 回、1 つの frame の 24 個の LET の合計は 1,907 回から 1,912 回、capture のない呼び出しは 508 回のまま。key は capture が 2 つ以下なら確保しない。

## 人工故障

Green の後に 1 つずつ最終の実装へ植えた（[0136-faults](../runs/0136-faults/README.md)）。F1〜F10 のすべてを、plan が挙げたテストが検出した。F8（`rekey` が要求した用途の記録だけを置き換える）は、2 つの用途を持つ LET の対照（`two-uses`）が検出した。見逃した故障はない。key の作り方に依る F7 と F10 は、(A) と (B) を入れた後の実装で流した。

## stack と Wasm

[0136-stack](../runs/0136-stack/README.md): すべてのセルで before と after の結果が同じで、受理される最大の大きさでの最小の stack は release が最大 292 KiB（条件は 1,024 KiB）、debug が最大 2,420 KiB（条件は 6,144 KiB）。capture を持つ引数なしの呼び出しを段ごとに通る形は増えた（`capture` 254 段は release で 68 から 212 KiB、新しい `let-capture` 127 段は 180 から 260 KiB）。

[0136-wasm-ceiling](../runs/0136-wasm-ceiling/README.md): node の 3 つの設定で、21 セルの受理の最大が境界と一致し、次の大きさは型付きの拒否。`RuntimeError` と `RangeError` は 0 件。chromium は流していない。

## 4 経路と並列

[0136-paths](../runs/0136-paths/README.md): 4 経路の契約テスト 282 件が通った。鎖と 2 段前も読む形は 4 経路で `19 + 8D` の work で一致した。並列の検査（workers 2 と 4、D=4、N=1,000）は逐次と同じ 5 状態・3,004 生成で complete。

## 期待値が変わったテスト

- `v4_let_record_layers_cost_thirty_two_work_per_level`（旧名 `v4_let_record_layers_cost_one_hundred_thirty_seven_work_per_level`）と `layers_next_to_the_nesting_limit_keep_their_work_formulas` の V4 25: V4 の `Step(r) == LET s == ... IN ...` の `s` は、`Step` の引数 `r` を capture し、本体が `s` を 6 回読む。1 回目の参照だけが評価で、残りは記録に当たるので、1 段あたり 137 から 32 work になる（plan の「候補」の表の 1 + 2 の式）。
- TS の `closedForm` の V4（slope 32）、`layerCells` の V4 の 5 セル、`expectations-test.ts` の V4 の式。

そのほかの Rust と TS のテスト・golden で、期待値を変えたものはない。

## 検査

終了コードは [0136-audit](../runs/0136-audit/README.md)。

## 残る差

- capture のない引数なしの呼び出しを、引数か capture を持つ frame の中で記録する形（候補 7）、再帰する定義の中の LET（候補 8）、状態だけを読む capture のない LET を frame の外で重ねる形（候補 9）、根の評価ごとの記録（候補 4）、遅延関数を値に持つ LET（候補 5）、大きさの上限を外す形（候補 6）は、この iteration の対象外。
- 記録の場所は、capture が再帰の間そのまま転送される LET では外側の最初の frame になる。再帰する operator の中の LET は、再帰の段ごとの値に依らないときだけ、段をまたいで再利用される。
- 深さの上限だけに当たる参照は、hit で成功に変わりうる（plan の健全性 6）。`a_recorded_let_succeeds_in_a_position_too_deep_to_evaluate_it` が、before は `Safety evaluation nesting exceeds 256`、after は complete であることを固定する。
- stack は capture を持つ引数なしの呼び出しを段ごとに通る形で増えた。条件の範囲に収まるが、release の `capture` 254 段は 68 から 212 KiB で、増え幅は小さくない。
- `v2-let-miss` の予算（1.2167）は 1 worker の 3 回のうち 1 回で超え、余裕が小さい。

## main の取り込み

main が #160・#166・#167・#153 などで進んだので、merge commit で取り込んだ。衝突は `evals/README.md` の索引と `evals/runs/ledger.jsonl` の追記だけで、両方の行を残した。`crates/*/src` に衝突はなく、`eval_reference` の `Call` の腕・`FrameBindings`・`CallFrame`・`Argument` の元の解決は main の側で変わっていない。main が足した集約 fold の経路は `CallFrame::new` を自分で呼ぶが、`eval_route` と同じく記録を読み書きしない（コードの変更は要らない）。

取り込んだ後の木で `cargo fmt --check`、idealis-core の clippy、`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check`・`support-check` がすべて 0。Criterion は [0136-merge-kernel](../runs/0136-merge-kernel/README.md)。予算内で、`v2-let-miss` は 1.188・1.181。
