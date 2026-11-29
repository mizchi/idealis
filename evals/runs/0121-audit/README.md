# 0121-audit

[0121](../../iterations/0121-call-by-need.md) の評価の段の記録。plan が 1 つずつ挙げる run（`0121-tlc`、`0121-oracle`、`0121-sweep`、`0121-paths` ほか）は、0119・0120 と同じく、この 1 つの run のサブディレクトリにまとめた。host の絶対パスとユーザー名は placeholder（`<scratch>`・`<after>`・`<before>`・`<oracle>`・`<oracle-after>`・`<mise>`・`<home>`・`<user>`・`<tmp>`）に置き換えてある。binary・ツールの install・build の出力・依存の build log は含まない。

- `commands.tsv`: 測った command ごとの開始・終了時刻、load average、終了コード、結果（`ok`・`failed`・`rss-cap`・`timeout`・`disk-floor`）、process の木の最大 RSS（0.25 秒おきの polling。それより短い command は 0 になる。掃引の RSS は別に `/usr/bin/time -l` で取った）、wall 秒。すべて `audit-0121/run.py`（RSS 4 GiB の上限、30 分、disk の床 30 GiB）の下で流した。測定は 1 つずつ流した。
- `reduced.json`: `evals/runs` から取り除いた出力（`0121-corpus`・`0121-tlc-diff`・`0121-temporal-parity`）と、`target/0121-audit-raw`（git の対象外）の file 数・byte 数・digest。
- `SHA256SUMS`: この directory の file の sha256。`shasum -a 256 -c SHA256SUMS`。

## 失敗した行

| 行 | 内容 |
| --- | --- |
| `paths-*`（rss-cap、10 行） | 4 経路の最初の run。v1 の IR が大きすぎて 4 GiB の RSS の上限に届いた。v1 を省く N を決め、側ごとに process を分けて取り直した（`paths-<side>-other`・`-v1`・`-v3`・`-v2`・`-v4`・`-val`）。合格に数えていない |
| `fault-*`（`outcome=failed`、20 行）、`memo-copy-*`（4 行） | 故障版が対象の対照を失敗させた行。失敗が期待どおり（`faults/summary.txt`）。故障版を入れていない基準の行（`fault-F-none-*`）は成功 |
| `freeze-before-kernel`・`freeze-after-kernel` | 出力先の親 directory が無く失敗。`-r2` の行が採用した run |
| `s-safety-test`・`s-check`・`s-wasm-test`・`s-portable-test`・`s-wasm-vitest` | 既存の test の期待値、整形、`vp check`。内容は iteration の「既存の suite と recipe」 |
| `n-support-plan`・`support-plan-head`・`support-plan-head-r2` | `just support-plan` が `excerpt-budget` で終了コード 3。`support-plan-head-r2`（HEAD の tree を git の scratch repo にしたもの）で同じ結果。`support-plan-head` は git の repo でなく失敗した |
| `r8-before-red`・`r9-before-red` | 期待どおりの Red。before の binary を in-place の位置に置いて、Node の contract を流した |

## 内訳

| directory | 内容 |
| --- | --- |
| `checks/` | 道具の version、protected な path の sha256（開始時の before と worktree、終了時）、4 つの binary の sha256、frozen の sha256 の確認（開始時は 40 件が一致、終了時は評価の段で再生成した 3 件だけが異なる） |
| `oracle/` | 観測用の複製の patch 2 つ（再生成後）と、自己検査・予測の比較・self-test の出力 |
| `paths/` | 4 経路の比較の集計（`analysis.json`）と、v1 を省いた 27 入力 |
| `sweep/` | 掃引 A・B の 129 セル（状態・work・終了・最大 RSS） |
| `tlc/` | 固定 TLC の 37 入力の結果と rtlc との照合 |
| `faults/` | 故障版の patch（scratch copy との diff）と、失敗した test の要約 |
| `stack/`、`wasm/`、`cli/`、`go/` | stack・Wasm の上端・CLI・Go |
| `parallel/` | 20 回の標本（native の `check-safety-parallel`） |
| `kernel/` | Criterion の kernel（初回の ABBA と、`v2-call` の再確認）の集計と manifest |
| `memo-copy/` | memo の複製の観測 |
| `suite/` | `just mutation` の出力。ほかの recipe の結果は iteration に書いた |
| `evaluator-corpus/`、`temporal/`、`tlc-diff/`、`safety/` | 既存の suite の集計 |

台帳（`evals/runs/ledger.jsonl`）に足された行の run ID は `0121-safety`・`0121-loop-development`・`0121-loop-confirmation`・`0121-kernel-summary`・`0121-abba-1-summary`・`0121-corpus`・`0121-corpus-summary`・`0121-tlc-diff` である。`just evaluate` は台帳に行を足さない。`just safety-eval` が書いた `0121-safety/` は `target/0121-audit-raw/0121-safety` に移した。

評価の途中で消した行（`tsc-build` の最初の失敗、`bench-inputs` の最初の失敗）と、破棄した最初の掃引（wrapper なし）は、`commands.tsv` に載っていない。iteration の「plan からの逸脱」に書いた。
