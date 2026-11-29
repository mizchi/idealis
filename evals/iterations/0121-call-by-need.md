# 0121: 引数の値を、frame の寿命の間だけ再利用する（評価の段の記録。候補 1）

[#126](https://github.com/mizchi/idealis/issues/126)を扱う。[plan](../plans/0121-call-by-need.md)（r5）を基準 `0087a7ac4`（#127 の修正。before）に対して評価した。after は、その上に重ねた未 commit の実装（`safety_expressions.rs`・`safety_lazy.rs`・`safety_values.rs`・`temporal.rs`）と、Stage T の test と補正 0001〜0010 である。この文書は評価の段の記録で、出力と sha256 は [0121-audit](../runs/0121-audit/README.md) に残す。product source と frozen の test には触れていない。push と remote merge は含めない。

この文書は、主候補（引数と引数のない call の両方を記録する形）の評価の後に書き直した。主候補は Criterion の `v2-call-miss` で 3.0 倍の後退（ABBA の再確認でも 3.02）を出したため、plan の「後退が `v2-call-miss` か `v2-call-rekey` だけに出る場合」の規則で候補 1（引数だけを記録し、引数のない call は記録しない）に切り替えた（plan 末尾の「候補 1 への切り替え」）。以降の数値はすべて候補 1 の実装（Stage I の fix2）に対する再評価である。

この版は、評価の途中（形式検証 slot の譲渡による停止）までの記録である。「保留」と書いた行は、再開後に流して埋める。

## 判断

採否は orchestrator が決める。評価者の見立ては次のとおり。

- 閉じた式・固定 TLC・観測用の複製・test の期待値と食い違う product の挙動は、ここまでの範囲で見つかっていない。
- plan の候補 1 の規則は、`v2-call-miss` と `v2-call-rekey` を採用条件から外す。この規則を適用する。
- ただし `v2-call-miss` は、候補 1 でも後退が残る。同じ条件の ABBA の再確認を含む 4 回の測定で、after / before は 1.11〜1.19 だった（下の「性能」）。10% を超えており、主候補の 3.0 倍からは下がったが、消えてはいない。隠さず記録する。原因は frame ごとの `Rc` の確保の可能性が高いが、確かめていない。この後退のために実装を調整することはしない。

| 条件（候補 1 の置き換え後）                                              | 結果                                              | 根拠                                                                                                                                                                                                                   |
| ------------------------------------------------------------------------ | ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 式（V1 3N+7、V2 17N+15、V3 2^(N+1)+4、V4 137N+15、`sharing-work-k`）     | 満たした                                          | 掃引 A・B の after の 43 セルが閉じた式と全セルで一致（`runs/sweep-check.txt`）。4 経路で before が予算で止まった 84 セル（21 セル × 4 経路）も、閉じた式（上限を超える V3 は `bounded / work 1000000`）と一致する     |
| oracle の予測                                                            | 満たした                                          | 候補 1 のモードを足した予測（下の「観測用の複製」）は、work が返る 1,280 セルすべてで after の work と一致する（不一致 0・予測なし 0）                                                                                 |
| 4 経路の差                                                               | 満たした                                          | 下の「4 経路」。compile・IR・v1・oracle の忠実性・oracle-after・native と Wasm の差はすべて 0                                                                                                                          |
| TLC                                                                      | 満たした（4 セルは予算の差）                      | 固定 TLC を 37 入力に流し、すべて complete。rtlc と判定が分かれたのは `layers-val V3 31 / 36` の 4 セルだけで、rtlc は `bounded / work 1000000`、TLC は complete（V3 の値の綴りは指数のまま残る。plan の「残るもの」） |
| R9（`sharing-work-60`）と旧の golden                                     | 満たした                                          | R9 の TS test が 970 件通る。`sharing-work-60` は旧の golden（`bounded / work`）のまま                                                                                                                                 |
| `v2-call-miss`・`v2-call-rekey`（Criterion）                             | 採用条件の対象外（plan の規則）。測定値は後退あり | `v2-call-miss` 1.11〜1.19（1 worker・8 worker とも）、`v2-call-rekey` 約 1.02                                                                                                                                          |
| 元の 14 関数と `v2-hit`・`v2-forward`・`v2-no-repeat`                    | 満たした                                          | 下の「性能」。後退は再現していない                                                                                                                                                                                     |
| 既存の suite・recipe                                                     | 一部保留                                          | 下の「既存の suite と recipe」                                                                                                                                                                                         |
| 測定（stack・Wasm・X12・X13）、並列の標本、memo の複製、故障版、mutation | 保留                                              | 再開後に流す                                                                                                                                                                                                           |

## 観測用の複製

plan の patch（`oracle-0121.patch`・`oracle-0121-after.patch`）を、候補 1 の after に対して作り直した。probe は `published` を product の `Message` の serde で直列化する（主候補の評価で作った形のまま）。patch は、基点の tree に当てると記録した 12 file が byte 単位で再現される（before 側 1,024 行、after 側 516 行）。

- 予測器（`predict.rs.txt`）は主候補を模していたので、候補 1 のモードを足した。`ARGUMENT_ONLY` が真のとき `call_demand` は何も記録しない。`make-oracle.py` は `predict`（候補 1）と `predict-main`（元の模型）を持つ。`predict_compare.py` の式は plan の候補 1 の式（V1 3N+7、V2 17N+15、V3 2^(N+1)+4、V4 137N+15、`sharing-work-k` 2^(k+2)+4）に書き換えた。
- frozen の 5 file が変わる（`oracle-0121.patch`・`oracle-0121-after.patch`・`oracle-0121/make-oracle.py`・`oracle-0121/predict.rs.txt`・`oracle-0121/predict_compare.py`）。理由と新しい hash は `target/0121-stage-t/correction-0009-oracle-candidate-1.md`。再生成の前の copy は scratch に残してある。
- 自己検査（`selfcheck.py`、before の実応答に対する `0121-oracle` の `published`）: Rust frontend の 692 セル（hit 4）・deep-action の 60 セル（hit 40）・並列の 3 セル（hit 2）・単体の 31 セル（hit 18）の全部で問題 0。
- 予測の比較（`predict_compare.py`）: 34 セルで問題 0。予測・式・after の work がすべて一致する（V1-6 25、V2-6 117、V3-6 132、V4-5 700、`sharing-work-10` 4,100）。V4-6 は before が予算を使い切るので予測が出ず、after は 137×6+15 = 837。`predict_cells.py` は 303 セルと単体の 10 セルで after の work と一致し、141 セル（深さの拒否・予算・並列）は予測を出さない。3 つの self-test は失敗 0。
- oracle-after の rtlc を scratch の tree で build し直し、通った。

## 4 経路と before / after

474 入力 × v1・v2 × 4 経路で、側ごとに 3,684 セルを流した（`before`・`after`・`oracle`・`oracle-after`）。before の 4 経路の応答は、主候補の評価で取ったもの（binary の sha256 が同じ）を使った。ほかの 3 側は取り直した。応答は、probe だけを除いた byte で比べた。

- compile の応答の `program` の text 差 0、IR の sha256 差 0、compile の失敗の文言差 0（失敗セル 1,484）。
- v1: before と after・oracle・oracle-after の応答差 0（746 セル × 3）。
- hit が 0 で予算も尽きない v2（1,280 セル）: `oracle` の応答は before と byte 一致。after は work 以外が byte 一致。work が違うのは 56 セルで、どれも before 以下、oracle の予測と一致する。work の合計は 9,855,088（before）に対して 5,100,356（after）。主候補では 100 セルだった差が、引数だけの記録では 56 セルに減る。
- 深さの拒否に当たる要求（73 セル）: after の応答が `0121-oracle-after` の `published` と byte 一致する（73 / 73）。`0121-oracle` の `published` は before の実応答と byte 一致する（73 / 73）。うち 12 セルは before から変わる。
- 予算が尽きた before のセル: 閉じた式から決めた期待値に after が一致する（84 / 84）。V1 は 22・26・30・31・83・84、V2 は 8・10・11・12・41、V4 は 4・5・6・25 が complete で式の work、V3 は 22・26・30・31・35・36 が `bounded / work 1000000`（2^(N+1)+4 が上限を超える）。`sharing-work-60` は before も after も `bounded / work`、`parallel-layers-14` は complete・32 状態・64 生成・work 1,494、V3 の値の綴り（`layers-val V3 31 / 36`）は before も after も `bounded / work`。
- 評価の道具の補正（補正 0010）: 閉じた式の確認が、上限を超える V3 の 24 エントリ（6 セル × 4 経路）を MISMATCH と判定していた。式が 1,000,000 を超えるセルでは `bounded / work 1000000` を期待するよう直した。結果を見た後の直しで、plan の式と上限だけから導いた。直した後は MISMATCH 0（84 / 84 が ok）。
- native と Wasm の応答は、before と after のどちらも 1,842 組で差 0。`oracle-after` の応答は、hit が 0 のセルで after と byte 一致する（2,136 組）。
- 解釈できない 1 セル `recursion-loop v2 rust-wasm` は、主候補の評価と同じ。観測用の複製が再帰の 128 を 4,096 に上げ、Wasm の host の stack が先に尽きるため、応答が返らない。複製の限界で、製品の差ではない。
- call-depth の上書きの 2 セル: `recursion-sum-200` は `bounded / evaluation`・work 163、`recursion-from-hop-38` は complete・3 状態・4 生成・work 550。どちらも新しい `oracle-after` の `published` と after の応答に一致し、`tests/call-depth/contract-test.ts` の上書きの値と同じ（`just safety-test` が通る）。

v1 の IR は層の数に対して指数的に大きくなるため、4 経路の v1 は plan の N より小さい N で止めた（deviation の 1。省いた入力は `runs/0121-audit/paths/v1-skipped.txt`）。

## 境界の sweep

`maxStates` 100 で native を 1 セルずつ流し、各セルの最大 RSS を `/usr/bin/time -l` で記録した（129 セル、timeout と rss-cap は 0 件、RSS は 3〜6 MiB）。before の 43 セルは主候補の評価で取ったものを使った（binary が同じ）。

- 掃引 A（`maxWork` 4,294,967,295）の after はすべて閉じた式に一致する: V1 N=31 は work 100（3N+7）、V2 N=12 は 219（17N+15）、V3 N=30 は 2,147,483,652（2^(N+1)+4）、V3 N=31 は `bounded / work` の 4,294,967,295、V4 N=6 は 837（137N+15）。
- 掃引 B（`maxWork` 1,000,000）: after は V1 N=83・84（256・259）、V2 N=41（712）、V4 N=25（3,440）を complete で受理し、V3 N=35・36 は `bounded / work 1000000` になる。拒否のセル（V1 N=85、V2 N=42、V4 N=26）は before と after が同じ型付きの拒否（256）を返す。V4 の最初の拒否の N は 26 で、主候補の評価と同じ。
- `oracle` 側の掃引は before と同じ結果（B はすべて `bounded / work`）。

## TLC との比較

固定 TLC（TLC 2.19 rev 5a47802）を `-Xmx256m -Xss8m -workers 1` で 1 つずつ流した。入力は V1（2・22・31・84）・V2（2・8・12・41）・V3 の原文の綴り（2・14・18）・V3 の値の綴り（2・18・31・36）・V4（2・5・6・25）・P・9 つの除外の入力・nesting の再帰の 8 入力で、37 件すべて complete。状態数と生成数は主候補の評価の結果と一致する。

- V3 の原文の綴り（2・14・18）と V4（2・5・6・25）は、期待値が変わったセルで、after の rtlc は complete・1 状態・2 生成で TLC と一致する。work は V3 が 12・32,772・524,292、V4 が 289・700・837・3,440。
- 食い違い（判定が分かれた入力）は 4 セル: `layers-val V3 31` と `36` の rust-native と ts-native。rtlc は `bounded / work 1000000`、TLC は complete・1 状態・2 生成。V3 の値の綴りは候補 1 でも指数のままなので、これは plan が「残るもの」と書いた予算の差で、意味の食い違いではない。
- ほかの判定: 27 件が complete で一致、8 件は TS frontend の compile 拒否（before と同じ）。
- `sharing-work-k` の TLC は、R9 の TS test（`operator-sharing-test`、970 件）が `sharing-work-60` で確かめる。k = 2・3・8 の TLC 単独の実行はしていない（rtlc の test と掃引は式と一致）。

## 並列

保留（再開後）。rtlc の test の P・P2・R10・R10b・D8 と、予算が尽きる並列の 20 回の標本を取り直す。

## stack・Wasm・CLI・Go

保留（再開後）。stack の harness、Wasm の上端（5 つの host）、CLI（wasm32-wasip1）、Go（wazero）を、候補 1 の after で取り直す。

## 故障版

保留（再開後）。候補 1 では、引数のない call の記録を壊す故障版は対象がなくなった。

| 故障版                                                                                                   | 候補 1 での扱い                                                                                                                                                                                                                               |
| -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F-key-locals・F-key-old・F-key-captures・F-rekey-evaluating                                              | 対象外。call の記録の key と再記録の規則を壊す変更で、その箇所が実装から消えた。plan も X7・X8・X8b を採用条件から外している                                                                                                                  |
| F-flat・F-flat-top                                                                                       | 対象外（定義のまま）。主候補の `safety_lazy.rs` の写しに差し替える故障版で、その写しは `CallTable` と `call_records` を持ち、候補 1 の tree では build できない。候補 1 の平らさの規則（`Lazy` を記録しない）を壊す故障版は、作り直せば流せる |
| F-prime                                                                                                  | 一部対象外。引数の側の prime の除外（1 つ目の編集）は流せる。引数のない call 側の編集（2 つ目）は対象外なので、1 つ目だけの版にして流す                                                                                                       |
| F-enabled・F-enabled-read・F-next・F-flag-restore・F-forward-skip・F-cap・F-cap-65・F-cap-63・F-temporal | 流せる（再開後に流す）。F-forward-skip は plan の記述（hop を飛ばす）でなく「転送の hop の課金を外す」近似のまま                                                                                                                              |
| F-none                                                                                                   | 基準（再開後に流す）                                                                                                                                                                                                                          |

`F-resolve-at-creation` は主候補の評価でも実装しておらず、今回も流さない。

## 性能

0063 と同じ条件（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before）で kernel を流した。24 関数（元の 14 関数と v2 の 5 セル × 2 worker のうち `v2-hit`・`v2-call-miss`・`v2-call-rekey`・`v2-forward`・`v2-no-repeat`）。bench の source は変えていない。before の binary と bench の source の hash は主候補の評価と同じ（binary `6b57cc85…`、bench `2c98a88b…`）。after の binary は候補 1 のもの（`3fcdb2b3…`）で、bench の source の hash は before と一致する。v2 の 5 セルの入力（`inputs.json`、sha256 `6c135114…`）は、compile の結果が候補 1 の変更で変わらないため、主候補の評価のものを使った。

host は共有で、load average は測定の開始時に 5.1 / 10.9 / 12.4、終了時に 14.2 / 11.9 / 12.5 だった（再確認の間は 1 分平均で 10〜17）。主候補の評価の測定（5.7 / 4.9 / 4.0）より重く、測定値は雑音が大きい。

| 関数                         | after / before（初回）                                                                                        | ABBA の再確認                                                                                                                   |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| 元の 14 関数                 | 0.906〜1.076（最大は `values/intern-existing-functions` 1.076）。ただし `search/parallel-channels/8` が 1.312 | `search/parallel-channels` は 0.921（1 worker）と 0.912（8 worker）で再現せず。雑音（初回の after の 1 つの sample が 10.2 ms） |
| `v2-hit`（V1 N=10）          | 0.062（1 worker）、0.077（8 worker）                                                                          |                                                                                                                                 |
| `v2-forward`、`v2-no-repeat` | 0.825〜0.862                                                                                                  |                                                                                                                                 |
| `v2-call-rekey`              | 0.894（1 worker）、1.028（8 worker）                                                                          | 1.018、1.014                                                                                                                    |
| `v2-call-miss`               | 1.174（1 worker）、1.111（8 worker）                                                                          | 1.154 / 1.110、1.127 / 1.160、1.190 / 1.175（1 worker / 8 worker。3 回）                                                        |

`v2-call-miss` の後退は、初回と ABBA の再確認 3 回の合計 4 回で、1 worker は 1.13〜1.19、8 worker は 1.11〜1.18 と再現した。主候補の 3.05（1 worker）・2.70（8 worker）からは大きく下がったが、10% を下回っていない。plan の規則（候補 1 の採用条件）は、この関数と `v2-call-rekey` を対象から外すので、採用条件は満たす。しかし後退が残ることは事実として記録する。引数のない call の記録は消えたので、原因は call の記録ではなく、frame を `Rc` の handle にしたこと（呼び出しごとに確保が 1 つ増える。plan が見積もっていた費用）の可能性が高い。確かめていない。この後退に合わせた実装の調整はしていない。

`size_of`（`EvalContext`・`Argument`・`CallFrame`）は保留（再開後に測る）。

## 既存の suite と recipe

| 内容                                                                                                  | 結果                                                                                                                                                                     |
| ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `just safety-build`                                                                                   | 終了コード 0                                                                                                                                                             |
| `just safety-test`                                                                                    | 終了コード 0。2,068 件が通る（失敗 0）。`tests/call-depth/contract-test` の `recursion-sum-200`・`recursion-from-hop-38` の上書きを含む                                  |
| R9 の TS test（`dist/tests/tlc-differential/operator-sharing-test.js`）                               | 970 件が通る                                                                                                                                                             |
| `just wasm-test`                                                                                      | 終了コード 0。host の node:test 24 件が通り、vitest の wasm project も通る                                                                                               |
| `just portable-test`                                                                                  | 終了コード 0。cargo の 787 件と node:test の 3・22・9 件が通る                                                                                                           |
| `just go-test`                                                                                        | 終了コード 0                                                                                                                                                             |
| `just check`                                                                                          | 終了コード 1。`vp check` の整形の指摘は plan の md（この時点では未追跡で、commit のときに加える）とこの note だけだった。この note は整形した。plan の md は触っていない |
| `just quint-test`                                                                                     | 保留（再開後）                                                                                                                                                           |
| `just safety-eval`・`safety-replay`・`safety-tlc`                                                     | 保留（再開後）                                                                                                                                                           |
| `just rtlc-test`・`compiler-test`・release の test・`runtime-test`・`support-check`                   | 保留（再開後）                                                                                                                                                           |
| `just test`・型検査・wasm の vitest・`just evaluate`・`replay-evaluation`・`eval-loop`・`replay-loop` | 保留（再開後）                                                                                                                                                           |
| `just evaluator-corpus`・`temporal-parity`・`tlc-diff-test`・`tlc-diff`                               | 保留（再開後。corpus の after の freeze を取り直す）                                                                                                                     |
| `just browser`・`just mutation`                                                                       | 保留（再開後）                                                                                                                                                           |
| `just support-plan`                                                                                   | 保留。主候補の評価では基点の tree でも同じ（`rtlc-implementation-12` の `excerpt-budget`、既存の問題）だった                                                             |

## 未達・未測定（ここまで）

- **後退が残る（採用条件の対象外）**: `v2-call-miss` の 1.11〜1.19（上の「性能」）。
- **予算の差（4 セル）**: `layers-val V3 31 / 36` は rtlc が `bounded / work 1000000`、TLC は complete。V3 の値の綴りと `sharing-work-60` は指数のまま残る（plan の「残るもの」）。V4 は線形になるが係数は 137。
- **未達**: `just check` の整形（plan の md。この時点では未追跡で、commit のときに加える）。
- **保留（再開後に流す）**: 並列、stack、Wasm、CLI、Go、`size_of`、故障版（流せるもの）、memo の複製、残りの suite と recipe、corpus 系、`just mutation`。
- **未測定（主候補の評価から引き継ぐ）**: v1 の 4 経路のうち省いた 27 入力、D1〜D4・D8 の TLA+ 版との TLC の照合、`F-resolve-at-creation`、`evaluator-corpus` と `temporal-parity` の raw の byte の比較、Jev の比較、「手元のモデル」、`just portable-browser` と `just runtime-browser`。

## plan からの逸脱

1. 4 経路の v1 を、V1・V3 は N ≤ 14、V2 は N ≤ 6、V4 は N ≤ 3 に限った（plan は 22・8・5）。理由は v1 の IR の大きさ（N = 22 で 335 MB、V4 N = 4 で RSS 5 GB）。
2. 4 経路の run は、4 GiB の RSS の上限を守るため、側ごとに 6 つの process に分けた。
3. 観測用の複製の `published` を product の直列化にした。frozen の file が変わった（補正 0009）。
4. 掃引は、1 セルを 1 つの command にして `/usr/bin/time -l` の wrapper を通した。
5. TLC は、手で組んだ IR の D1〜D4・D8 を TLA+ にしなかった。除外の入力（x-*）は plan の綴りで書かれた Rust の test の source を使った。
6. Criterion の v2 の 5 セルは `benchmarks.rs` を変えずに入力 JSON として足した。
7. 閉じた式の確認（`analyze-0121.ts`）を、結果を見た後に直した（補正 0010）。
8. Criterion は、host が共有で重い間に取った。`search/parallel-channels/8` の外れ値は再確認で消えたが、`v2-call-miss` の後退は残った。
9. 評価の途中で消えた失敗の行と、台帳の行の扱いは、主候補の評価の記録に同じ。

## 評価で見つけた点

- 評価者の側で見つけた product の欠陥は、ここまでの範囲ではない。
- 評価の道具の側で、閉じた式の確認が、上限を超える V3 のセルを誤って MISMATCH と判定していた（補正 0010）。
- Criterion の bench の binary は、新しい cargo では `target/release/build/.../out` に出て、`deps/` に古い binary が残る。freeze が `deps/` を読むので、古い binary を掴んだ（binary の hash の違いで気づいて直した）。

## r7 の評価（plan r7、上限 256、空の frame は bindings を確保しない）

この節は r7 の評価の記録で、上の r5 の評価（上限 64）は書き換えない。r7 の after は、基点 `39f7fbfb5`（main。#127 の merge 後）の上に重ねた未 commit の実装、before は同じ commit の clean な archive。r5 の評価の before（`0087a7ac4`）とは基点が違う（`temporal.rs`・`idealis-core`・`rtla-compiler` が変わっている）ため、r5 の before の側の run は引き継がず、before の側を取り直した。実行の記録は run `0121-r7-audit`。

### 性能（Criterion。採否を決める測定）

0063 と同じ条件（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before）。bench の source の sha256 は before・after・r5 相当の after で一致（`2c98a88b…`）。入力 `inputs.json`（sha256 `ce3de7fc…`、v2 の 7 セルを足したもの）は 3 つの tree に同じものを置いた。28 関数（元の 14 関数と、v2 の 7 セルを 1・8 worker で）。

host の load average（1 / 5 / 15 分）は、初回の開始時 3.59 / 12.22 / 9.98、終了時 2.99 / 7.34 / 8.35。開始の前に、新しい tree を OS のファイル index が処理して load が 20 まで上がったので、1 分平均が 4 を下回るまで待った。再確認の load は 1 分平均 1.8〜3.4。

| 関数                               | before (µs) | after (µs) | after / before | 10% 以上 |
| ---------------------------------- | ----------: | ---------: | -------------: | -------- |
| `membership/function-cube`         |      1395.2 |     1418.2 |          1.016 | いいえ   |
| `membership/parallel-channels`     |       810.6 |      825.3 |          1.018 | いいえ   |
| `search/counter-product/1`         |      9127.6 |     9382.0 |          1.028 | いいえ   |
| `search/counter-product/8`         |      9138.8 |     9371.6 |          1.025 | いいえ   |
| `search/function-cube/1`           |      5251.9 |     5391.5 |          1.027 | いいえ   |
| `search/function-cube/8`           |      5088.5 |     5330.6 |          1.048 | いいえ   |
| `search/linear-ring/1`             |       952.1 |      990.2 |          1.040 | いいえ   |
| `search/linear-ring/8`             |       951.2 |      988.4 |          1.039 | いいえ   |
| `search/parallel-channels/1`       |      9816.8 |     9899.6 |          1.008 | いいえ   |
| `search/parallel-channels/8`       |      5775.6 |     5666.9 |          0.981 | いいえ   |
| `search/v2-call-miss/1`            |       534.6 |      496.6 |          0.929 | いいえ   |
| `search/v2-call-miss/8`            |       647.1 |      607.4 |          0.939 | いいえ   |
| `search/v2-call-rekey/1`           |      2423.9 |     2499.1 |          1.031 | いいえ   |
| `search/v2-call-rekey/8`           |      2588.7 |     2639.5 |          1.020 | いいえ   |
| `search/v2-forward/1`              |        93.3 |       90.8 |          0.973 | いいえ   |
| `search/v2-forward/8`              |        94.7 |       90.7 |          0.958 | いいえ   |
| `search/v2-hit/1`                  |      5415.8 |      360.1 |          0.066 | いいえ   |
| `search/v2-hit/8`                  |      5547.6 |      465.3 |          0.084 | いいえ   |
| `search/v2-large-argument-paid/1`  |       103.0 |      149.8 |          1.454 | はい     |
| `search/v2-large-argument-paid/8`  |       103.7 |      151.8 |          1.464 | はい     |
| `search/v2-large-argument/1`       |        98.5 |      121.9 |          1.238 | はい     |
| `search/v2-large-argument/8`       |        98.8 |      124.3 |          1.258 | はい     |
| `search/v2-no-repeat/1`            |       116.6 |      111.1 |          0.953 | いいえ   |
| `search/v2-no-repeat/8`            |       117.0 |      111.0 |          0.949 | いいえ   |
| `values/except-function`           |       370.5 |      375.7 |          1.014 | いいえ   |
| `values/except-record`             |      3646.3 |     3687.0 |          1.011 | いいえ   |
| `values/intern-existing-functions` |       315.9 |      321.8 |          1.019 | いいえ   |
| `values/intern-new-functions`      |       367.3 |      373.2 |          1.016 | いいえ   |

10% 以上の後退が出た 4 セルを、同条件の ABBA で 2 回再確認した（after / before）。

| セル                              |  初回 | 再確認 1 | 再確認 2 |
| --------------------------------- | ----: | -------: | -------: |
| `search/v2-large-argument/1`      | 1.238 |    1.237 |    1.206 |
| `search/v2-large-argument/8`      | 1.258 |    1.237 |    1.216 |
| `search/v2-large-argument-paid/1` | 1.454 |    1.408 |    1.392 |
| `search/v2-large-argument-paid/8` | 1.464 |    1.409 |    1.396 |

r5 相当の after（上限 64、frame は常に bindings を確保する形。現在の基点に、r7 の 2 つの変更だけを戻した scratch の tree。r5 の評価の after そのものではない）との比較。上の after は r7 の after。

| セル                              | r7 の after / r5 相当の after | r5 相当の after / before |
| --------------------------------- | ----------------------------: | -----------------------: |
| `search/v2-large-argument/1`      |                         1.148 |                    1.074 |
| `search/v2-large-argument/8`      |                         1.142 |                    1.087 |
| `search/v2-large-argument-paid/1` |                         1.252 |                    1.124 |
| `search/v2-large-argument-paid/8` |                         1.257 |                    1.143 |

- 元の 14 関数は、最大が `search/function-cube/8` の 1.048 で、10% 以上の後退はない。
- `v2-call-miss` は 0.929（1 worker）と 0.939（8 worker）で、r5 の 1.11〜1.19 の後退は消えた。空の frame で `Rc` の bindings を確保しない変更が効いたと読めるが、確保の回数での確認（下の「仕組みの確認」）が済むまでは見込みとして扱う。
- `v2-call-rekey` は 1.031・1.020。`v2-hit` 0.066・0.084、`v2-forward` 0.973・0.958、`v2-no-repeat` 0.953・0.949。
- **`v2-large-argument` は 1.21〜1.26、`v2-large-argument-paid` は 1.39〜1.46 で、後退が ABBA の再確認でも再現した。** plan の規則は、再現する 10% 以上の後退を残したまま採用しない。plan は、この 2 セルで後退が再現したときの代わりとして (d) の形（登録のときに節の数を持たせる）を決めている。この評価では (d) を実装していない（依頼の範囲外）。したがって、**(d) の分岐が発動した**。(d) で測り直したあとも後退が再現した場合の「保留」は、(d) を実装していないので、まだ判定できない。
- r5 相当の after との比較では、r7 の after は `v2-large-argument` で 1.14〜1.15 倍、`v2-large-argument-paid` で 1.25〜1.26 倍遅い。上限を 64 から 256 に上げた分の費用（257 節まで数える）に当たる。before に対する r5 相当の after の後退は 1.07〜1.14 で、`v2-large-argument-paid` は 10% を超える。

### r7 の判断（評価者の見立て。採否は orchestrator が決める）

**この評価は、採用条件の「性能」を満たしていない。** `v2-large-argument` と `v2-large-argument-paid` の 10% 以上の後退が、ABBA の再確認でも再現した。plan がこの場合に決めている (d) の分岐は、依頼により実装していない。したがって (d) の測り直しも、(d) の後の「保留」の判定もしていない。ほかの条件は、下の表のとおり満たした（一部は「流せなかった」ものとして残す）。

| 条件（plan r7）                         | 結果                                       | 根拠                                                                                                                                                                                                                                   |
| --------------------------------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Red と対照（R1〜R11a、D、X1〜X13b）     | 満たした（X5・X5b の故障版は流せていない） | frozen の test は debug と release の両方で通る（下の「recipe」）。故障版は下の「故障版」                                                                                                                                              |
| 式（V1〜V4・`sharing-work-k`・P・R11a） | 満たした                                   | 掃引 A・B の after の 43 セルが閉じた式と一致（`0121-r7-audit/sweep/check.txt`）。R11a は 299                                                                                                                                          |
| TLC                                     | 満たした（4 セルは予算の差）               | 固定 TLC 37 入力が complete。判定が分かれるのは `layers-val V3 31 / 36` の rust-native・ts-native 4 セルだけ（V3 の値の綴りは指数のまま。plan の「残るもの」）                                                                         |
| 差                                      | 満たした                                   | 474 入力 × v1・v2 × 4 経路（側ごと 3,684 セル）。IR・v1・oracle の忠実性・oracle-after・native と Wasm の差は 0。work だけが違うのは 56 セル（9,855,088 → 5,100,356）。深さの拒否 73 セルは `oracle-after` の `published` と byte 一致 |
| 並列と経路                              | 満たした                                   | 下の「並列」。native と Wasm は 1,842 組で差 0                                                                                                                                                                                         |
| 測定                                    | 満たした                                   | stack・Wasm・X12・X13・X13b（下）                                                                                                                                                                                                      |
| **性能**                                | **満たしていない**                         | `v2-large-argument` 1.21〜1.26、`v2-large-argument-paid` 1.39〜1.46（上）。**(d) の分岐が発動した（未実施）**                                                                                                                          |
| `v2-call-miss`・`v2-call-rekey`         | 満たした                                   | 0.929 / 0.939 と 1.031 / 1.020。空の frame の bindings をやめて、後退が消えた                                                                                                                                                          |
| 保留の行（r5）                          | 下の「r5 で保留だった行」                  |                                                                                                                                                                                                                                        |

plan の r7 の仮説との照合:

1. 合成の入力の予測は変わらない: 満たした。r7 の after の応答は、r5 の候補 1 の after と、3,684 セルのすべてで byte 単位で一致した（probe を除く全 field。`0121-r7-audit/paths/carry-forward-comparison.txt`）。
2. 境界の対照: R11a は work 299、X12・X13・X13b は frozen の test が通る。故障版 `F-cap-257`・`F-cap-255`・`F-composite-self` は X12b・X12c を落とし、`F-cap` は X12・X13・X13b を落とす。
3. memo の複製: どの k でも complete。記録した候補の最大は段 6 の 253 節。拒否は段 7〜k の合計 21 件（k = 12）で、拒否した候補の写しは 0。copy-first と partial-copy は k ≥ 7 で失敗する。
4. 手元のモデル: 観測用の build の上限 256 の結果を、すべて再現した（下）。
5. 性能: `v2-call-miss` の仮説（後退が消える）は当たり、`v2-large-argument`・`v2-large-argument-paid` の仮説（後退が出る）も当たった。
6. stack: 満たした（下）。

### r7 の観測用の複製

- 4 つの build（`0121-oracle`・`0121-oracle-after`・before・after）は、基点 `39f7fbfb5` の上に作り直した。frozen の `oracle-0121.patch` は、基点が変わったために `temporal.rs` の 1 hunk だけ当たらない（基点で原子の評価が `evaluate_atom` に移った）。`NoReuse::enter()` の 1 行を `evaluate_atom` の先頭に手で置いた scratch の複製を使い、frozen の patch の file は変えていない。再生成した patch（`oracle/oracle-0121.rebased.patch`）と frozen の patch の違いは、この 1 行の位置だけ。`oracle-0121-after.patch` は、そのまま当たった。
- 自己検査（`0121-oracle` の `published` と before の実応答）: cells 692（hit 4）・deep 60（hit 40）・parallel 3（hit 2）・unit 31（hit 18）で問題 0。
- 予測の比較: 303 セル（比較できないもの 141、compile の拒否 248）と unit の 10 セルで問題 0。V1〜V4・`sharing-work-k` の 34 セルは、予測・式・after の work が一致する。3 つの self-test は失敗 0。

### r7 の引き継ぎ

plan の引き継ぎの規則（build の同一性を条件にする）は使わず、r5 の行はすべて r7 の基点で測り直した。理由: 基点が `0087a7ac4` から `39f7fbfb5` に変わり、before の bench の binary の sha256 が違う（r5 `6b57cc85…`、r7 `9a55a343…`）。ただし参考として、r7 の before と after の 474 入力 × v1・v2 × 4 経路の応答（probe を除く全 field）を、r5 の評価の同じ側と比べた。before も after も、3,684 セルで差 0 だった。引き継ぎの分類に使う「観測の build（記録の候補の節の数の最大を出すもの）」は、測り直したので作っていない。

### r7 の 4 経路と before / after

- compile の応答の text 差 0、IR の差 0、v1（746 セル）の差 0、`0121-oracle` の応答は before と byte 一致（1,280 セル）、`0121-oracle-after` は after と byte 一致（2,136 組）、native と Wasm は 1,842 組で差 0。
- work が違う 56 セルは、すべて before 以下で、oracle の予測と一致する（work の合計 9,855,088 → 5,100,356）。work 以外の差は 0。
- 深さの拒否に当たる要求 73 セル: after の応答は `0121-oracle-after` の `published` と byte 一致（73 / 73）。うち 12 セルは before から変わる。`0121-oracle` の `published` は before の実応答と 73 / 73 で一致する。
- 予算が尽きた before のセル 84（21 × 4 経路）: 閉じた式から決めた期待値に after が一致する（84 / 84）。
- 解釈できない 1 セル `recursion-loop v2 rust-wasm` は r5 と同じ（観測用の複製が再帰の 128 を 4,096 に上げ、Wasm の host の stack が先に尽きる）。

### r7 の境界の sweep（RSS つき）

129 セル（before・after・oracle の各 43）を 1 つずつ流した。timeout と rss-cap は 0 件。最大 RSS は before 5.2 MiB、after 5.3 MiB、oracle 5.3 MiB。after の work は閉じた式と全セルで一致し（掃引 A の 34 セル、掃引 B の 9 セル。B のうち拒否の 3 セルは before と同じ型付きの拒否）、r5 の候補 1 の work と同じ。V1 N = 85、V2 N = 42、V4 N = 26 は before も after も 256 で型付きの拒否を返す。`oracle` は 256 を 4,096 に上げているので、この 3 セルだけ before と違う（`bounded / work`）。

### r7 の TLC

固定 TLC（v1.7.4、jar の sha256 `936a2620…`。jar は取り直したが sha256 は r5 と同じ）を `-Xmx256m -Xss8m -workers 1` で 1 つずつ流した。37 入力のすべてが complete で、timeout は 0 件。rust-native の after は 37 入力を TLC と照合し、35 が一致、2 が予算の差（`layers-val V3 31 / 36`）。ts-native は 8 が compile の拒否（before と同じ）、27 が一致、2 が予算の差。

### r7 の並列

- native の `check-safety-parallel` の標本（20 回、worker 2・8）。before: P は 700 と 1,494 で `bounded / work`、1,100,000 で complete（work 1,016,372）。after: P は 1,494 と 1,100,000 のどちらでも 20 / 20 が complete・32 状態・64 生成・work 1,494。700 では 20 / 20 が `bounded / work`（worker 2 と 8 のどちらも）。R10b（worker 2）は 20,000 で 20 / 20 が complete・work 146（before は 178）、129 と 100 では `bounded / work`。
- 「許す差」の 3 の規則: どの回の公開の結果も、`bounded / work` か、予算を十分にした after の結果（complete・32 状態・64 生成・work 1,494）のどちらかだった。P の worker ごとの work の期待値は frozen の test（P・P2・R10・R10b・D8）が検査し、debug と release で通る。
- before の標本にも同じ規則を当てた。before の公開の結果も、`bounded / work` か十分な予算の結果のどちらかだった。

### r7 の stack・Wasm・CLI・Go

- stack（`evals/experiments/call-depth/stack-harness`、0120 の `boundaries-255.json` の大きさ、57 セル）: after の最小の stack は release が最大 292 KiB（1,024 KiB 以下）、debug が最大 2,372 KiB（6,144 KiB 以下）。before と after の参照の出力は、共通の 55 セルで同じ。深い記録の hit（`record-hit` 249 は complete・work 1,612、250 は型付きの nesting の拒否）は release 100 KiB、debug 1,748 / 1,716 KiB。
- Wasm の上端（Node の既定・`--liftoff-only`・`--no-liftoff`、Chromium の main thread と dedicated Worker）: `0121-oracle-after` の上端の深さは最小 751（Worker の `update`）で、512 以上の条件を満たす。after は 5 つの host のすべてで、受理の最大の大きさを complete で受理し、次の大きさを型付きで拒否した（`RuntimeError`・`RangeError` は 0 件）。`record-hit` は最大 249 を受理し、250 を型付きで拒否する。サマリの script は、境界の表に `record-hit` がないので、この 5 セルを「問題」と数える。実際は受理 249・次の拒否が型付きで、条件を満たす。
- CLI（wasm32-wasip1。v1 しか出さない）: hop 16・operator 17 までが complete で、次は `nesting exceeds 40` の拒否。r5 の結果と同じ。
- Go（wazero v1.12.0）: after は V1 31 が work 100、V4 5 が 700、V2 12 が 219、V3 31 が `bounded / work`（4,294,967,295）。before は V1 31 が `bounded / work`、V4 5 が 416,352,825。

### r7 の測定（X12・X13・X13b・R11a。frozen の test に表示だけを足した scratch の写しで測った）

| 項目                                     | release               | debug   | 上限                               |
| ---------------------------------------- | --------------------- | ------- | ---------------------------------- |
| R11a の work                             | 299                   | 299     | 299                                |
| X12 の peak                              | 1,014,530 B           | 同じ    | 3,434,496 B                        |
| X12 の確保の回数                         | 17,007                | 同じ    | 384,167（A_b 2,167 + 382 × 1,000） |
| X12 の wall time                         | 0.52 ms               | 3.8 ms  | 1 秒                               |
| X13 の peak                              | 26,726 B              | 同じ    | 3,434,496 B                        |
| X13 の確保の回数                         | 2,376                 | 同じ    | 384,279（A_b 2,279 + 382 × 1,000） |
| X13 の wall time                         | 0.10 ms               | 0.93 ms | 1 秒                               |
| X13b の work                             | 65,607                | 同じ    | 65,577〜100,000                    |
| X13b の wall time                        | 0.74 秒               | 7.7 秒  | 300 秒                             |
| X13b の確保の回数・peak                  | 1,115,566・27,926 B   | 同じ    | 記録のみ                           |
| X13b の `total`・`comparable` の呼び出し | 83,902,470・4,210,690 | 同じ    | (d + 3)·n = 96,468,923             |

X13b の呼び出しの数は、`memo-copy-0121` と同じ方法（scratch の写しにだけカウンタを足す）で数えた。この build が frozen の test の判定（complete・1 状態・2 生成・work の範囲）を満たすことは確かめたが、応答そのものの byte の一致は取っていない。2 つの呼び出しの合計は 88,113,160 で、上限 96,468,923 以下。

`F-cap` の感度（debug）: X12 の peak が 71,331,302 B（上限の約 20.8 倍）、確保の回数が X12 で 1,082,910、X13 で 1,050,318 で、どちらも上限（384,167 / 384,279）を超える。X13 の wall time は 7.8 秒。X12・X13 ともに `bounded / work` ではなく complete を返す。

`size_of`（debug の lib test。最初は shared の target dir で before の binary を再利用してしまったので、tree ごとの target dir で取り直した。最初の 3 行は無効）:

| 型            | before | after（r7） | r5 相当の after |
| ------------- | -----: | ----------: | --------------: |
| `EvalContext` |     72 |          72 |              72 |
| `Argument`    |     48 |         112 |             112 |
| `CallFrame`   |     48 |           8 |               8 |

### r7 の故障版

`F-none` が基準（lib 185・rtlc の統合 test 8・compiler の test 83 が通る）。debug で流した。

| 故障版                                                                      | 結果                                                                                                                                                               |
| --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `F-prime`（引数の側の 1 つ目の編集だけ。引数のない call 側は候補 1 に無い） | lib の `v2_prime_reads_never_reuse_a_value_recorded_outside_prime`、compiler の `shared_value_exclusions_keep_the_meaning_of_the_specification` が値の不一致で失敗 |
| `F-enabled`                                                                 | lib の `v2_enabled_branch_reads_never_reuse_the_value_recorded_outside` が失敗                                                                                     |
| `F-enabled-read`・`F-next`・`F-flag-restore`                                | compiler の `shared_value_exclusions_keep_the_meaning_of_the_specification` が失敗                                                                                 |
| `F-forward-skip`（frozen の近似。転送の hop の課金を外す）                  | lib の 14 test、compiler の 4 test が失敗                                                                                                                          |
| `F-cap-257`                                                                 | lib の X12b（`v2_value_size_cap_sits_between_256_and_257_nodes`）と X12c が失敗                                                                                    |
| `F-cap-255`                                                                 | 同じ 2 つが失敗                                                                                                                                                    |
| `F-composite-self`                                                          | X12c（`v2_function_view_size_cap_sits_between_256_and_257_nodes`）だけが失敗                                                                                       |
| `F-cap`（100,000）                                                          | lib の X12b・X12c、rtlc の X12・X13（peak と確保の回数と wall time）・X13b が失敗。X12 の `F-cap` の work は 339、X13 は 359                                       |
| `F-temporal`                                                                | rtlc の `temporal_atoms_read_the_state_they_are_evaluated_in` が失敗                                                                                               |

故障版は、対象のテストを値・判定・work・確保の回数のどれかの不一致で失敗させた（abort や panic ではない）。

流していない故障版:

- `F-flat`・`F-flat-top`（X5・X5b）: 候補 1 の記録は `FlatFunction` に `Lazy` の節がない。この故障版は、記録の格納の形を足さないと作れず、主候補の `safety_lazy.rs` の写し（`faults.py` の元）は候補 1 の tree で build できない。作っていない。
- `F-key-locals`・`F-key-old`・`F-key-captures`・`F-rekey-evaluating`（X7・X8・X8b）: plan が候補 1 で採用条件から外した。
- `F-resolve-at-creation`: r5 でも実装していない。

`memo-copy-0121`（r7 は上限 256）: observe は成功（上の仮説 3）。`copy-first`・`partial-copy`・`keys-uncounted`・`temp-keys` は、k ≥ 7 で意図した理由（拒否した候補を写す、または計数を欠く）で失敗する。

### r7 の recipe と suite

`NPM_CONFIG_USERCONFIG=/dev/null` を付けて流した（pnpm の user 設定の token helper が失敗するため）。`just go-test` は Go 1.25.14 と `GOFLAGS=-buildvcs=false` で流した。1 つずつ、4 GiB の RSS の watchdog の下で流した。

| 内容                                                                                | 終了コード         | 結果                                                                                                                     |
| ----------------------------------------------------------------------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| `just rtlc-test`                                                                    | 0                  | lib 185・統合 test が通る                                                                                                |
| `just compiler-test`                                                                | 0                  |                                                                                                                          |
| release の rtlc 4 test・rtla-compiler 2 test・rtlc の lib                           | 0                  | 18・58 を含めて全部通る                                                                                                  |
| `just runtime-build` / `runtime-test`                                               | 0 / 0              |                                                                                                                          |
| `just support-check`                                                                | 0                  |                                                                                                                          |
| `just support-plan`                                                                 | 3                  | 基点の clean な tree でも同じ（`rtlc-implementation-12` の `excerpt-budget`）。この変更で起きた問題ではない              |
| `just safety-build`                                                                 | 0                  |                                                                                                                          |
| `just safety-test`                                                                  | 0                  | 2,072 件が通る                                                                                                           |
| R9 の TS test（`operator-sharing-test`）                                            | 0                  | 970 件が通る                                                                                                             |
| `just wasm-test`                                                                    | 0                  | 24 件                                                                                                                    |
| `just portable-test`                                                                | 0                  |                                                                                                                          |
| `just go-test`                                                                      | 0                  |                                                                                                                          |
| `just quint-test`                                                                   | 0                  | 38 件                                                                                                                    |
| `just safety-eval` / `safety-replay` / `safety-tlc`                                 | 0 / 0 / 0          | 10 件の保存した TLA プログラムを再現。TLC の照合は 32 件が complete                                                      |
| 型検査・`just test`・wasm の vitest                                                 | 0・0・0            | `just test` は 79 件                                                                                                     |
| `just evaluate` / `replay-evaluation`                                               | 0 / 0              | 6 つの schedule を再現                                                                                                   |
| `just eval-loop` / `replay-loop`                                                    | 0 / 0              | 10 件の witness を再現                                                                                                   |
| `just evaluator-corpus` / `evaluator-corpus-summary`（Quint6・TCommit・共有 chain） | 0 / 0              | 264 の比較、492 の raw の byte の比較で差 0                                                                              |
| `just temporal-parity`                                                              | 0                  | 156 件・1,560 command・4,680 の raw の byte の比較で差 0（r5 は parse した値の比較だけだった）                           |
| `just tlc-diff-test` / `tlc-diff`                                                   | 0 / 0              | 155 件、153 が一致、不一致 0（r5 と同じ）                                                                                |
| `just browser`（plan と AGENTS.md の「任意」を、plan が 1 回要求）                  | 0                  | 7 件                                                                                                                     |
| `just mutation`（plan が要求。共有の test を変えたため）                            | 0                  | 242 のうち 109 を実行。Killed 104・Survived 5（すべて `examples/durable-counter.ts`）・CompileError 133。r5 の結果と同じ |
| `just check`                                                                        | 下の「just check」 |                                                                                                                          |

### just check

`just check` は終了コード 1 で、`style-check`（`vp check`）で止まる。指摘は、frozen の plan の md（`evals/plans/0121-call-by-need.md`。未追跡で、plan は変えない規則）の整形 1 件だけで、r5 の評価と同じ。この評価が書いた file は、整形の指摘がない（`vp fmt --check` で `evals/iterations/0121-call-by-need.md` は終了コード 0。run の file は整形の対象外）。`just check` の残りの `typecheck`（0）と `just test`（0。79 件）は、別々に流して通した。**`just check` 全体は通っていない。** plan の md の整形を直すか、plan の md を整形の対象から外すかは、orchestrator の決めること。

### 手元のモデル（run `0121-r7-local-grid`）

モデルは A〜E と呼ぶ。名前・path・内容・題材は記録していない。観測用の build の binary は評価の前に消えていたので、build の digest の代わりに、その build の source の diff の sha256 を manifest に置いた。

- 観測用の build の結果（上限 64・128・256 … 1,048,576）は run に記録した（判定の種類・状態数・生成数・work・wall time・最大 RSS・記録の候補の節の数の分布）。
- r7 の after（上限 256 の定数）で A〜E を流した: 観測用の build の上限 256 の結果を、status・状態数・生成数・work のすべてで再現した。

| モデル | 判定             | 状態数 / 生成数     | work          | 最大 RSS（after / 観測用の build） |
| ------ | ---------------- | ------------------- | ------------- | ---------------------------------- |
| A      | invariant の違反 | 1,789 / 99,420      | 3,229,652,023 | 36.6 / 36.6 MiB                    |
| B      | invariant の違反 | 637 / 4,652         | 82,417,815    | 18.3 / 18.3 MiB                    |
| C      | `bounded / work` | 23,423 / 1,346,920  | 4,294,967,295 | 36.9 / 36.6 MiB                    |
| D      | `bounded / work` | 176,229 / 1,968,461 | 4,294,967,295 | 39.8 / 38.8 MiB                    |
| E      | `bounded / work` | 44,416 / 10,916,062 | 4,294,967,295 | 30.2 / 30.1 MiB                    |

これは、上限を定数にした build が観測用の build と同じに動くことの再現で、上限の値の確認には数えない（in-sample）。plan の「手元のモデル」が求める、before で `bounded / work` だった検査要求の全件の再実行（complete になった件数と状態数の比）は、流していない。

### r5 で保留だった行

| r5 の保留の行                                                                                         | r7 の扱い                                                                                                                                                                                            |
| ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 並列                                                                                                  | 埋めた（上の「並列」）                                                                                                                                                                               |
| stack・Wasm・CLI・Go                                                                                  | 埋めた（上）                                                                                                                                                                                         |
| `size_of`                                                                                             | 埋めた（上）                                                                                                                                                                                         |
| 故障版                                                                                                | 埋めた。X5・X5b の故障版と `F-resolve-at-creation` は流していない（上）                                                                                                                              |
| `just check`                                                                                          | 下の「just check」                                                                                                                                                                                   |
| `just quint-test`・`safety-eval`・`safety-replay`・`safety-tlc`                                       | 埋めた（終了コード 0）                                                                                                                                                                               |
| `just rtlc-test`・`compiler-test`・release の test・`runtime-test`・`support-check`                   | 埋めた（0）。`support-plan` は基点でも 3                                                                                                                                                             |
| `just test`・型検査・wasm の vitest・`just evaluate`・`replay-evaluation`・`eval-loop`・`replay-loop` | 埋めた（0）                                                                                                                                                                                          |
| `evaluator-corpus`・`temporal-parity`・`tlc-diff-test`・`tlc-diff`                                    | 埋めた（0）。corpus の raw の byte の比較（r5 は未測定）と temporal-parity の raw の byte の比較も差 0                                                                                               |
| `just browser`・`just mutation`                                                                       | 埋めた（0 / 0）                                                                                                                                                                                      |
| memo の複製                                                                                           | 埋めた（上の仮説 3）                                                                                                                                                                                 |
| 手元のモデル                                                                                          | A〜E の再現だけ。全件の再実行は流していない                                                                                                                                                          |
| v1 の 4 経路のうち省いた 27 入力                                                                      | 流していない（r5 と同じ理由。v1 の IR が大きすぎる）                                                                                                                                                 |
| D1〜D4・D8 の TLA+ 版との TLC の照合                                                                  | 流していない                                                                                                                                                                                         |
| `F-resolve-at-creation`・Jev の比較・`just portable-browser`・`just runtime-browser`                  | 流していない（plan の採用条件に無いか、r5 から未着手）                                                                                                                                               |
| `v2-call-miss` の後退の原因（`Rc` の確保の可能性）                                                    | 確かめた。空の frame の bindings をやめて 0.93 になった。引数のない call 1 回あたりの確保の回数は、frozen の test（32 回で 364、64 回で 630）が before と等しいことを確かめ、debug と release で通る |

### r7 で見つけた点

- `v2-large-argument`・`v2-large-argument-paid` の後退は、上限 64 の r5 相当の after でも、before に対して 1.07〜1.14 倍（paid は 10% 超）出ている。上限を 256 にした費用の上に、記録のための評価が 257 節まで数える費用が乗る。
- 評価の道具の側: bench の binary が新しい cargo では `target/release/build/.../out` に出て、`deps/` に無い（freeze は `deps/` を読む）。`size_of` を共有の target dir で流すと、before の binary を再利用する。評価の道具の欠陥として記録する（product の欠陥ではない）。
- host の load: 評価の開始の直前、新しい tree を OS のファイル index が処理して load が 20 に上がった。1 分平均が 4 を下回るまで待ってから Criterion を流した。

### r7 の plan からの逸脱

1. **before の側を取り直した。** 基点が `0087a7ac4` から `39f7fbfb5` に変わり、build が同じでないので、plan の引き継ぎの規則を使わず、r5 の行を r7 の基点で測り直した。参考の比較は上の「r7 の引き継ぎ」。
2. **「r5 の after」を作り直した。** r5 の after の binary は基点が違う。r7 の tree から、上限を 64 に、`CallFrame::new` の早期の return を除いた scratch の tree を、r5 相当の after として使った。r5 の評価の after そのものではない。
3. **観測用の複製の patch を、基点に合わせて 1 hunk だけ作り直した。** frozen の file は変えていない（上）。
4. **`F-prime` は 1 つ目の編集だけで流した。** frozen の `faults.py` を import し、編集の列を先頭の 1 つに絞る scratch の呼び出しを使った（`faults.py` の file は変えていない）。
5. **道具の取り直し。** 固定 TLC の jar と Apalache 0.62.4 の archive は、評価の開始時に scratch から消えていたので、公式の release から取り直した。sha256 は r5 の記録と同じ（`936a2620…`、`b781b53b…`）。入力の `cases-gen.json`・`cases-val.json`・`tlc-cases.json`・Go の入力は、r5 の scratch の file を使った（生成の plan が変わっていない入力）。sha256 は run に記録した。
6. **stack と Wasm の cell に `record-hit` を足した。** 249 と 250（stack）と、`record-hit:1:600` の範囲（Wasm）。before の harness には `record-hit` の kind がない。サマリの script は、境界の表にない kind を「問題」と数える（上の説明のとおり、実際は条件を満たす）。
7. **X13b の呼び出しの数は、scratch の観測の build で数えた。** frozen の test の判定を満たすことは確かめたが、応答の byte 比較は取っていない。
8. **失敗した試行を残す。** 最初の Criterion の freeze 3 つ（deps に binary が無い）、最初の corpus の freeze 2 つと corpus・summary 2 つ（出力先の親 directory が無い）、2 回目の corpus（run ID `0121-r7-corpus` が最初の失敗で plan の写しだけの directory を作った。run は上書きしないので、`0121-r7-corpus-2` で流した）、`size_of` の最初の 3 行（共有 target で無効）は、`0121-r7-audit/commands.tsv` に残した。局所モデルの再実行の最初の 5 行は、scratch の script の引数の誤りで、プロセスが 1 つも始まる前に失敗した。この 5 行は、直した後の再実行の前に `commands.tsv` から消した（測定ではない）。
9. **台帳の補正。** `summarize.js` に `0121-r7-` なしの出力名を渡したため、`k0-summary`・`abba-1-summary`・`abba-2-summary`・`vs-r5-1-summary`・`vs-r5-before-summary` の行が台帳に付いた。訂正の行（`0121-r7-ledger-correction`）で、正しい ID の run（`0121-r7-*-summary`）に対応づけた。台帳の `0121-kernel-summary`・`0121-abba-1-summary` の重なりも、同じ訂正の行で解いた。候補 1 の kernel の集計は `0121-c1-*` として、host の path と user 名を placeholder にしただけで写した（元と写しの sha256 を訂正の行に記録）。
10. **tool が生成した run の plan の sha256。** `0121-r7-evaluate`・`0121-r7-loop-*`・`0121-r7-corpus-2-summary` は、tool が書く manifest に r7 の plan の sha256 を持たない。tool の出力は変えず、`r7-plan.json` を足した。
11. **host の load。** 開始の直前の OS のファイル index による load 20 を待った（上）。

### r7 で流していないもの

- (d) の実装と測り直し（依頼の範囲外。発動の報告のみ）。
- X5・X5b の故障版、`F-resolve-at-creation`。
- 手元のモデルのうち、A〜E 以外の要求の再実行。
- v1 の 4 経路のうち省いた 27 入力、D1〜D4・D8 の TLA+ 版の TLC の照合、Jev の比較、`just portable-browser`・`just runtime-browser`。
- 引き継ぎの分類のための「記録の候補の節の数の最大」の観測の build（測り直したので不要）。
- X13b の N = 28 の形（plan が流さないと決めている）。

## r7 (d): 登録のときに節の数を持たせる形の再評価（Criterion で停止）

plan（sha256 `6ede4164…3655803`、変更なし）の (d) の形を、同じ worktree の実装（`Arena` が cell ごとに 257 で飽和させた節の数を持つ）で再評価した。frozen の file の digest・plan の digest・保護する path は、評価の始めに確かめた（差なし）。before は r7 と同じ clean な archive。(d) の after は、現在の worktree の source を、r7 と同じ手順で別の tree に重ねて build した（bench の source の sha256 は before・r7 の after と同じ `2c98a88b…`、bench の binary は `a4072564…`）。run は `0121-r7d-*`。

host の load average は、初回の開始時 3.94 / 7.85 / 6.07、終了時 2.18 / 5.05 / 5.25（開始の前に、新しい tree の処理で load が 15 になり、1 分平均が 4 を下回るまで待った）。再確認は 1 分平均 2.0〜2.6。

### 結果

| セル（1 / 8 worker）                                       |                        (d) の after / before | r7 の after / before |
| ---------------------------------------------------------- | -------------------------------------------: | -------------------: |
| `search/v2-large-argument`                                 |                                1.056 / 1.053 |        1.238 / 1.258 |
| `search/v2-large-argument-paid`                            |                                1.063 / 1.064 |        1.454 / 1.464 |
| `search/v2-call-miss`                                      |                                0.921 / 0.940 |        0.929 / 0.939 |
| `search/v2-call-rekey`                                     |                                1.014 / 0.998 |        1.031 / 1.020 |
| `v2-hit`・`v2-forward`・`v2-no-repeat`                     |  0.065 / 0.084、0.966 / 0.970、0.961 / 0.958 |                      |
| 元の `search/*`・`membership/*`（8 関数）                  |                                 0.989〜1.034 |                      |
| `values/intern-existing-functions`・`values/except-record` |                                 1.006・1.028 |                      |
| **`values/except-function`**                               | **1.200（初回）、1.190、1.196（ABBA 2 回）** |                1.014 |
| **`values/intern-new-functions`**                          |     1.087（初回）、1.100、1.086（ABBA 2 回） |                1.016 |

(d) の after と r7 の after を直接比べると、大きい引数の 2 セルは 0.86（large-argument）と 0.75（paid）に下がり、`values/except-function` は 1.189、`values/intern-new-functions` は 1.085 に上がる。

- 大きい引数の 2 セルの後退は、10% 未満に下がった（1.05〜1.06）。
- 一方で、**新しい後退が `values/except-function`（再現する 1.19〜1.20）に出た**。`values/intern-new-functions` は 1.086〜1.100 で、10% の境界にある（1 回が 1.100）。どちらも値の登録（`insert_new`）のたびに節の数を計算する費用で、(d) が持ち込んだ。r7 の after（(d) なし）には無い。
- plan の規則: 「それでも後退が再現したら保留にする」。**採用しない（保留）。**

### 実施しなかったもの

依頼の規則（再現する 10% 以上の後退が残ったら、そこで止める）に従い、Criterion の後の評価（故障版、X12・X13・X13b・R11a、4 経路、掃引、並列、stack・Wasm・CLI・Go、memo-copy、`size_of`、局所モデル、TLC、recipe、`just check`）は流していない。(d) の after の応答が r7 の after と byte で一致するかも未確認。ほかの手を試していない。

### `just check` の指摘

`vp check` が指摘するのは `evals/plans/0121-call-by-need.md` の 1 file だけ。plan の複製（scratch）にリポジトリの formatter を当てた dry run では、68 行が変わり、変化は markdown の表の列の幅（空白と区切り行の `-` の数）だけだった（空白と `-` を除いた比較で内容の差なし）。plan の本体は変えていない（sha256 は変わらない）。

## r8 の評価（plan r8、sha256 `cfca6d02…a5e0`。節の数を登録のときに cell ごとに持たせる形 (f)）

plan（r8、条件の変更 1 件を記録済み）の sha256、frozen の 2 つの一覧（Stage T の 12 件、道具の 7 件）は、評価の始めと終わりに確かめた（差なし）。保護する path の sha256 も before と一致。r8 の after は worktree の未 commit の実装（`safety_values.rs`・`safety_functions.rs`・`safety_lazy.rs`・`safety_expressions.rs`・`temporal.rs`）。(d) は plan の手順で外されている。before は r7 と同じ clean な archive（bench の binary の sha256 `c1ff0b33…`）。run は `0121-r8-*`。

### 性能（Criterion。採否を決める測定）

0063 と同じ条件（20 samples、warmup 0.5 秒、measurement 1 秒、before / after / after / before）、32 関数。bench の source の sha256 は before と after で `2c98a88b…`、after の bench の binary は `0df7a960…`。入力 `inputs.json`（sha256 `93fc33f7…`。`v2-nested-argument` と `v2-function-argument` を足したもの）を before と after の tree に同じ file として置いた。host の load average は開始時 3.78 / 7.48 / 5.31、終了時 2.26 / 4.43 / 4.48（開始の前に、新しい tree の処理で load が 13 まで上がり、1 分平均が 4 を下回るまで待った）。

| 関数                               | before (µs) | after (µs) | after / before |
| ---------------------------------- | ----------: | ---------: | -------------: |
| `membership/function-cube`         |      1378.9 |     1397.0 |          1.013 |
| `membership/parallel-channels`     |       806.1 |      826.6 |          1.025 |
| `search/counter-product/1`         |      9057.3 |     9311.1 |          1.028 |
| `search/counter-product/8`         |      9042.3 |     9315.8 |          1.030 |
| `search/function-cube/1`           |      5218.3 |     5356.6 |          1.026 |
| `search/function-cube/8`           |      5062.6 |     5344.1 |          1.056 |
| `search/linear-ring/1`             |       948.2 |      981.9 |          1.036 |
| `search/linear-ring/8`             |       945.7 |      977.8 |          1.034 |
| `search/parallel-channels/1`       |      9787.0 |     9914.1 |          1.013 |
| `search/parallel-channels/8`       |      5765.5 |     5730.9 |          0.994 |
| `search/v2-call-miss/1`            |       533.3 |      493.6 |          0.925 |
| `search/v2-call-miss/8`            |       635.4 |      598.7 |          0.942 |
| `search/v2-call-rekey/1`           |      2406.3 |     2438.2 |          1.013 |
| `search/v2-call-rekey/8`           |      2522.7 |     2557.7 |          1.014 |
| `search/v2-forward/1`              |        93.0 |       91.4 |          0.983 |
| `search/v2-forward/8`              |        92.8 |       91.3 |          0.984 |
| `search/v2-function-argument/1`    |       104.8 |      107.2 |          1.023 |
| `search/v2-function-argument/8`    |       104.6 |      107.4 |          1.026 |
| `search/v2-hit/1`                  |      5391.1 |      352.3 |          0.065 |
| `search/v2-hit/8`                  |      5491.2 |      459.7 |          0.084 |
| `search/v2-large-argument-paid/1`  |       102.9 |      103.7 |          1.008 |
| `search/v2-large-argument-paid/8`  |       102.5 |      103.7 |          1.011 |
| `search/v2-large-argument/1`       |        96.9 |       98.5 |          1.016 |
| `search/v2-large-argument/8`       |        96.6 |       99.2 |          1.028 |
| `search/v2-nested-argument/1`      |        31.2 |       31.7 |          1.014 |
| `search/v2-nested-argument/8`      |        31.2 |       31.6 |          1.013 |
| `search/v2-no-repeat/1`            |       114.7 |      112.2 |          0.978 |
| `search/v2-no-repeat/8`            |       114.9 |      112.4 |          0.978 |
| `values/except-function`           |       366.1 |      380.9 |          1.040 |
| `values/except-record`             |      3600.9 |     3600.5 |          1.000 |
| `values/intern-existing-functions` |       312.2 |      304.5 |          0.975 |
| `values/intern-new-functions`      |       360.5 |      360.6 |          1.000 |

- 最大は `search/function-cube/8` の 1.056。32 関数のどれも 1.10 に届かない（初回に 1.10 以上のセルが無いので、plan の再確認の条件は発動しない。4 回の実行はすべての関数で測られている）。
- r7 で問題だった `values/except-function`（(d) で 1.19〜1.20）は 1.040、`values/intern-new-functions`（(d) で 1.09〜1.10）は 1.000。`v2-call-miss` は 0.925 / 0.942、`v2-call-rekey` は 1.013 / 1.014。
- 数を読むセル: `v2-large-argument` 1.016 / 1.028、`v2-large-argument-paid` 1.008 / 1.011（r7 は 1.24〜1.46）、`v2-nested-argument` 1.014 / 1.013、`v2-function-argument` 1.023 / 1.026。
- r7 の after との直接比較は取っていない（r7 の after の bench の binary は r8 の入力 file を読む tree に置いておらず、入力が変わるため）。
- 「代わり」の分岐は、どれも発動しない。2 byte の形は実装していない。

### r8 の判断（評価者の見立て。採否は orchestrator が決める）

**plan の採用条件は、この評価の範囲ではすべて満たした。再現する 10% 以上の後退はなく、「代わり」の分岐は発動しない。** 流せなかったものは「r8 で流していないもの」に残す。

| 条件（plan r8）                    | 結果                                                                           | 根拠                                                                                                                                                                                                                        |
| ---------------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 性能（32 関数、before 比）         | 満たした                                                                       | 最大 1.056（`search/function-cube/8`）。再確認は不要                                                                                                                                                                        |
| 応答（r7 の after と byte で一致） | 満たした                                                                       | 4 経路の 3,684 セル、掃引 43 セル、probe の 5 組（692・60・3・31・34 行）、手元のモデル A〜E の応答の byte が r7 と一致。`analysis-paths.json` の全項目が r7 と同じ。oracle-after・before・oracle の 3,684 セルも r7 と一致 |
| 記録の判断（判断の比較で不一致 0） | 満たした（読み方を下の注に書いた。根拠は判断のある 108 request の集計と A〜E） | 4 経路の入力と掃引（446 request のうち判断のある 108 件）と A〜E。不一致 0、観測 build の応答は after と byte で一致                                                                                                        |
| Red と対照                         | 満たした                                                                       | frozen の test は debug と release で通る。故障版は下の表の 21 件すべてが対象の test を落とした                                                                                                                             |
| 測定                               | 満たした                                                                       | X12・X13・X13b・R11a、stack、Wasm、CLI、Go、確保の回数、`size_of`（下）                                                                                                                                                     |
| 文書の「節の数 256」               | 満たした                                                                       | `docs/frontend-semantics.md` 25、`docs/safety-ir-v2.md` 51、`crates/rtlc/SUPPORT.md` 26、`scripts/check-support.ts` 351 が 256 と書く（1 回の検索で確認）                                                                   |
| `just check`                       | 満たした（終了コード 0）                                                       | 下の「recipe」                                                                                                                                                                                                              |

### r8 の応答の一致

- 4 経路: 474 入力 × v1・v2 × 4 経路（側ごと 3,684 セル）。after は r7 の after と全 field（probe を除く）で差 0（oracle-after・before・oracle も 0）。r7 の集計（56 セルの work の差、9,855,088 → 5,100,356、深さの拒否 73 セルは `oracle-after` の `published` と byte 一致、予算の 84 セルは閉じた式と一致、native と Wasm は 1,842 組で差 0）がそのまま再現する。
- 掃引: after の 43 セルは r7 と status・状態数・生成数・work・終了が同じで、閉じた式と全セルで一致（A 34、B 9。拒否の 3 セルは before と同じ型付きの拒否）。最大 RSS は after 5.3 MiB（r7 も 5.3 MiB）、before 5.2 MiB。timeout と rss-cap は 0 件。
- oracle の予測: 303 セル（比較できない 141、compile の拒否 248）と unit の 10 セルで問題 0、34 セルの式の比較で問題 0（r8 の after の出力で取り直した）。自己検査（before の実応答との比較）は r7 のものを引き継いだ（patch は byte で同じ、sha256 `cc4fd2b4…`）。
- TLC: 固定 TLC の 37 入力の出力は引き継ぎ、r8 の after との照合は取り直した。r7 と同じ結果（rust-native 35 が一致・2 が予算の差、ts-native 27 が一致・8 が compile の拒否・2 が予算の差）。
- 並列（20 回）: P は 1,494 以上の予算で 20 / 20 が complete・32 状態・64 生成・work 1,494、700 では `bounded / work`。R10b は 20,000 で 20 / 20 が complete・work 146。どの回も `bounded / work` か十分な予算の結果で、規則を満たす。
- 局所モデル A〜E: 応答の byte が r7 の after と一致（下）。

### 記録の判断の比較（観測 build）

判断の比較の観測 build（`memo-decision-0121`。r8 の after の scratch の写しにだけ当てる）で、値の用途の `remember` と関数の用途の `fits_memo` の各判断を、観測 build 自身が arena の値を木としてたどった数（「平らで 256 節以下」）と比べた。

| 入力                                         | 判断（値 / 関数）                                                                  | 不一致 | (0,128] / (128,256] / (256,512] / 512 超                               |
| -------------------------------------------- | ---------------------------------------------------------------------------------- | -----: | ---------------------------------------------------------------------- |
| 4 経路の入力と掃引（判断のある 108 request） | 3,293 / 319（記録 3,293 / 297、平らでない 22）                                     |      0 | 値 3,293 / 0 / 0 / 0、関数 319 / 0 / 0 / 0                             |
| 手元のモデル A〜E（5 request）               | 571,460,396 / 533,301,681（記録 571,458,376 / 454,570,793、平らでない 78,730,888） |      0 | 値 571,451,767 / 6,609 / 505 / 1,515、関数 533,296,807 / 4,874 / 0 / 0 |

- 観測 build の応答（probe を除く）は、全 request で r8 の after と byte で一致した。
- request ごとに登録した cell の数（A〜E）: 7,274・1,111・10,277・47,894・6,615（合計 73,171、fork 0）。4 経路と掃引の 108 request は合計 150 cell。
- **注（拒否）:** 判断の比較の tool は、判断が 0 件の request を 1 件ずつ「拒否」して終了コード 2 を返す。4 経路と掃引の 446 request のうち 338 は、記録の候補になる引数を持たないため判断が 0 件で、tool は拒否した（一覧は `decision/refused-zero-decision.txt`）。これらを合格には数えていない。判断のある 108 request だけを別に集計して、不一致 0 を確かめた。総計の判断は 0 ではない。plan の「判断の件数が 0 の計測は拒否する」を、request 単位で読む tool と、計測全体で読む plan に差がある可能性がある。tool は変えていない。 この評価は、plan の文を計測全体の判断が 0 件のときに拒否すると読み、件数 0 の request は合格の根拠に使っていない。

### 手元のモデル（run `0121-r8-local-grid`）

上限の格子は `0121-r7-local-grid` を引き継いだ（規則の答えは 256 のまま）。r8 の after（上限 256、cell ごとの extent）で A〜E を流した。応答は r7 の after と byte で一致する。

| モデル | 判定             | 状態数 / 生成数     | work          | 最大 RSS（r8 / r7 の after） | 登録した cell（plan の上限 cell × 6 + 32 byte） |
| ------ | ---------------- | ------------------- | ------------- | ---------------------------- | ----------------------------------------------- |
| A      | invariant の違反 | 1,789 / 99,420      | 3,229,652,023 | 36.8 / 36.6 MiB              | 7,274（43,676 B）                               |
| B      | invariant の違反 | 637 / 4,652         | 82,417,815    | 18.5 / 18.3 MiB              | 1,111（6,698 B）                                |
| C      | `bounded / work` | 23,423 / 1,346,920  | 4,294,967,295 | 37.4 / 36.9 MiB              | 10,277（61,694 B）                              |
| D      | `bounded / work` | 176,229 / 1,968,461 | 4,294,967,295 | 42.3 / 39.8 MiB              | 47,894（287,396 B）                             |
| E      | `bounded / work` | 44,416 / 10,916,062 | 4,294,967,295 | 30.4 / 30.2 MiB              | 6,615（39,722 B）                               |

最大 RSS の差は 0.2〜2.5 MiB で、D だけが cell の数から見積もった上限（約 0.29 MB）を大きく超える（+2.5 MiB）。plan は判定せず記録するだけなので、原因（process の peak、別の割り当ての配置、1 回の測定の揺れ）は確かめていない。記録する。

### r8 の故障版（debug。F-none が基準: lib 189・rtlc の統合 test 8・compiler の test 83 が通る）

| 故障版                                                                                                                   | 検出した test（要約）                                                                                                                                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `F-stored-count`                                                                                                         | X12b・X12c・X12d（key と値の数）・X12e の集合・X12e の tuple・X12f が失敗（lib 6 件）、X12 と X13b も失敗                                                                                                                            |
| `F-ref-count`                                                                                                            | X12e の集合・tuple、X12f（lib 3 件）、X12・X13b                                                                                                                                                                                      |
| `F-value-children`                                                                                                       | X12e の tuple だけ（集合は変わらない）、X12・X13b                                                                                                                                                                                    |
| `F-domain-count`                                                                                                         | X12d・X12e の tuple・X12f（lib 3 件）、X13b                                                                                                                                                                                          |
| `F-key-len`                                                                                                              | X12f                                                                                                                                                                                                                                 |
| `F-packed-values`                                                                                                        | X12f                                                                                                                                                                                                                                 |
| `F-length-wrap`                                                                                                          | X12b（n = 65,536）                                                                                                                                                                                                                   |
| `F-saturate-256`                                                                                                         | X12b・X12d・X12e・X12f ほか（lib 5 件）、X12・X13b                                                                                                                                                                                   |
| `F-leaf-count`                                                                                                           | X12c                                                                                                                                                                                                                                 |
| `F-cap-257`                                                                                                              | X12b・X12c ほか（lib 6 件）、X12・X13b                                                                                                                                                                                               |
| `F-cap-255`                                                                                                              | X12b・X12c・X12e の集合（lib 3 件）                                                                                                                                                                                                  |
| `F-composite-self`                                                                                                       | X12c だけ                                                                                                                                                                                                                            |
| `F-cap`                                                                                                                  | lib 6 件、X12（work 339）と X13（work 131）が complete を返し、X13b（work 131）が範囲を外れる。X12 の peak 71,331,310 B（上限 3,434,496）、確保の回数 1,082,910（上限 384,167）と 1,050,091（上限 384,279）、X13 の wall time 7.6 秒 |
| `F-resolve-at-creation`                                                                                                  | X9b の 2 行を含む lib 3 件（`v2_forwarding_charges_each_hop_before_the_next_reference`・`v2_forwarding_errors_keep_their_messages_and_work`・`v2_forwarding_refuses_before_the_next_reference`）                                     |
| r7 から続く 7 件（`F-prime`・`F-enabled`・`F-enabled-read`・`F-next`・`F-flag-restore`・`F-forward-skip`・`F-temporal`） | r7 と同じ test が失敗する                                                                                                                                                                                                            |

どれも値・判定・work・確保の回数の不一致で失敗した（abort や panic ではない）。`F-flat`・`F-flat-top` は plan が候補 1 の対象から外した。fork の alias の数は、plan のとおり故障版を置いていない。`memo-copy-0121`（上限 256）: observe は成功（どの k でも complete、記録した候補の最大は 253 節、拒否は合計 21 件で写しは 0）。`copy-first`・`partial-copy`・`keys-uncounted`・`temp-keys` は意図した理由で失敗する。

### r8 の測定

| 項目                          | release               | debug           | 上限                                    |
| ----------------------------- | --------------------- | --------------- | --------------------------------------- |
| R11a の work                  | 299                   | 299             | 299                                     |
| X12 の peak・確保の回数       | 1,014,538 B・17,007   | 同じ            | 3,434,496 B・384,167                    |
| X13 の peak・確保の回数       | 26,774 B・2,377       | 同じ            | 3,434,496 B・384,279                    |
| X12・X13 の wall time         | 0.58 ms・0.10 ms      | 3.8 ms・0.89 ms | 1 秒                                    |
| X13b の work・wall time       | 65,607・0.72 秒       | 65,607・7.8 秒  | 65,577〜100,000・300 秒                 |
| X13b の確保の回数・peak       | 1,115,567・28,022 B   | 同じ            | 記録                                    |
| X13b の `total`・`comparable` | 83,902,470・4,210,690 | 同じ            | 96,468,923（それぞれ、合計 88,113,160） |

- 確保の回数: 仮説 4 の「X12・X13 の確保の回数が r7 と同じ上限以下」を満たす（r7 の 17,007・2,376 に対して 17,007・2,377）。引数のない call の確保の回数は frozen の test（364・630）が before と等しいことを確かめ、debug と release で通る。
- `size_of`（debug の lib test。tree ごとの target dir）: `EvalContext` 72 / 72、`Argument` 48 / 112、`CallFrame` 48 / 8、`FunctionDomain` 40 / 40、`Cell` 32 / 32（before / r8）。`Extent` は 4 byte。仮説 4 の「`FunctionDomain` は before と同じ」を満たす。
- stack: 57 セルすべてが条件内。after の最小の stack は release が最大 292 KiB（1,024 KiB 以下）、debug が最大 2,372 KiB（6,144 KiB 以下）。before との参照の出力は共通の 55 セルで同じ。深い記録の hit（`record-hit` 249 は complete・work 1,612、250 は型付きの nesting の拒否）は release 100 KiB、debug 1,748 / 1,716 KiB。
- Wasm: `oracle-after` の上端の深さは最小 751（Worker の `update`）で 512 以上。after は 5 つの host のすべてで受理の最大を complete で受理し、次を型付きで拒否した（untyped failure 0）。`record-hit` は 249 まで受理（サマリの script は表にない kind を「問題」と数える。r7 と同じ）。CLI は r7 と同じ（hop 16・operator 17 まで）。Go は V1 31 が work 100、V4 5 が 700、V2 12 が 219、V3 31 が `bounded / work`。

### r8 の recipe と suite

`NPM_CONFIG_USERCONFIG=/dev/null` を付け、Go 1.25.14 と `GOFLAGS=-buildvcs=false` で流した。

| 内容                                                             | 終了コード | 結果                                                                                                                                                                                                                                |
| ---------------------------------------------------------------- | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `just rtlc-test`・`just compiler-test`                           | 0・0       | lib 189。clippy・fmt を含む                                                                                                                                                                                                         |
| release の rtlc・rtla-compiler・lib の test                      | 0・0・0    |                                                                                                                                                                                                                                     |
| `just runtime-build`・`runtime-test`・`support-check`            | 0・0・0    |                                                                                                                                                                                                                                     |
| `just support-plan`                                              | 3          | 基点でも同じ（`excerpt-budget`）                                                                                                                                                                                                    |
| `just safety-build`・`safety-test`                               | 0・0       | 2,072 件                                                                                                                                                                                                                            |
| R9 の TS test                                                    | 0          | 970 件                                                                                                                                                                                                                              |
| `just wasm-test`・`portable-test`・`go-test`・`quint-test`       | 0・0・0・0 | `wasm-test` 24 件、`quint-test` 38 件                                                                                                                                                                                               |
| `just safety-eval`・`safety-replay`・`safety-tlc`                | 0・0・0    |                                                                                                                                                                                                                                     |
| 型検査・`just test`・wasm の vitest                              | 0・0・0    | `just test` は 79 件                                                                                                                                                                                                                |
| `just evaluate`・`replay-evaluation`・`eval-loop`・`replay-loop` | 0・0・0・0 |                                                                                                                                                                                                                                     |
| `just evaluator-corpus`・summary                                 | 0・0       | 264 の比較、492 の raw の byte の比較で差 0                                                                                                                                                                                         |
| `just temporal-parity`                                           | 0          | 156 件、4,680 の raw の byte の比較で差 0                                                                                                                                                                                           |
| `just tlc-diff-test`・`tlc-diff`                                 | 0・0       | 155 件、153 が一致、不一致 0                                                                                                                                                                                                        |
| `just browser`                                                   | 0          | 7 件                                                                                                                                                                                                                                |
| `just mutation`                                                  | 0          | 242 のうち 109 は前回の結果を再利用（`executed 0, reused 109`。対象の source と test が変わらないため。cache の再利用で、再実行ではない）。Killed 104・Survived 5（`examples/durable-counter.ts`）・CompileError 133。r5・r7 と同じ |
| `just check`                                                     | 0          | plan の md の整形は済んでいる。最初の実行は終了コード 1 だったが、指摘は worktree の root に `just safety-eval` が書いた `0121-r8-safety/` の整形だけで、その directory を移した後に 0                                              |

### r8 の plan からの逸脱と注意

1. r7 の before の側を引き継いだ（4 経路の before・oracle・掃引の before と oracle・TLC の出力・stack の before・並列の before・`0121-oracle` の自己検査・手元のモデルの格子）。before の binary の sha256 が r7 と同じことを確かめた（bench `c1ff0b33…`、core `b0d3dff1…`）。
2. 判断の比較の入力は、4 経路の Rust frontend の v2 の IR（TS frontend の IR は同じ）と掃引の 43 セルを、この評価が compile して作った request（bounds は 4 経路が `maxDepth` 100・`maxStates` 1,000・`maxWork` 1,000,000、掃引は plan の表）。compile が拒否する 67 入力は含まれない。
3. 判断の比較の件数 0 の request の拒否（上の注）。
4. X12c の `FUNCTION_VIEW_BEFORE_256`（387）と `FUNCTION_VIEW_BEFORE_257`（389）は plan に数がない。r7 の Stage T で plan の数え方（call 1、要求ごとに 1、field の tick 127、要素の tick、最初の用途の登録）から手で導き、before の build で 387 と 389 を観測して一致を確かめた。test の期待は、そこから plan の差（256 節は before − 128、257 節は before）で決めた。
5. `just mutation` は cache の再利用。
6. `F-prime` は `faults.py` をそのまま使った（r7 のような scratch の編集の絞りは不要だった）。
7. 失敗した試行を `commands.tsv` に残した（`size_of` の最初の 2 行、`r8-final-check`、`r8-decision-run`）。`summarize.js` が付けた `r8-k0-summary` の行は台帳の訂正の行で `0121-r8-kernel-summary` に対応づけた。
8. 台帳の tool 生成の run に plan の sha256 を足すため、`r8-plan.json` を足した（tool の出力は変えていない）。

### r8 で流していないもの

- r7 の after との Criterion の直接比較（入力が変わるため）。
- 手元のモデルの A〜E 以外の要求の再実行、v1 の 4 経路のうち省いた 27 入力、D1〜D4・D8 の TLA+ 版の TLC の照合、Jev の比較、`just portable-browser`・`just runtime-browser`（r7 から未着手）。
- `F-flat`・`F-flat-top`（plan が対象から外した）、fork の alias の故障版（plan が置かない）、2 byte の形（発動しない）。
