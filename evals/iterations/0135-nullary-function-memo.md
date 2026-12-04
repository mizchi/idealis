# 0135 引数なしで閉じた定義を関数位置で参照するとき、関数の頭を再利用する

[#159](https://github.com/mizchi/idealis/issues/159)を扱う。[plan](../plans/0135-nullary-function-memo.md)（sha256 8b9fd88490393412ec965a711ae8ed4e65a70de11924d567a6e8bd8cdf3c0ba2。レビューの回の後の値で、その前は bd6105fcc59bc3f03f8d8c93972e9514c3453be97af23dcc97ed22a9ba28a8e3。評価の開始時は dbde3e1add5659e94bf14af03ab578fe003fac7debfb00f5bdb1fd07b8f5239c で、実装の前に書式だけを整え、評価の途中で見つけた 3 件の条件の変更を末尾の節に追記した）を 258733c28（origin/main）を基準に記録し、実装は rtlc の v2 の評価と定義の要約だけを変えた。(a) 定義の要約に `lexical` を足し、定義の中の束縛を持つだけの引数なし定義を閉じた定義とする。(b) 関数位置（`T[x]`・`DOMAIN T`）の引数・capture なしの参照で、閉じた非再帰の定義の「関数の頭」（遅延関数の key の集合・本体・評価の深さの差、または節の数が 256 以下の `Scalar`）を検査中の `Arena` に記録して再利用する。key ごとの値は記録しない。IR・wire・`contracts.ts`・両 frontend・v1・SetAsFun の下ろし方は変えていない。この文書は評価の段の記録で、`evals/runs/0135-*` に出力を残した（[audit](../runs/0135-audit/README.md)）。push と remote merge は含めない。

## 結果

issue の `Repro`（`T == SetAsFun({ <<i, i + 1>> : i \in 0..N })`、`Next == \E d \in 1..3 : x < N /\ x' = T[x] + d - 1`）を、基準と実装の release の idealis-core に JSONL の `check-tla`（IR v2、`CHECK_DEADLOCK FALSE`、maxWork 2^53 − 1）で、before と after を交互に 3 回ずつ流した（[0135-repro](../runs/0135-repro/README.md)）。work・状態・生成は 3 回とも同じで、状態・生成はすべて before と同じ。時間は参考値で、判定に使わない。

| 入力       |   N | 状態 / 生成 | work before | work after | before / after | 時間 before（中央値） | 時間 after（中央値） |
| ---------- | --: | ----------- | ----------: | ---------: | -------------: | --------------------: | -------------------: |
| Repro      | 100 | 103 / 301   |  12,624,582 |    151,797 |           83.2 |               0.64 秒 |              0.01 秒 |
| Repro      | 200 | 203 / 601   |  98,479,132 |    593,547 |          165.9 |               4.85 秒 |              0.03 秒 |
| Repro      | 400 | 403 / 1,201 | 777,878,232 |  2,347,047 |          331.4 |              38.44 秒 |              0.11 秒 |
| ReproFew   | 100 | 13 / 31     |   1,261,188 |     51,453 |           24.5 |               0.07 秒 |              0.01 秒 |
| ReproFew   | 200 | 13 / 31     |   4,921,288 |    182,253 |           27.0 |               0.25 秒 |              0.01 秒 |
| ReproFew   | 400 | 13 / 31     |  19,441,488 |    683,853 |           28.4 |               0.94 秒 |              0.04 秒 |
| ReproFixed | 400 | 403 / 1,201 |       9,629 |      8,430 |            1.1 |               0.00 秒 |              0.00 秒 |

仮説と予測は評価の前に plan へ固定した。`Repro` の N=100 / 200 / 400 は before の 1/20 以下（実測 1/83 以下）で、N=400 は maxWork 10,000,000 以内に complete になった。after の work は N を倍にすると約 4 倍（3.9 倍・4.0 倍）で、n² と整合する。before は約 8 倍（7.8 倍・7.9 倍）で、n³ と整合する。参照の数が N に比例し、参照 1 回が O(n²) だったためである。after に残る n² は、最初の 1 回の重複 key の検査（O(n²)）が支配し、参照ごとの `choose`（O(n)）がそれに加わる。`ReproFixed`（SetAsFun を使わない）は work が 9,629 から 8,430 に下がった。同じ関数の頭の再利用が効いた分で、状態・生成は同じ。

## Red

258733c28 の上で、テストを先に置いて意図した理由で失敗することを記録した（[0135-red](../runs/0135-red/README.md)）。

- `a_nullary_set_as_fun_in_function_position_is_built_once`: `Repro` N=400 が maxWork 10,000,000 で bounded/work（8 状態・16 生成で打ち切り）。complete・403 状態・1,201 生成を期待した。
- `the_head_of_a_closed_function_is_charged_once`: 頭の大きさ K = 10 → 20 での work の増分が、参照 3 回で 930、1 回で 310（3 倍）。恒等式は両者の一致を要求する。
- `a_nullary_set_as_fun_in_function_position_is_built_once_per_parallel_worker`: workers 2 の `Repro` N=100 が bounded（82 状態・238 生成）。complete・103 状態・301 生成を期待した。
- `a_definition_with_only_its_own_bindings_is_closed`: 束縛だけを持つ定義が閉じていないと判定される。
- TS の契約テスト 236 件のうち 7 件が失敗した（4 経路の恒等式の 930 対 310、`Repro` N=100 の work が before の 1/20 を超える 2 経路、経路間の一致の比較）。
- 対照は基準でも通る。`closed_function_controls_keep_their_responses_and_work`（`LazyErr`・`Unref`・重複 key の SetAsFun・状態を読む定義・引数のある定義・`T == G(5)`・ENABLED・RECURSIVE の演算子を呼ぶ key の本体・文字列の `CHOOSE` の診断・`Composite` の 10 入力、応答と work は基準で採取）、予算の境界の性質、状態や frame を読む定義が閉じていないことの検査、入れ子の上限の対照 `a_closed_function_body_keeps_its_nesting_limit_after_an_earlier_reference`（浅い位置の参照の後、深い位置の参照が 143 段の padding で complete、144 段で `Safety evaluation nesting exceeds 256`）。

## 実装

- `safety_definitions.rs`: `Summary` に `lexical` を足した。`Bound` と `Old` は `contextual` の代わりに `lexical` を立て、`is_closed_definition` は `lexical` を見ない。`is_context_free` は `contextual` と `lexical` の両方を見るので、すべての式で結果は今までと同じで、membership の記録の対象は変わらない。
- `safety_lazy.rs`: `eval_function` の `Call`（引数・capture なし、`reuse` が真、`prime` が偽）を `eval_closed_function_head` へ進める。非再帰・閉じた定義だけが対象で、`FunctionHead`（`Scalar` か、key の集合・本体・評価の深さの差）を `Arena::function_heads` から引く。hit は `descend` と `consume(1)` の後、hit の位置の文脈から遅延関数を作り直す。key の集合と本体は `Arc` で共有し、hit ごとの写しを作らない。記録するのは、次状態を読まず、遅延関数の `locals` が空・`old` がなく・frame が引数なし・`recursive` と `forwarded` が呼び出し時と同じ・`prime` が偽・`reuse` が真のときだけで、エラー・`Composite` は記録しない。`LazyFunction.domains` は `Arc<[…]>` にし、key の選択の `Items` は写さず参照で走査する。
- `safety_values.rs` と `safety_expressions.rs`: `Arena::function_heads`（`fork` は空から始め、`into_delta` で捨てる）と `CallFrame::is_empty`。

## 人工故障

Green の後に 1 つずつ植えて、Red と対照を流した（[0135-faults](../runs/0135-faults/README.md)）。

| 故障                                  | 結果                                                                                                                      |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| F1 `stateful` の確認を外す            | 検出されなかった。状態を読む式は `contextual` も立てるので等価な故障だった。F1b に置き換えた（plan の追記）。             |
| F1b `contextual` と `stateful` を外す | 検出。状態を読む定義の対照、`a_definition_that_reads_state_or_its_frame_is_not_closed`。                                  |
| F2 引数の frame の遅延関数を記録する  | 検出。`T == G(5)` の対照が `Invalid lexical reference`。                                                                  |
| F3 hit を課金しない                   | 検出。work を固定した対照と `evaluation_stack.rs`。恒等式と境界の性質は同じ実装で W を測るので検出しない（plan の追記）。 |
| F4 値を実体化して記録する（候補 2）   | 検出。参照しない key のエラーの対照（`LazyErr`）と入れ子の上限の対照。                                                    |
| F5 key の本体を記録した深さで評価する | 検出。`a_closed_function_body_keeps_its_nesting_limit_after_an_earlier_reference`。                                       |

F3 を TS の 4 経路では流していない。Rust のテストが検出している。

## 期待値が変わったテスト

`crates/rtlc/tests/evaluation_stack.rs` の 2 件だけで、上端（62 段・243 段で complete、1 段多いと `Safety evaluation nesting exceeds 256`）は変わらない。`function` 62 段は 138 から 88、`update` 243 段は 291 から 260。どちらも 1 回目の状態の評価で関数位置の参照の頭を記録し、2 回目で再利用する（plan の「期待値が変わる既存のテスト」の 2 つ目の理由）。関数位置の再利用を一時的に切ると 138 と 291 に戻り、定義の要約の変更（(a)）だけでは何も変わらないことを確かめた。TS の契約テスト（call-by-need 236 件）・golden・ほかの Rust テストは期待値を変えずに通った（参照の IR は [audit](../runs/0135-audit/README.md)）。

## 検査

終了コードは [audit](../runs/0135-audit/README.md)。

- `cargo fmt --check`（rtlc・rtla-compiler・idealis-core）と idealis-core の clippy `-D warnings` は 0。
- `just rtlc-test` 0（452 件）、`just compiler-test` 0（284 件）、`just portable-test` 0（844 件の Rust テストと portable の node テスト）、`just safety-test` 0（2,108 件）、`just wasm-test` 0（24 + 24 件）、`just check` 0、`just support-check` 0。
- `just evaluate evals/runs/0135-evaluate` 0、`just replay-evaluation evals/runs/0135-evaluate/witnesses.json` 0（6 件の schedule を再生）。
- TLC（固定 v1.7.4、[0135-tlc](../runs/0135-tlc/README.md)）: `LazyErr` と `Unref` は complete で、idealis も同じ。重複 key の SetAsFun は TLC が診断せず、idealis は今までどおり拒否する。この拒否は変えていない。
- `just mutation` は流していない。TS のライブラリの source（`packages/idealis/src`）を変えていない。
- 最初の `just rtlc-test`・`just portable-test` は、新しいテストの helper の `clippy::manual_is_multiple_of` で 101、`just check` は plan の書式で 1 だった。直して全部を流し直した。

## 残る差

- 参照ごとの `choose`（O(n)）と、最初の 1 回の重複 key の検査（O(n²)）は残る。plan の候補 4（SetAsFun の下ろし方を線形にする）と候補 5（key ごとの値の記録）は、手元のモデルで計測して支配的なら別の issue にする。
- 頭の評価だけが入れ子の上限に当たる参照は、hit で成功に変わりうる（plan の健全性 6）。key の本体は hit でも新しい評価と同じ深さで評価する。
- TS の 4 経路の恒等式・境界・経路間の一致は W を測って検査し、値は固定していない。値の固定は Rust の対照が受け持つ。

## レビューの回

PR #161 のレビューの 5 件を分類した。

- 再帰する呼び出し側が関数の頭を記録すると、後の非再帰の参照が `recursive` の偽で復元され、新しい評価と入れ子の上限（128）が食い違う（実際の欠陥）。再現する入力を Red のテスト `a_head_warmed_from_a_recursive_caller_keeps_the_recursive_limit_for_later_references` にした。非再帰の `T`（再帰する引数なし定義 `R` を呼ぶ）を、再帰する `C` が `DOMAIN T` で参照した後に `T[1]` を参照する。key の本体は 150 段で、新しい評価は `bounded reason=evaluation`（work 7）、修正前の hit は complete（work 38）だった。修正は記録の条件を「呼び出し側が再帰でなく、遅延関数も再帰でない」にすることで、記録の対象は狭まる（plan の追記 4）。
- 「n² ではない」の記述の誤り。after は約 4 倍で n² と整合し、before は約 8 倍で n³ と整合する。本文を直した。
- README の 1/83〜1/331 は `Repro` の範囲で、`ReproFew` は 1/24.5〜1/28.4。索引を直した。
- 人工故障の run を置き換えた記録。最初の pass を `0135-faults` に元のまま戻し、改名後の pass を `0135-faults-r2` として残した。
- `drive.py` が既存の出力に追記する。排他的な作成に変えた。2 つの結果ファイルはどちらも新しいファイルへ 1 回の実行で書いたもので、値は変わらない。
- 同じレビューの nitpick（`drive.py` を `evals/experiments/` へ移す）は移さない。記録した run が使った driver を、その run の下に残すためである。

修正後に `cargo fmt --check`、clippy `-D warnings`、plan の `just` recipe を流し直した。終了コードはこの回の報告に記す。

## main（#142）との統合

レビューの回の後、origin/main が af420a4de（[#142](https://github.com/mizchi/idealis/pull/142)、選択子 fold）へ進んだため、merge commit で取り込んだ（force push なし）。

衝突は `evals/runs/ledger.jsonl` の 1 件だけで、両側の行を残して解いた（main 側の 0130 の行を先に、この変更の 0135 の行を後に置いた）。`crates/rtlc/src/safety_expressions.rs`・`safety_values.rs`・`crates/rtlc/SUPPORT.md`・`evals/README.md` は自動で統合された。

意味の衝突を確かめた。#142 は fold の選択子を辿る経路（`safety_fold_order.rs` の参照解析と `safety_expressions.rs` の fold の呼び出しの評価）を足しただけで、関数位置の `eval_function` の `Call` の腕、`FunctionHead`、`Arena::function_heads` には触れない。fold の呼び出しは自分の frame を作って評価し、関数の頭の記録を通らない。関数の頭の再利用の条件は変えていない。

統合した tree で、`cargo fmt --check`・idealis-core の clippy `-D warnings`・`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check`・`support-check` を流し直した。終了コードは `evals/runs/0135-main-merge/gate-summary.txt`。

## 2 回目のレビューの回

- hit が入れ子の上限の確認を飛ばす（実際の差）。`DOMAIN` のように関数を返した後に descend しない消費者では、深さ 256 の位置で新しい評価は拒否され、warm の hit は成功した。再現する入力を Red のテスト `a_warmed_head_is_refused_at_the_depths_a_cold_evaluation_refuses` にした（padding 252 で、新しい評価は `Safety evaluation nesting exceeds 256`、warm は complete・work 268）。hit が記録した深さの差 − 1 だけ深い位置で同じ確認をしてから復元するように直した（plan の追記 5）。浅い位置の hit と既存の work の期待値は変わらない。頭の内側だけが当たる拒否の差は、記録していないので残る（plan の健全性 6）。
- `drive.py` が失敗した試行を記録しない。run を編集せず、試行ごとに終了コード・stdout・stderr を、復号の前に記録する driver を新しい run `0135-repro-r2` に置いた（偽の binary での自己検査を含む。測定は流していない）。
- `pnpm` が壊れた環境の回避を、前回の PATH の shim から `NPM_CONFIG_USERCONFIG=/dev/null` に替えた。この回の検査は shim を使わない。`0135-main-merge` の記録は変えていない。
- plan の sha256 はこの回の追記の後で 5a7d5eef85fb50bdf6dca186c58bbceb0489a4222f3caa2ed68232560ead8eda（前は 8b9fd88490393412ec965a711ae8ed4e65a70de11924d567a6e8bd8cdf3c0ba2）。

## main（#160・#166・#167）との再統合

origin/main が a857021d9 へ進んだため、merge commit で取り込んだ（force push なし）。衝突は `evals/README.md`（索引の 0135・0138・0137 の項目）と `evals/runs/ledger.jsonl` の 2 件で、両側を残して解いた。`crates/rtlc/src` は自動で統合され、#166・#167 は関数の頭の記録（`eval_function` の `Call` の腕、`FunctionHead`、`Arena::function_heads`）に触れないため、コードの変更は要らなかった。統合した tree で fmt・clippy・`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`check`・`support-check` を流し直し、すべて 0（[0135-main-merge-r2](../runs/0135-main-merge-r2/README.md)）。空き容量は 35 GiB で始め、ビルド中に 31 GiB まで下がった。

## #176・#174 との統合

main `8355bd985` 上の実測を[七つの比較と深さの再現](../runs/0135-main-depth-recheck/README.md)に記録した。`Repro` N=100 / 200 / 400 の両側で完全探索の 103 / 203 / 403 状態・301 / 601 / 1,201 生成を保ち、work は 12,624,582 / 98,479,132 / 777,878,232 から 151,797 / 593,547 / 2,347,047 になった。

スカラーと遅延関数の頭に #176 と同じ位置の条件を用い、覆わない要求は内側の式を含めて評価し直す。遅延関数の本体は #174 の IR から借り、記録に実際の本体の文脈を保持する。`evaluation_stack` の function の境界は深さ 62・work 72 で main と一致した。

計測後の設計上の補足：当初の設計 (a) と異なり、定義内部の `Bound`・`Old` を許すのは関数位置の頭だけとした。値位置にも広げると、#176 が再利用する通常の式の work まで変わるためである。この補足は計測時の plan や受け入れ条件の変更ではない。
