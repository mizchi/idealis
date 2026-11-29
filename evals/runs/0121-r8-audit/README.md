# 0121-r8-audit

[0121](../../iterations/0121-call-by-need.md) の r8 の評価の記録（plan r8、sha256 は `plan.sha256`）。host の絶対パスとユーザー名は placeholder（`<scratch>`・`<raw>`・`<after>`・`<java>`・`<toolchains>`・`<home>`・`<user>`・`<tmp>`）に置き換えてある。局所モデルの要求の path と ID は記録していない（`0121-r8-local-grid` を見る）。binary・build の出力は含まない。

- `commands.tsv`: 測った command ごとの開始・終了時刻、load average、終了コード、結果、最大 RSS、wall 秒。RSS 4 GiB の上限、30 分の上限、disk の床 30 GiB の watchdog の下で、1 つずつ流した。
- `checks/`: 道具の version、保護する path の sha256（開始時と終了時）、2 つの frozen の一覧の終了時の確認（開始時にも同じ確認をした）、plan の sha256、binary の sha256。
- `reduced.json`: リポジトリの外へ移した出力（`0121-r8-corpus`・`0121-r8-temporal-parity`・`0121-r8-tlc-diff`・worktree の root に出た `0121-r8-safety`）の digest。
- `SHA256SUMS`: この directory の file の sha256。

## 失敗した行

| 行 | 内容 |
| --- | --- |
| `r8-decision-run`（終了コード 2） | 判断の比較の tool は、判断が 0 件の request を 1 件ずつ拒否する（446 のうち 338）。不一致は 0、応答の不一致は 0。判断のある 108 件は `decision/summary-nonzero.txt`。拒否の一覧は `decision/refused-zero-decision.txt` |
| `r8-fault-*`（failed） | 故障版が対象の test を失敗させた行。期待どおり（`faults/summary.txt`）。基準の `r8-fault-F-none-*` は成功 |
| `r8-memo-copy-copy-first` ほか 3 行 | 故障版が対照を失敗させた行。期待どおり |
| `r8-size-before`・`r8-size-r8` | 型の path が誤りで compile に失敗した最初の試行。`r8-size2-*` が採用 |
| `r8n-support-plan`（3） | 基点でも同じ（r7 の記録 `0121-r7-audit/suite/support-plan-before.txt`） |
| `r8-final-check`（1） | worktree の root に `just safety-eval` が書いた `0121-r8-safety/` の整形の指摘だけ。移した後の `r8-final-check-2` は 0 |
