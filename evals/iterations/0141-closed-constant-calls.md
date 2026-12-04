# 0141 閉じた引数なし定義の記録を、呼び出し側の frame によらず使う

[#168](https://github.com/mizchi/idealis/issues/168) を扱った。#156 の閉じた引数なし定義の記録は、引数も capture もない frame の中の呼び出しだけが使っていた。評価の根と、引数か capture を持つ frame の中の呼び出しからも使うようにし、記録に作った位置を持たせて、深さの拒否を記録で変えない形にした。[plan](../plans/0141-closed-constant-calls.md)（r4）を 50c703bae（origin/main）の上で評価した。

## 結果

issue の再現（`repro_const_op`、N = 30,000、K = 100、1 worker、3 回の user CPU の中央値）は before 6.62 秒から after 2.76 秒になった（TLC 1.7.4 は 2.21 秒）。work は 173,760,770 から 118,800,608 になり、状態 120,001・生成 479,989 は TLC を含めて同じだった（[0141-time](../runs/0141-time/README.md)）。

plan の予測はすべて成り立った。

- 文字列の対照（body が `Data`）の work は before と after で同じ。
- W_after(variant) − W_after(文字列) は K ∈ {50, 100, 200}・N ∈ {10,000, 30,000} で 23 で同じ。before の差は K × N に比例して増える（9,320,085〜108,960,385）。23 は上限 12 × (c_A − 1) = 72 に収まる。
- issue の再現と `VariantTag` の対照の after の work は before より小さい。
- 2・4 worker の並列は状態・生成が逐次と同じ（work も同じ）。

## Red

テストの commit（8c3434606）で、足したテストが意図した理由で失敗することを記録した（[0141-red](../runs/0141-red/README.md)）。rtla-compiler の 6 件は閉じた定義と双子の差が参照の数とともに増え、`evaluation_stack.rs` の 3 件は 2 回目の参照が 2 work になるか、深すぎる位置で記録から complete になった。対照 14 件は基準で通った。Red と最初の Green で見つかったテストの欠陥 6 件は plan の r2 にある。

## 実装

`crates/rtlc/src/safety_expressions.rs` と `safety_values.rs` だけを変えた。IR・wire・`contracts.ts`・両 frontend・v1 は変えていない。

- 条件を外す commit（4e430c31e）: `eval_nonleaf` の `Call` の腕から `ctx.frame.is_some_and(|frame| frame.0.is_none())` を外した。対象の定義・値・`reuse`・`prime` の条件と、hit の 1 work は #156 のまま。
- 位置の規則の commit（702334aef）: 記録を `ClosedValue { value, depth, nesting, recursive }` にし、要求の位置が記録の位置より深くなく、記録が再帰の経路でないのに要求が再帰の経路でないときだけ hit にする。覆わない位置は評価し直し、成功したら記録を置き換える。main との違いは 1 つで、引数も capture もない本体の中の呼び出しを main が評価すると深すぎる位置でも記録から返していたものを、新しく評価したときと同じく拒否する。

## 期待値が変わったテスト

どれも、状態を読まない invariant が 1 状態の検査で 2 回評価されるとき、2 回目の評価で閉じた名前付きの invariant の根の呼び出しが hit になる形（1 件は根の文脈で評価される引数の中の閉じた定義）だった。基準の評価器に新しい表の動きを模擬する計数器を入れた写し（commit しない）で、検査ごとに「基準の work − hit で省く c − 1 の和」が after の work と一致することを、全テストの 7,711 回の検査と fixture の 540 入力（合わせて 8,251 回）で確かめた（[0141-goldens](../runs/0141-goldens/README.md)）。位置の規則の commit は、既存のテストのどれでも評価し直しを起こさず、work を変えなかった。

## 性能

Criterion（[0141-kernel](../runs/0141-kernel/README.md)、3 回、load 2.5〜3.7）で、既存のセルに 3 回のうち 2 回で 10% を超えるものはなかった。対象外の定義を引数のある frame から呼ぶ `v2-closed-state` は 0.994〜1.049 で、候補 5（定義の ID で引く表）に切り替える条件に当たらなかった。`v2-closed-operator` は 0.264〜0.299、`v2-closed-root` は 0.194〜0.217。

- `v2-hit` は 0.136〜0.288 になった。このセルの invariant は状態を読まないので、根の呼び出しが hit になり、引数の記録の hit を測るセルではなくなった。
- `v2-call-miss` は 0.954〜1.029 で、plan の予測（大きく速くなる）は外れた。`Body` は名前付きの invariant の本体から呼ばれるので、基準でも #156 の記録が効いていた。

## stack と Wasm

[0141-stack](../runs/0141-stack/README.md): 42 セルすべてで before と after の結果が work を除いて同じで、受理される最大の大きさでの最小の stack は release が最大 292 KiB（条件は 1,024 KiB）、debug が最大 3,172 KiB（条件は 6,144 KiB）。足した kind の境界（`closed-operator` 125 段、`closed-alternating` 84 段）は before と after で同じで、`evaluation_stack.rs` の境界のテストにした。閉じた定義を根や引数を持つ frame から呼ぶ入口で frame が 1 つ増え、`closed-alternating` 84 は release で 148 から 164 KiB、`call` 255 は 116 から 132 KiB になった。

[0141-wasm-ceiling](../runs/0141-wasm-ceiling/README.md): node の 3 つの設定で、23 セルの受理の最大が境界と一致し、次の大きさは型付きの拒否。`RuntimeError` と `RangeError` は 0 件。chromium は流していない。

## 4 経路・Go・他の crate

`just safety-test` が、足した `closedCells` を 4 経路（TS / Rust の frontend × Wasm / native）で流し、更新した TS・Wasm の期待値と fixture を確かめた。Go の経路（[0141-go](../runs/0141-go/README.md)）でも、閉じた定義と双子の差は数に依らず 9 だった。rquint（32 件）と idealis-model（101 件）のテストは期待値を変えずに通った。

## 検査

[0141-checks](../runs/0141-checks/README.md): `just check`・`support-check`・`portable-test`・`safety-test`・`wasm-test`・`go-test`・`evaluate`・`replay-evaluation` がすべて 0。`packages/idealis/src` を変えないので `just mutation` は対象外。

## 残る差と次の候補

- 位置の規則は、記録した位置より深い要求を評価し直す。作った位置が互いに覆わない 2 つの位置から交互に参照される定義は、そのたびに評価し直す（main が `CallFrame(None)` の中で記録から返していた要求では、main より work が増えうる）。既存のテストと再現では起きなかった。
- 並列の検査では、worker の `Arena` の表が chunk ごとに空から始まる。worker から base の表を読む形（plan の候補 6）は、並列の測定で chunk ごとの miss が効くと分かったときだけ issue にする。この再現では、2・4 worker の work が逐次と同じだった。
- #161 が入ると、`lexical` の分割で閉じた定義が広がるので、後から merge する側が期待値の変わるテストを同じ恒等式で洗い直す。
- 状態だけを読む capture のない定義を根で重ねる形（plan 0136 の候補 9）は、この iteration の対象外。
