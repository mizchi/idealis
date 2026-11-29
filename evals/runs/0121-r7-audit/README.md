# 0121-r7-audit

[0121](../../iterations/0121-call-by-need.md) の r7 の評価の記録。plan（`evals/plans/0121-call-by-need.md` r7、sha256 は `plan.sha256`）が挙げる run の内容は、この 1 つの run のサブディレクトリにまとめた。host の絶対パスとユーザー名は placeholder（`<scratch>`・`<raw>`・`<after>`・`<toolchains>`・`<home>`・`<user>`・`<tmp>`）に置き換えてある。binary・ツールの install・build の出力・依存の build log は含まない。局所モデルの要求の path と ID は記録していない（`0121-r7-local-grid` を見る）。

- `commands.tsv`: 測った command ごとの開始・終了時刻、load average、終了コード、結果（`ok`・`failed`・`rss-cap`・`timeout`・`disk-floor`）、process の木の最大 RSS（0.25 秒おきの polling。それより短い command は 0 になる。掃引の RSS は別に `/usr/bin/time -l` で取った）、wall 秒。`audit-0121/run.py`（RSS 4 GiB の上限、30 分、disk の床 30 GiB）の下で流した。測定は 1 つずつ流した。Criterion は `kern.sh`（scratch）を通した。
- `manifest.json`・`plan.sha256`: 従った plan の sha256 と基点。
- `reduced.json`: `evals/runs` から取り除いた出力（`0121-r7-corpus`・`0121-r7-corpus-2`・`0121-r7-tlc-diff`・`0121-r7-temporal-parity`）と、`target/0121-r7-audit-raw`（git の対象外）の file 数・byte 数・digest。`0121-r7-corpus` は最初の失敗した試行が作った、plan の写しだけの directory。
- `SHA256SUMS`: この directory の file の sha256。

## 失敗した行

| 行 | 内容 |
| --- | --- |
| `freeze-*-kernel`（3 行） | bench の binary が `deps/` に無く失敗。`-r2` の行が採用した run |
| `memo-copy-copy-first`・`-partial-copy`・`-keys-uncounted`・`-temp-keys` | 故障版が対象の対照を失敗させた行。失敗が期待どおり |
| `fault-*`（`outcome=failed`） | 故障版が対象の test を失敗させた行。期待どおり（`faults/summary.txt`）。基準の `fault-F-none-*` は成功 |
| `freeze-*-corpus`・`corpus-r7`・`corpus-summary-r7`、`corpus-r7-r2`・`corpus-summary-r7-r2` | 出力先の親 directory が無い、次に run ID が最初の失敗で作った directory と衝突。`corpus-r7-r3` が run `0121-r7-corpus-2` として採用した run |
| `n-support-plan` | `just support-plan` が `excerpt-budget` で終了コード 3。基点の clean な tree でも同じ（`suite/support-plan-before.txt`） |
| `final-check` | `just check` が frozen の plan の md の整形で失敗（iteration の「just check」） |
| `final-check-scoped-iteration`・`final-style-check-without-plan` | 範囲を絞った試みで、検査の対象が無いか同じ指摘。合格に数えていない |
| `size-before`・`size-after`・`size-r5after` | 共有の target dir で before の binary を再利用した無効な測定。`size2-*` が採用 |

局所モデルの再実行の最初の 5 行（`grid-*-after`）は、scratch の script の引数の誤りでプロセスが始まる前に失敗した。この 5 行は直した後の再実行の前に `commands.tsv` から消してある（測定ではない）。

## 内訳

| directory | 内容 |
| --- | --- |
| `checks/` | 道具の version、保護する path の sha256（開始時の before と after、終了時）、frozen の sha256 の確認（終了時）、plan の sha256、binary の sha256 |
| `oracle/` | 観測用の複製の自己検査・予測の比較・self-test の出力と、基点に合わせて作り直した patch |
| `paths/` | 4 経路の比較の集計（`analysis.json`）と、r5 の候補 1 の応答との比較 |
| `sweep/` | 掃引 A・B の 129 セル（状態・work・終了・最大 RSS）と閉じた式の確認 |
| `tlc/` | 固定 TLC の 37 入力の結果と rtlc との照合 |
| `faults/` | 故障版の patch（scratch の copy との diff）と、失敗した test の要約 |
| `stack/`、`wasm/`、`cli/`、`go/` | stack・Wasm の上端・CLI・Go |
| `parallel/` | 20 回の標本（native の `check-safety-parallel`） |
| `kernel/` | Criterion の kernel（初回の ABBA、再確認、r5 相当の after との比較）の集計・manifest・load |
| `memo-copy/` | memo の複製の観測 |
| `suite/` | `just mutation` の出力と `support-plan` の出力 |
| `evaluator-corpus/`、`temporal/`、`tlc-diff/`、`safety/` | 既存の suite の集計 |
| `size-of.txt`、`x13b-counts.txt`、`x12-x13-observations.txt` | `size_of`、X13b の呼び出しの数、X12・X13・X13b・R11a の観測 |

台帳（`evals/runs/ledger.jsonl`）に足された行の run ID は `0121-r7-*`（`0121-r7-safety`・`0121-r7-loop-development`・`0121-r7-loop-confirmation`・`0121-r7-tlc-diff`・`0121-r7-corpus-2`・`0121-r7-corpus-2-summary`・`0121-r7-*-summary`・`0121-r7-audit`・`0121-r7-local-grid`）、`0121-c1-*-summary`、訂正の行 `0121-r7-ledger-correction`、および `summarize.js` が付けた `0121-r7-` なしの 5 行（訂正の行を見る）である。`just safety-eval 0121-r7-safety` が worktree の root に書いた `0121-r7-safety/` は `target/0121-r7-audit-raw/0121-r7-safety` に移した。
