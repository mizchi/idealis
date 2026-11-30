# 0130: 要素を選ぶ形（selector）の集合 fold を、record・文字列を含む要素でも受理する

[#139](https://github.com/mizchi/idealis/issues/139)の実装の評価。[plan](../plans/0130-selector-fold.md)（sha256 `dcb2c15e6a4690193e19f8fba491fa6ebad64a743961f0a16e1552bae870a46a`）は 0d2fca12 を基準にし、テスト・fixture・採取（Stage T）と rtlc の実装（Stage I）は commit していない作業木に置かれている。この iteration は評価の記録で、product の source・テスト・fixture・plan は変えていない。push と remote merge は含めない。

PR は #139 を参照するだけで閉じない。再現 3（数える・`/\`・max）は拒否のままで、`reads-acc` と Rust の対照で今の境界を記録している。

## 判定

plan の採用の条件はすべてそろった。F9 の植え方に plan の記述と食い違う点がある（下の「評価で見つけたこと」の 1）。

| 条件                                                         | 判定                                                                      | 根拠                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------------------------------------------------ | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Red から Green（受理の 12 行と Rust の受理のテスト）         | 満たした                                                                  | before は Rust の `fold_order` が 58 件中 10 件、TS の `regression-test` が 1,360 件中 18 件失敗し、失敗は受理の行と受理のテストだけ。after は 58/58 と 1,360/1,360。受理の 12 行の値はすべて固定 TLC のログの値と一致し、native と Wasm、IR v1 と v2、TS と Rust の frontend の 82 経路で status・値・文言が一致した。[red](../runs/0130-red/result.json)・[paths](../runs/0130-paths/result.json)                                                                                    |
| 拒否の 18 行と Rust の拒否のテストが今と同じ文言で拒否される | 満たした                                                                  | 82 経路の応答を before と after で全文比べた。変わったのは受理の 12 行の 36 経路だけで、拒否の 18 行の 46 経路は status・work・文言が同じ。before で通っていた Rust の 48 件と TS の 1,342 件は after でも通る。                                                                                                                                                                                                                                                                       |
| F1〜F12 がそれぞれ、挙げたテストで検出される                 | F8b・F9b で満たした（文面どおりの F8・F9 は、挙げたテストを失敗させない） | F8・F9 以外の 10 の故障は、plan の挙げたテストと行で検出された。F8・F9 は、plan の文面どおりに植えると plan が書いた値にならず、F9 は挙げたテストでは検出されないので、同じ規則を入れ子の `call` だけに限った F8b・F9b を足して確かめた（下の 1）。F11 は plan のとおり機械的な検出だけ。[faults](../runs/0130-faults/result.json)                                                                                                                                                     |
| 許す差の外で、before と after の結果・work・IR に差がない    | 満たした                                                                  | 0089 の観測の 84 入力・168 セルは byte 単位で同じ。完全応答 corpus は 264 比較と 492 の応答 byte 比較で差 0。時間論理は 156 モデル・1,560 要求・4,680 の応答 byte 比較で差 0。変えない 5 つの source は基準と byte 単位で同じ。既存の 85 ログと `expected.json` の 85 行も変わらない。[grid](../runs/0130-grid/result.json)・[corpus](../runs/0130-corpus-summary/result.json)・[temporal-parity](../runs/0130-temporal-parity/reduced.json)・[audit](../runs/0130-audit/sources.json) |
| 性能の条件に当たった場合は、再現する 10% 以上の後退がない    | 条件に当たらない                                                          | `eval_fold` の差分は 1 つの `match`、`check_fold_order` の差分は返す型とそれを enum に写す行だけで、plan の機械的な条件に当たらない。Criterion は流していない。決定的な確認（work・IR・結果の完全一致）は上の行のとおり差 0。[trigger](../runs/0130-audit/criterion-trigger.json)                                                                                                                                                                                                      |
| 終了前の recipe                                              | すべて exit 0                                                             | 下の「recipe」。                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 凍結したテストと plan                                        | 変更なし                                                                  | Stage T が凍結した 120 ファイル（テスト・fixture・採取の駆動）の sha256 は評価の終了時も同じ。plan の sha256 は開始時と終了時で上の値のまま。                                                                                                                                                                                                                                                                                                                                          |

## 順序どおりの結果

1. **`just safety-test` の再実行**: exit 0、2,113 件すべて通過（99 秒）。開始時の load average は 9.6 で、Stage I で失敗した `operator-sharing-depth-test` の「temporal direct /\ is bounded before recursive traversal」も native・Wasm・TS で通った。再発しなかったので単独実行はしていない。これが #139 の結果でないことは Stage I の記録（単独実行で 20/20 通過）のとおり。
2. **Criterion の条件**: `eval_fold` の差分は `found.replacement` を取り出す 1 行が `found.acceptance` の `match` になった 1 hunk で、`Plain` と `Union` は今の `Option` に写し、`Selector` は `eval_selector_fold` を呼んで返す。`check_fold_order` は返す型と最後の返す式（`FoldAcceptance` への写し）の 2 hunk で、走査は変わらない。plan の条件（その 1 つの `match` と enum への写し以外の変更）に当たらないので Criterion と ABBA は流していない。`0130-new-path` は条件にかかわらず記録した。[eval_fold の差分](../runs/0130-audit/eval_fold.diff)・[check_fold_order の差分](../runs/0130-audit/check_fold_order.diff)
3. **人工故障**: 下の表。
4. **互換性**: 下の表。
5. **recipe**: 下の表。
6. **記録**: 下の「記録」。

## TLC の値

Stage T が採取した 30 ログは、plan の「予測する TLC の結果」の列とすべて一致する（受理の 12 行と拒否の 18 行。`error` は TLC も評価エラーで exit 75）。既存の 85 ログのバイト列と `expected.json` の既存の 85 行は変わらない。

この評価で、同じ driver（`capture.mjs`）を、30 ログを除いた fixture の写しに向けて採取し直した。TLC v1.7.4（`5a47802`、jar の sha256 は plan と同じ）、`Apalache.tla`（`a9115b40…`）、`Variants.tla`（`d29b8c6b…`）を使った。`Apalache.tla` と `Variants.tla` の sha256 は、Apalache 0.62.4 の配布物の jar 内の `tla2sany/StandardModules/` にあるものと一致した。

- `expected.json` の 30 行は、`logSha256` を除いて同じ（値・status・exit・拒否の文言）。
- ログは byte 単位では同じにならない。TLC の乱数の seed と fingerprint の行が毎回違うため（既存のログも同じ行を持つ）。それと、1 つのログの経過秒（`Finished in 01s`）を除くと 30 ログすべてが同じ。
- 受理の 12 行は TLC の値と after の値が一致し、拒否の行のうち故障版が TLC と違う値を返す行は下の F1〜F11 で観測した。

[tlc](../runs/0130-tlc/result.json)

## 人工故障

scratch の写しに 1 つずつ植え、`cargo test --test fold_order`（debug）、release の native と Wasm の build、`regression-test.js` の selector の行（41 件）を流した。植えていない写しは 58/58 と 41/41 で通る。どの故障も build は通り、テストの失敗として検出された。[plan の植え方と検出の一覧](../runs/0130-faults/result.json)と、植えた差分（[plants/](../runs/0130-faults/plants/)）を保存した。

| 故障                                       | plan が挙げた検出                                    | 結果                                                                                                                                              |
| ------------------------------------------ | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 2 個以上選ばれても受理する              | 5 行と Rust のテスト 1 件                            | 検出。`pick-record-reversed` は `[Beta \|-> 1]`（TLC は `[Alpha \|-> 1]`）を返した。挙げた 5 行と Rust のテストがすべて失敗                       |
| F2 文字列を intern ID に依らないとみなす   | `pick-string`・`pick-string-reversed`、Rust のテスト | 検出。`pick-string-reversed` は `"Beta"`（TLC は `"Alpha"`）を返した                                                                              |
| F3 値の変化で数える                        | `equal-leaf`・`equal-leaf-reversed`、Rust のテスト   | 検出。どちらも 9 を返した（reversed の TLC は 7）                                                                                                 |
| F4 累積値を読む葉も `Kept` とする          | `other-changes`、Rust のテスト                       | 検出。7 を返した（TLC は 8）。ほかに Rust の 2 件も失敗                                                                                           |
| F5 k 以外の値が等しいかを見ない            | `record-two-keys-q`、Rust のテスト                   | 検出。2 を返した（TLC は 1）。`record-two-keys-p` も失敗                                                                                          |
| F6 body のエラーを置き換えない             | `error`・`error-zed-first`、Rust のテスト            | 検出。CASE の評価エラーの文言を返した（`error-zed-first` の TLC は 7）                                                                            |
| F7 元の集合の比較可能性を確かめない        | Rust のテスト 1 件                                   | 検出。TS の行は失敗しない（plan のとおり TLC の行がない）                                                                                         |
| F8 累積値を渡す `call` を中を見ずに `Kept` | `record-alias-plus`、Rust のテスト                   | 検出。ただし plan の文面どおりに植えると IR v2 の fold の callback 自身の `call` も `Kept` になり、値は 3 でなく初期値の -1 になる（13 件が失敗） |
| F8b F8 を入れ子の `call` だけにした        | 同上                                                 | 検出。IR v2 で 3 を返した（TLC は 4）。`near_misses_of_a_kept_call_are_refused` と、版をまたぐテストの `record-alias-plus` が失敗                 |
| F9 R' を位置で作らない                     | `record-index-mismatch`、Rust のテスト               | **plan が挙げた行とテストは失敗しない**。ほかの Rust の 5 件と 6 行が失敗して検出される（下の 1）                                                 |
| F9b F9 を入れ子の `call` だけにした        | 同上                                                 | 検出。IR v2 で 3 を返した（TLC は 107）。`near_misses_of_a_kept_call_are_refused` と、版をまたぐテストの `record-index-mismatch` が失敗           |
| F10 条件が累積値を読んでよい               | `first-wins`・`first-wins-reversed`、Rust のテスト   | 検出。どちらも 7 を返した（reversed の TLC は 3）                                                                                                 |
| F11 選ばれる葉が累積値を読んでよい         | `reads-acc`、Rust のテスト                           | 検出（機械的な検出だけ）。`reads-acc` は 2 を返し、TLC の 2 と同じ。plan の F11 の注のとおり、値では検出できない                                  |
| F12 形の確認の予算切れを `Refused` にする  | `selector_shape_checks_report_their_budget`          | 検出。`a_selector_fold_reports_its_budget_instead_of_a_refusal` も失敗                                                                            |

F13 は plan が Stage T の後に外した。`if` の連鎖を loop でたどる規則は 40 個の腕の対照（`a_long_case_chain_is_walked_in_a_loop`）と code review にだけ支えられていて、実行して検出できる対照はない。これは plan に書かれたとおりで、評価では確かめていない。

## 互換性

| 対象                       | 比べたもの                                                                                                                                | 結果                                                                                  |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| fold の fixture            | 既存 85 ログの sha256 と byte、`expected.json` の既存 85 行、各行の status・値・文言・trace                                               | 差 0。新しい 30 行の追加だけ                                                          |
| 受理と拒否の 30 行の全経路 | before と after の 82 経路の応答（status・work・値・文言）                                                                                | 変わったのは受理の 12 行の 36 経路だけ                                                |
| 0089 の観測の 84 入力      | v1・v2 の 168 セルの status・work・拒否の文言。before と after を同じ手順で新しく測った                                                   | 差 0（accepted 56、refused 21、other 7、v1 と v2 で work が違う 56 は before と同じ） |
| 完全応答 corpus            | 11 入力・IR v1/v2・native/Wasm・各 4 iteration の 264 比較、492 の応答 byte 比較                                                          | 差 0。work を含む                                                                     |
| 時間論理                   | 156 モデル・1,560 要求・4,680 の応答 byte 比較（native/Wasm の before と after）                                                          | 差 0                                                                                  |
| 変えない source            | `crates/rtla/src`・`crates/rtla-compiler/src`・`crates/rtlc/src/ir.rs`・`packages/idealis/src`・`crates/idealis-core/src`                 | 基準・評価の開始時・終了時で同じ（[sources](../runs/0130-audit/sources.json)）        |
| 変わった source            | `crates/rtlc/src` の 4 ファイルだけ（`safety_expressions.rs`・`safety_fold_order.rs`・`safety_values.rs`・`safety_prepared.rs` のテスト） | plan が許した範囲                                                                     |

## 新しい経路の費用

`0130-new-path`。64 要素の集合を、選ばれる要素が 1 個のものと 64 個のもの（`SharedDomain`）で畳む Next を、同じ大きさの整数の集合と並べて測った。release、1 セル 400 回の中央値、3 回の中央値。判定には使わない。

| IR  | 状態数 | 整数・1 個            | variant・1 個            | 整数・64 個           | variant・64 個           |
| --- | ------ | --------------------- | ------------------------ | --------------------- | ------------------------ |
| v1  | 1      | work 133、3.6 µs      | work 8,645、127.9 µs     | work 133、3.2 µs      | work 10,664、125.4 µs    |
| v1  | 64     | work 8,323、127.4 µs  | work 545,027、7,439.5 µs | work 8,323、116.2 µs  | work 678,212、7,560.5 µs |
| v2  | 1      | work 325、21.2 µs     | work 8,774、154.8 µs     | work 325、19.5 µs     | work 10,856、156.2 µs    |
| v2  | 64     | work 20,611、454.9 µs | work 553,283、7,900.5 µs | work 20,611、430.8 µs | work 690,500、8,266.0 µs |

- 状態数 64 / 1 の work の比は 62.6〜63.6 で、64 を超えない。時間の比は variant で 51.0〜60.3 倍、整数で 21.5〜36.3 倍。判定を状態ごとにやり直す費用は出ていない。
- 状態 1 の時間は、variant が整数の v1 で 35.5〜39.2 倍、v2 で 7.3〜8.0 倍。work は v1 で 65〜82 倍、v2 で 27〜33 倍。要素ごとの走査（文字列・record の理由の探索）と、元の集合の比較可能性の確認（要素数の 2 乗）を含み、`Selector` の経路そのものの費用は分けていない。
- variant の集合は before で拒否されるので、before の時間はない。整数の集合は今の経路のままで、work は before の完全一致の対象。

測定開始時の load average は 2.96（1 分）で、3 回の測定の前に 2.7、2.3、2.2 だった。

## recipe

| recipe                                                           | exit  | 結果                                                                                            |
| ---------------------------------------------------------------- | ----- | ----------------------------------------------------------------------------------------------- |
| `just check`                                                     | 0     | `vp check` は 0 errors、2 warnings（Stage T の記録にある既存の 2 件）。vitest 79 件、node 79 件 |
| `just wasm-test`                                                 | 0     | node 24 件、vitest 24 件                                                                        |
| `just safety-test`（再実行）                                     | 0     | 2,113 件                                                                                        |
| `just rtlc-test`                                                 | 0     | fmt・clippy `-D warnings`、cargo 460 件                                                         |
| `just compiler-test`                                             | 0     | fmt・clippy `-D warnings`、cargo 273 件                                                         |
| `just quint-test`                                                | 0     | 38 件                                                                                           |
| `just portable-build` / `just portable-test`                     | 0 / 0 | cargo 815 件、node 3・22・9 件                                                                  |
| `just support-check`                                             | 0     | 構造とリンク                                                                                    |
| `just evaluate evals/runs/0130-evaluate`                         | 0     | 証拠を保存                                                                                      |
| `just replay-evaluation evals/runs/0130-evaluate/witnesses.json` | 0     | 6 schedule を再生し、修正版は通過                                                               |

[コマンドと load](../runs/0130-audit/commands.tsv)

## 評価で見つけたこと

1. **F8・F9 を plan の文面どおりに植えると、fold の callback 自身の `call` に効く。** IR v2 の fold の body は `call(d, [bound 0, bound 1])` で、評価はこの `call` にも `callee_references` を使う。F9（引数に累積値があれば callee のどの `parameter` も累積値とみなす）を共有の関数に植えると、callback の要素の parameter まで累積値になり、`record-index-mismatch` の入れ子の `call` は引数が累積値を読むので `Invalid fold selector call` になって拒否される（植えた写しでエラーの文言を確かめた）。このため、plan が挙げた行とテスト（`record-index-mismatch`、`near_misses_of_a_kept_call_are_refused`）は F9 で失敗せず、拒否のまま正しい理由でなく別の理由で通る。F9 はほかの Rust の 5 件と 6 行で検出されるので、故障は見逃していない。入れ子の `call` だけに効くよう植えた F9b では、plan が書いた値（3、TLC は 107）になり、挙げたテストが失敗する。F8 も同じで、F8b で plan の値（3、TLC は 4）になる。plan の F8・F9 の列は、F8b・F9b を指すと読むのが正しい。product の変更は要らない。
2. **`regression-test.ts` の「TLC regression」の loop は IR v1 だけを見る。** v2 だけで効く故障（F8b・F9b）は、「fold independence agrees across frontends, IR versions and checkers」の版をまたぐ比較と、Rust のテストが検出する。これも plan の検出の列と矛盾しない。
3. **plan の sha256 が凍結の記録とずれている。** Stage T の `frozen.txt` の plan の行は、Stage T の時点の sha256（`e7931552…`）を持つ。plan は Stage T の後に「Stage T で見つけた条件の変更」を足して改訂され、今は `dcb2c15e…`。それ以外の 120 件はすべて一致した。plan の本文は、この改訂を Stage I の前の条件の変更として記録している。
4. **plan のファイルは git の追跡の外にある。** 作業環境の global な ignore の規則（`plans/`）に当たり、`git status` に出ない。ほかの plan は追跡されているので、commit するときは追加する必要がある。
5. **Stage T の最初の red の実行は失敗した。** scratch の before の木に `evals/runs` がなく、`regression-test.js` が起動前に `evals/runs/0015-development-final/inputs.json` を開けなかった。Rust の部分は通った。木に `evals/runs` を結んで同じ手順で流し直し、その結果を `0130-red` に保存した。最初の実行の出力は同じ名前の log が上書きされ残っていない。

## 記録

runs（すべて manifest に plan の sha256 を持つ）:

- [0130-red](../runs/0130-red/result.json): before の Red。Rust 10 件・TS 18 件の失敗の一覧と、拒否の文言（record 11 行、文字列の `tuples` 1 行）。
- [0130-tlc](../runs/0130-tlc/result.json): 30 行の採取の値と、採取し直した結果。
- [0130-paths](../runs/0130-paths/result.json): 30 行の全 82 経路の before と after。
- [0130-grid](../runs/0130-grid/result.json): 168 セルの before と after。
- [0130-corpus](../runs/0130-corpus/reduced.json)・[0130-corpus-summary](../runs/0130-corpus-summary/result.json): 完全応答 corpus。42 MB の生の出力は消し、数・byte 数・digest を残した。
- [0130-temporal-parity](../runs/0130-temporal-parity/reduced.json): 時間論理。2.4 MB の結果と manifest は消し、byte 数・digest を残した。
- [0130-new-path](../runs/0130-new-path/result.json): 新しい経路の費用。
- [0130-faults](../runs/0130-faults/result.json): 14 の植え方（F1〜F12 と F8b・F9b）。
- [0130-evaluate](../runs/0130-evaluate/summary.json): `just evaluate` の証拠。
- [0130-audit](../runs/0130-audit/commands.tsv): コマンド、source の digest、Criterion の条件。

ledger には `0130-*` の行を足した。`0130-corpus` と `0130-corpus-summary` の 2 行は corpus の driver が書いた行をそのまま残し、ほかは評価の記録として足した。`just evaluate` は ledger に行を足さなかった。

## 実行しなかったもの

- **Criterion と ABBA**: 条件に当たらないため（上の 2）。
- **`just mutation`**: 変更が `packages/idealis/src` と `examples/durable-counter.ts`・`conformance.ts` に及ばず、mutation の対象（`mutator.config.json`）と、その test runner が読むテスト（`tests/core.vitest.test.ts`）を変えていないため。
- **`just browser`**: 任意。
- **`just runtime-build` / `just runtime-test`**: `evals/experiments/rust-probe` を変えていないため。
- **`just support-sync`**: Jev の助言で、必須ではない。`support-check` は通った。
- **F13**: plan が外した。
- **`operator-sharing-depth-test` の単独実行**: 再実行の `just safety-test` が通ったため。

## main（#138）との統合

変更を main の cf525ec8（#138: work の計数器と予算を u32 から u64 にした）の上に載せ直した。

- **衝突**: `evals/README.md`（先頭の iteration の一覧に 0129 と 0130 の行が両方入る）と `evals/runs/ledger.jsonl`（末尾に 0129 の行と 0130 の行が両方足される）の 2 件だけ。どちらも両方の側を残し、0129 の側を先、0130 の側を後に並べた。製品のコードとテストは衝突なく当たった。
- **テストの型の修正**: 不要だった。#139 が足したテストは `complete.work` を `bounds(...)` に渡すだけで、型は推論で u64 になり、コンパイルは通る。値と期待値は変えていない。
- **再検証**: 統合した木で `cargo fmt --check`・`clippy -D warnings`・`cargo test --all-targets --locked`（rtlc・rtla-compiler・idealis-core・idealis-check）、`cargo test --test fold_order`（rtlc）、`just rtlc-test`・`compiler-test`・`portable-test`・`safety-test`・`wasm-test`・`frontier-safety-test`・`cache-test`・`expansion-test`・`work-width-release`・`check` がすべて exit 0。
- **再実行しなかったもの**: 互換性と故障の証拠（0130-red・paths・grid・corpus・temporal-parity・faults・new-path）は統合前の基準 0d2fca12 で採ったもので、統合後には再実行していない。work の値は u32 の時代のもので、統合後の再検証はテストの合否だけを確かめた。

## レビュー（PR #142）への対応

2026-11-30。CodeRabbit の 9 件（inline 8 件、review の本文の outside-diff 1 件。`SUPPORT.md` の 1 件は 2 つの指摘を含むので、指摘は 10 個）を、コードと plan に照らして分類した。A は PR の欠陥で直した、B は正しいが plan の範囲外か既存の挙動なので直さない、C は指摘が正しくない。

| 指摘                                                                            | 分類 | 変更と根拠                                                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------- | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `safety_expressions.rs` の `Kept` で引数の request の work と入れ子の確認を使う | B    | 変更なし。plan の「経路の評価」は、R の参照に着けば評価せずに `Kept` を返すと定める。累積値は要求されず、work は実際に行った評価を数える。結果は変わらず、ordinary の評価が使う work と入れ子の確認を省くだけで、TLC と同じ結果になる理由に影響しない。評価を足すと、受理した入力の work が plan の値から変わる。                        |
| `safety_expressions.rs` の条件の `CHOOSE` が文字列の順序に依る                  | B    | 変更なし。fold の外でも `CHOOSE` の文字列の選び方は rtlc の既存の対応範囲で、plan の「選ばれる葉の値の評価そのものが TLC と一致することは、fold の順序と独立な今の rtlc の対応範囲による」に当たる。fold の外の `CHOOSE` を含めて直すので、別の issue にする（立てるのは owner の確認の後）。                                            |
| `safety_fold_order.rs` の root の `call` を 64 段に数える                       | C    | 変更なし。plan の「Stage T で見つけた条件の変更」の 3 が、上限の深さを「fold の callback の body より下で入れ子になる `call` の node の数。v2 で fold の body から callback を呼ぶ `call` は数えない」と定める。`the_known_ir_version_differences_are_pinned` が 64 で受理、65 で拒否を固定する。`SUPPORT.md` に、数えないことを足した。 |
| `safety_values.rs` の `without_text` が collection の entry に work を使わない  | A    | Red: `the_selected_shape_check_charges_every_entry_of_a_wide_value`。幅 10・110・1110 の整数の列だけが違う 2 つの record を選ぶ fold で、work の差が 600 と 6000 になり（期待は 1000 と 10000）、失敗した。修正: cell の members と key・値の数だけ、`visited` の確認の後に work を使う。Green: 同じテストが通る。                       |
| `SUPPORT.md`: 違う値の制約                                                      | A    | 「同じ domain で 1 つの key の値だけが違い、その違う値が（入れ子の中も含めて）文字列・record を含まない場合」と書いた。                                                                                                                                                                                                                  |
| `SUPPORT.md`: 選ばれない枝は累積値そのものを返す                                | A    | 「条件が累積値を読まず、選ばれない枝が累積値そのものを返し、選ばれる枝が累積値を読まない」に直した。                                                                                                                                                                                                                                     |
| `capture.mjs`: 重複する名前                                                     | A    | 名前の重複の検査を、引数の解釈の直後（TLC の digest の確認より前）に移し、一覧をまたいだ重複も止める。Red: `node capture.mjs foldIndependentControls foldIndependentControls` が重複を指摘せず、先へ進み TLC の環境の確認で止まった。Green: `fold-independent-count-records is named more than once` で止まる。                          |
| `README.md`: capture の command                                                 | A    | 一覧名を引数に足し、selector の採取の一覧名と `TLC_VARIANTS` を書いた。                                                                                                                                                                                                                                                                  |
| iteration の `regression-test` の最初の log が上書きされた                      | B    | 変更なし。最初の実行の log はすでに残っておらず、「評価で見つけたこと」の 5 が「同じ名前の log が上書きされ残っていない」と欠落を明記している。再実行の結果は `0130-red` に別の run として残る。run は編集しない規則なので、過去の記録は書き換えない。                                                                                   |
| outside-diff: root の `call` が正規の並びでないと selector の解析を使わない     | A    | plan の条件を変えた（plan の「CodeRabbit のレビューの後に変えた条件」の 1）。Red: `a_root_call_that_does_not_pass_the_fold_slots_in_order_is_still_walked`。引数を入れ替えた root と、累積値を capture で渡す root が、順序の拒否で失敗した。Green: 受理し、結果が一致して対照は失敗する。累積値を読む形は拒否のまま。                   |

follow-up の issue の候補は `CHOOSE` の文字列の順序の 1 件（issue は立てていない）。

確認（この対応の後の木）: rtlc と rtla-compiler の `cargo fmt --check`・`clippy -D warnings`・`cargo test --all-targets --locked` は exit 0（468 件、273 件）。`just safety-test`（2,133 件）・`just wasm-test`（24 件）・`just portable-test`・`just check` は exit 0。

### 2 回目のレビュー（review 6106251206、5e71a78f3）

撤回された 3 件と別 issue（#147）に移した 1 件を除く、3 件が残った。すべて A。

| 指摘                                              | 分類                          | Red と変更                                                                                                                                                                                                                                                                                                   |
| ------------------------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 並びの違う root の `call` が上限の深さを 1 つ使う | A（1 回目の修正が入れた欠陥） | Red: `the_call_limit_below_a_reordered_root_call_is_the_same_as_below_a_canonical_one`。引数を入れ替えた root の下に 64 個の `call` がある fold が、順序の拒否で失敗した。変更: root の引数から R を作り、callee の body を深さ 0 からたどる。65 個は拒否のまま。                                            |
| 選ばれる形のたどりの要約が指数的に増える          | A                             | Red: `a_selector_walk_over_many_reference_layouts_is_bounded`。R' が 2 通りに分かれる 16 段の連鎖が、受理されて完了した（期待は拒否）。3 段は受理。変更: 要約の数に 4 × 定義の数 + 64 の上限を置き、超えたら `Dependent`。正規の並びと並びの違う root が同じたどりを使うので、両方に効く。                   |
| `without_text` が予算を使う前に確保する           | A                             | Red: `a_shape_check_with_too_little_budget_does_not_allocate_for_the_width`。幅 20,000 で、予算が 6 割と 7 割の 2 回の確保量の差が 640,295 byte で、上限 480,000 を超えて失敗した。変更後は 320,264 byte。変更: 幅を先に work に使ってから、子の確保と走査を行う。`differing_key` の組の確保も同じ順にした。 |

残る 320,264 byte は、この 2 つの予算の間にある別の段の確保で、幅に比例する。形の確認の外にあり、この指摘の範囲外とする。

## main（#157）との統合

2026-11-30。PR の merge ref の CI が、`a_selector_over_a_source_with_mixed_field_kinds_is_refused` で失敗した。main の #157（record の集合で、同じ domain の record の同名 field が違う kind の値を持つと集合の構築で拒否する）が、この入力を fold の前の集合の構築で TLC と同じ `Incomparable TLA values in record fields` で拒否するようになったためで、テストの期待は順序の拒否（records）のままだった。main を merge commit で取り込み、ローカルで同じ失敗を再現した。

- **変更**: 同じ domain の record の kind の混在の期待を、`Incomparable TLA values in record fields` にした。入力は変えず、ほかの assertion（モデル値の期待を含む）は変えない。selector の形の確認と順序の拒否の挙動は変わらない。
- **目的の維持**: 入力は fold に入る前に拒否される。selector がこの集合を受理しないという目的は、拒否の文言が変わっても保たれる。
- **fold の形の確認に届く別の構築**: 探したが、見つからなかった。`\cup` で 2 つの集合をつなぐ形は、構築のときに同じ文言で拒否される。tuple に包んだ record の混在は `Incomparable TLA values` で、fold の前に拒否される。domain の違う record（`[tag, v]` と `[tag, v, x]`）の同名 field の混在は、選ばれた要素が 1 個なので受理される。これは #157 が #113 に残した、domain の違う record の比較で、この PR の範囲外にある。
- **確認**: rtlc の cargo test 471 件、rtla-compiler 279 件。

## 3 回目のレビューへの対応

2026-11-30。CodeRabbit の残り 3 件を分類した。

| 指摘                                                       | 分類          | 変更と根拠                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------------- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `equal` が work を使わず、共有する値で指数的に増える       | B             | 変更なし。`equal` は既存の関数で、`&self` を取り、多くの呼び出しから使われる。値は構築のときに内容で intern されるので、同じ内容は同じ参照で、`left == right` の確認で返る。違う参照の 2 つの値は、等しい子を順に飛ばし、最初に違う子 1 つだけに入るので、費用は根から葉への 1 本の道の幅の合計で、木に展開されない。この PR が足す呼び出し（`differing_key`、`fits_shape`）は、選ばれた要素ごとに 1 回で、要素ごとの tick と cell の幅の work の後に呼ぶ。幅の広い値の道の走査は work に数えない。これを数えるには `equal` を `&mut self` にして全呼び出しを直す必要があり、この PR の範囲を超える。follow-up の issue の候補（`equal` の work の計数。issue は立てていない）。 |
| SUPPORT.md: selector と union の fold のエラーの規則の違い | A（文書）     | 差は意図である。plan の R3 が、入れ子の上限を資源の上限として selector の経路で素通しすると定め、`a_selector_fold_reports_its_budget_instead_of_a_refusal` と `a_selector_body_error_turns_into_the_order_refusal` が固定している。SUPPORT.md に、selector の fold の例外と、足す fold では入れ子の上限のエラーも拒否になることを書いた。                                                                                                                                                                                                                                                                                                                                        |
| 測定済みの run のうち、review の変更より前のもの           | A（文の追加） | 再測定は軽くない（corpus・grid・paths・faults・new-path の全部が要る）ので、文を足す。下を参照。                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

**review の変更より前の run**: 上の判定の表と `0130-red`・`0130-tlc`・`0130-paths`・`0130-grid`・`0130-corpus`・`0130-temporal-parity`・`0130-new-path`・`0130-faults` は、基準 0d2fca12 で採った記録で、review の後の変更（並びの違う root の `call` の解析、形の確認の幅の work、要約の数の上限、入れ子の上限の数え方、main の #157 による拒否の文言の変更）の前のものである。これらの run は、受理した入力の work（形の確認の幅の分だけ増えた。100 要素の差が 600 から 1,000）と、上限で拒否される入力の判定を再測定していない。合否は、統合後の木の `fold_order` のテスト（471 件）と recipe の exit 0 で確かめた。run は編集していない。
