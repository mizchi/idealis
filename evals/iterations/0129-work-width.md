# 0129: 状態空間探索の work の計数器と予算を u64 にする

[#137](https://github.com/mizchi/idealis/issues/137)を扱う。[plan](../plans/0129-work-width.md)（sha256 63cda3191c703f4efeee0971edefa0181eeff3e61e310b22baa9056c47f71136。評価の開始時は 158378cf639f288bc192f6b7469a19ef00ad158f0a6444ed1e2e1afa7209b0cc で、評価の途中で見つけた 6 件の条件の変更を末尾の節に追記した）を 39f7fbfb5（origin/main）を基準に記録し、実装は stage I で rtlc の work の計数器・予算・work に比例する計数を u64 にし、`check_measured` で `maxWork` を 2^53 − 1 以下に限り、idealis-check の切り詰めを外し、TS の decoder の上限を safe integer にした。この文書は評価の段の記録で、`evals/runs/0129-*` に出力と sha256 を残した（[audit](../runs/0129-audit/README.md)）。push と remote merge は含めない。

## 判断

plan の採用条件（Red から Green、R6 の 4,294,967,295 の対照が before と after で byte 単位で同じ、N = 150・K = 1300 が固定 TLC と閉じた式と予測の式に一致、人工故障の検出と見逃しが予測どおり、既存の応答・IR の差が 0、再現する 10% 以上の後退がない）をすべて満たした。評価の途中で、plan の条件の誤りと実装の抜けを 6 件見つけ、結果を見た後の変更として plan に追記し、流し直した（下の「評価で見つけた点」）。終了前の recipe は、`browser` を除いてすべて終了コード 0 で通った。未測定は Wasm の時間（plan が範囲外とした）と、`just browser`（plan が任意とした）である。未決事項 4（`bounded / work` の work は maximum を返す読み方）は owner の確認待ちのまま、この読み方で記録した。

| 条件                       | 結果                              | 根拠                                                                                                                                                                                                                                                                                                                                     |
| -------------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Red から Green             | 満たした                          | Red は stage T の記録（[red](../runs/0129-red/red.md)）。R1 は u32 の拒否・u32 に入らないリテラルの compile error、R5 は 20 件中 18 件が意図した理由で失敗、R6 の 2^33 の 2 件が `expected u32`、R7 が `Unknown`、R7b が `Holds`、R4 の 3 件が `Invalid safety ... count`。Green は評価の段で取り直した（下の「検査」）                  |
| R6 の 4,294,967,295 の対照 | 満たした                          | before と after の応答の text が byte 単位で同じ（`bounded / work`、3,263,873 / 9,723,148、depth 349、work 4,294,967,295、sha256 517ecc54…）。before の 2^33 は ``invalid value: integer `8589934592`, expected u32``                                                                                                                    |
| 固定 TLC と閉じた式        | 満たした                          | TLC 1.7.4（jar sha256 936a2620…、`-workers 1`）は N = 150・K = 1300 で 3,442,951 / 10,260,451 / depth 451、N = 10・K = 50 は `WorkBudget`・`WorkBudgetNext` とも 1,331 / 3,631 / 31（[tlc](../runs/0129-tlc/manifest.json)）。after の逐次は complete 3,442,951 / 10,260,451 / depth 450（= 451 − 1、閉じた式 3N）で、work 4,530,651,209 |
| work の予測の式            | 満たした                          | before の N = 150・K = 1000 の work 3,497,765,609 に 300 × 3,442,952 を足すと 4,530,651,209。after の逐次と worker 4 の work がどちらもこの値（worker 4 も complete、work は 4,294,967,295 より大きく 2^33 以下）（[release](../runs/0129-release/manifest.json)）                                                                       |
| 人工故障                   | 満たした（予測の修正 3 件を記録） | 下の「人工故障」                                                                                                                                                                                                                                                                                                                         |
| 既存の応答・IR             | 満たした                          | `evaluator-corpus` の 264 比較・492 byte 比較で差 0、`temporal-parity` の 156 モデル・1,560 要求・4,680 byte 比較で差 0、4 経路の driver の 410 入力・3,280 セルで応答・IR・compile の文言の digest の差 0。下の「互換」                                                                                                                 |
| 性能                       | 満たした                          | 14 関数の after / before が 0.906〜1.035、10% 以上は 0 件、再確認は不要。下の「性能」                                                                                                                                                                                                                                                    |
| 範囲                       | 満たした                          | wire・Rust の API とも 2^53 − 1 を超える maxWork を同じ文言で拒否（R1・R5・R7b）。2^64 は decode の `protocol`。拒否の後の同じ process・instance の complete                                                                                                                                                                             |

## 人工故障

patch は `evals/experiments/work-width/faults/` に置き、sha256 は [faults](../runs/0129-faults/manifest.json) にある。scratch の複製だけに当て、流した後に元へ戻して byte 単位で一致を確かめた。detector の対応と失敗の抜粋は [summary](../runs/0129-faults/summary.md)・[excerpts](../runs/0129-faults/excerpts.txt)。

| ID                                                       | 検出（観測）                                                                                                                             | 見逃し（観測）              | 予測                                                       |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | --------------------------- | ---------------------------------------------------------- |
| F-none                                                   | 失敗なし                                                                                                                                 |                             | 基準                                                       |
| F1                                                       | R5 の Wasm の 2^32 + 10,000 の 4 セルが `bounded / work`（work 4,294,977,296）                                                           | R1・R2・R3・R6              | 一致                                                       |
| F2                                                       | R1 の `WorkBudgetNext` の worker 2 と `check-safety-parallel` の 2^32 + 10,000 が `bounded / work`（87 状態、work 10,003。数は比べない） | R2・R3・R5・R6 の worker 4  | 一致                                                       |
| F3                                                       | R6 の逐次が work 4,294,967,295（期待 4,530,651,209）                                                                                     | R1〜R5                      | 一致。R6 の worker 4 も検出（追加の検出）                  |
| F4                                                       | R7 が `Unknown` / `Budget work`                                                                                                          |                             | 一致。R7b も `Holds`（`Error` を期待）で検出（追加の検出） |
| F5                                                       | R1 の 2^53 の拒否のセル（wire と Rust の API）、R5、R7b                                                                                  | R2・R3                      | 一致                                                       |
| F6                                                       | R1・R5・R7b                                                                                                                              | R2・R3                      | 一致                                                       |
| F7                                                       | R4 の 2 件（2^32 + 10,000 の受理が `Invalid safety result count`）                                                                       | R5                          | 一致                                                       |
| F8（`Number.isInteger` と work・generated の上限を外す） | R4 が `Missing expected exception`                                                                                                       | R5                          | 一致（定義は plan の項目 4 で修正）                        |
| F8b（`isSafeInteger` を `isInteger` に置き換えるだけ）   | なし                                                                                                                                     | R4・R5                      | 等価な変異として記録                                       |
| F9                                                       | R8 が行の generated 4,999,999,999（期待 9,294,967,295）                                                                                  | R1・R2・R3・R5・R6・R7b・R7 | R8 の入力の修正後に一致                                    |

最初の F9 は、R8 の generated が 2^32 未満だったので検出されなかった（plan の項目 2）。F7・F8・F8b の最初の R5 は、F6 の binary が残っていた無効な結果で、再構築して流し直した。

## 互換

- **完全応答。** `just evaluator-corpus` と `just evaluator-corpus-summary`（8 経路、plan は `0129-work-width`）: 264 比較が program・結果・work を含めて一致し、compile-tla と check-safety の応答の text の sha256 492 件で差 0（[corpus](../runs/0129-corpus-summary/result.json)）。corpus が直接送る `check-tla` の応答は値の比較で、byte では比べていない。
- **`just temporal-parity`。** 旧版 156 モデル・各 10 要求（`maxWork = 1` の `bounded / work` の対照を含む）が before・after の native・Wasm で一致し、before の Wasm の応答の text の sha256 を他の 3 つと比べた 4,680 件で差 0（[temporal-parity](../runs/0129-temporal-parity/manifest.json)）。
- **4 経路の driver。** `paths-0120.ts` を 0074・0075・0119・0120 の入力 410 件（v1・v2、4 経路で 3,280 セル）に before と after で流し、新しい `compare-paths.ts` で outcome・code・summary・応答の raw と wire・program の wire・compile の文言・IR・正規化した IR の digest を比べて差 0。IR は 1,820 セル、compile の拒否の文言は 1,460 セル。比較器は、1 つの digest を変えた入力で終了コード 1（差 1）、空の入力で拒否する（[paths](../runs/0129-paths/manifest.json)）。
- **変わる応答。** plan の 3 種類（4,294,967,296〜2^53 − 1 は検査の結果、2^53〜u64 最大は `Invalid safety bounds: maxWork exceeds 9007199254740991`、u64 を超える・負・小数・文字列は decode の `protocol`）は R1・R5・R7b が固定した。

## 性能

0063 と同じ条件（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before）で 14 関数の kernel を流した（[kernel](../runs/0129-kernel/manifest.json)、[summary](../runs/0129-kernel-summary/result.json)）。負荷の前提を満たしてから始めた（1 分の load average 6.51、5 分 6.15、15 分 8.20。終了後は 4.23 / 5.50 / 7.69）。

| 関数                             | after / before |
| -------------------------------- | -------------- |
| membership/function-cube         | 1.035          |
| membership/parallel-channels     | 1.016          |
| search/counter-product/1         | 0.961          |
| search/counter-product/8         | 0.989          |
| search/function-cube/1           | 1.011          |
| search/function-cube/8           | 0.964          |
| search/linear-ring/1             | 0.999          |
| search/linear-ring/8             | 0.992          |
| search/parallel-channels/1       | 0.982          |
| search/parallel-channels/8       | 0.906          |
| values/except-function           | 1.017          |
| values/except-record             | 1.025          |
| values/intern-existing-functions | 0.958          |
| values/intern-new-functions      | 1.004          |

1.10 以上は 0 件で、再確認の ABBA は発動しなかった。1.10 未満の差は改善とも後退とも呼ばない。`just evaluator-kernel` の driver は before と after の bench の source の sha256 が等しいことを assert するが、`benchmarks.rs` は型だけを変えた 7 行で違った（before 2c98a88b…、after fd397e42…）。assert を両方の sha256 の記録に変えた driver の複製を使い、差分とその sha256（`benchmarks-rs.diff` 322f37b4…、`kernel-driver-copy.diff` ac5a1a90…）を run に残した（plan の項目 5）。最初の実行は binary 名の引数の欠落で出力なしに失敗し、`-r2` で流し直した。Wasm の時間は plan のとおり測っていない。

## 検査

すべて評価の段で流した。終了コードは [commands](../runs/0129-audit/commands.tsv)。

- `just check` 0（1,366 file の形式、864 file の lint、vitest 82 件、node:test 82 件）。最初は `packages/idealis/src/backend.ts` の書式で 1（項目 6）。
- `just wasm-test` 0（24 + 24 件）、`just safety-test` 0（1,841 件）、`just rtlc-test` 0（cargo 414 件）、`just idealis-check-test` 0（287 件）、`just compiler-test` 0（262 件）、`just portable-test` 0（784 件）。`compiler-test` と `portable-test` は最初 `partial_order.rs` の u32 で 101 だった（項目 1）。
- `just go-test` 0、`just usable-test` 0、`just frontier-safety-test` 0、`just cache-test` 0、`just expansion-test` 0、idealis-core の fmt・clippy 0、`just rquint-test`・`idealis-model-test`・`idealis-spec-test`・`testing-core-test` 0、`just support-check` 0。
- `just work-width-release` 0（R6 の 3 件と R7 の 1 件。約 105 秒）。
- `just safety-eval evals/runs/0129-safety` と `just safety-replay` 0、`just usable-eval evals/runs/0129-usable` と `just usable-replay` 0（`just package` で `consumer-result.json` を作った後。最初の実行はこのファイルがなく失敗）、`just evaluate` / `just replay-evaluation` 0、`just eval-loop` / `just replay-loop` 0（assessment は development・confirmation とも `improved`）。
- `just mutation` 0。mutant 242 のうち実行 109、Killed 104・Survived 5、score 95.4%。生き残った 5 件はすべて `examples/durable-counter.ts` で、0120 の記録と同じ。`tests/safety-contract.ts` の変更が mutation の対象かは、この run の出力からは確かめていない。
- `just browser` は流していない（任意。ブラウザ対応を変えず、Wasm の binary は Node の R5 と同じ）。

## 評価で見つけた点

plan の「評価の途中で見つけた条件の変更」の 6 件。1: `crates/rtla-compiler/tests/partial_order.rs` の型の抜け。2: R8 の generated が 2^32 未満で F9 を検出しなかった（入力を 5,000,000,000 に変更）。3: F4 と F3 が予測より多く検出した。4: 書いたとおりの F8 は R4 に対して等価だった（F8 を直し、元の形を F8b とした）。5: kernel の driver の assert を満たせなかった（上の「性能」）。6: `backend.ts` の書式。評価の最後に、frozen の 17 件の whole-file の digest と、混在する 4 file の test module を、更新した一覧と照合して一致を確かめた。

## 残る差

- `SafetyResult.generated` の `+= 1` が 2^32 を超える end-to-end の検査は置いていない（範囲外）。型と R8・R4 だけが証拠である。
- 使い切りの結果の work は maximum を返す（未決事項 4。owner の確認待ち）。
- Wasm の性能・ブラウザでの実行は測っていない。

## main（#136）との統合

この文書の評価は 39f7fbfb5 を基準に取った。その後 origin/main が 0d2fca12（[#136](https://github.com/mizchi/idealis/pull/136)、call-by-name の引数の frame ごとの memo）へ進んだため、変更を 0d2fca12 の上へ載せ直した。

衝突は 3 件で、いずれも両方を残して解いた。

- `crates/rtlc/src/safety_values.rs` の `Arena`: #136 が足した `reads_next` を残し、`work` と `maximum` を u64 にした。
- `justfile` の `safety-test`: #136 が足した `reproduction-response-test.js` と `call-by-need` の 3 件を残し、末尾に `work-width/contract-test.js` を足した。`work-width-release` は別の recipe としてそのまま入れた。
- `evals/runs/ledger.jsonl`: #136 側の 0121 の行を先に、この変更の 0129 の行を後にして両方を残した。

#136 の test は型だけを u64 に広げた。値と期待は変えていない。対象は `crates/rtlc/src/safety_definition_tests.rs`（work を返す・受ける関数の型、`assert_budget_ladder`、work の定数 4 件、work の組の型 2 件）、`crates/rtlc/tests/call_by_need.rs`（`bounds`・`expand`・`expand_error` の `max_work`、`assert_work_everywhere` の `generated` と `work`）、`crates/rtlc/tests/call_by_need_sharing.rs`（`WORK_BUDGET`・`measure` の `max_work`・`DOMAIN_BEFORE`）、`crates/rtla-compiler/tests/call_by_need.rs`（`WIDE`・`outcome` の `max_work`・`cells` の型）。`coverage.rs` と `dead_bindings.rs` の `u32::MAX` は、そのまま compile し通るため変えていない。

統合した tree で、rtlc・rtla-compiler・idealis-core・idealis-check の cargo fmt --check、clippy -D warnings、`cargo test --all-targets --locked`、#136 の release test（`call_by_need_sharing`・`call_by_need`・`evaluation_stack`）、`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`frontier-safety-test`・`cache-test`・`expansion-test`・`work-width-release`・`check` を流し、終了コードはすべて 0 だった。

Criterion の性能と互換の証拠は、統合の前の 39f7fbfb5 を基準に取ったもので、統合した tree では流し直していない。
