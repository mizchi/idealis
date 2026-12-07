# 0151: 読み手にモデルを書かせ、検査器で採点して資料を直す

[0148](../iterations/0148-ideal-clarity.md) と [0149](../iterations/0149-ideal-rules.md) では、判定を予測するクイズが満点に張り付き、資料の改善を点で示せなかった。この計画は、読み手に仕様からモデルを書かせ、検査器で採点する。書く課題は、読むだけでは気づかない誤り（`+` と `++` の取り違え、整数の範囲、公平性、join の向き、`update` の書き方）を点に出す。

基準の資料は `eval/ideal-clarity` の 66696b626（0150 の後）。課題と採点はこの計画の commit で加える。

## 課題と採点（結果を見る前に固定）

- `evals/experiments/ideal-clarity/writing/tasks.md` の4課題（W1 貸出、W2 再試行、W3 仕事の処理、W4 権限）。名前と規則を指定し、読み手は1課題に1ファイルを書く。
- 採点は `grade_writing.py`。書いたモデルの末尾に `writing/reference/hidden-<課題>.ideal`（指定した名前だけを使う性質）を足し、rprob で全部の問いを検査する。参照モデルに同じ性質を足したときと判定が一致した問いを1点とする。合計45点。構文や型の誤りで読めないモデルは、その課題が0点。
- 対照: 参照モデルは 45/45。`+` と `++` の取り違え、上限の判定の抜け、`weak` と `strong` の取り違え、取り消しでの外し忘れを入れた誤りの版は 22/45（scratchpad で確認）。

## 読み手

- 0148 と同じ3人の人物像（A: TLA+ / Alloy の利用者、B: 形式手法を使ったことのないバックエンド開発者、C: DDD の設計者）。回ごとに新しい subagent。
- 読んでよいもの: 対象の commit の worktree の `docs/ideal-tutorial.md`、`crates/idealis-model/CHEATSHEET.md`、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/`、`evals/experiments/ideal-clarity/writing/tasks.md`。
- 読まないもの: 実装、テスト、`evals/` のそれ以外（参照モデルを含む）。検査器を実行しない。
- 書いた後に、迷った点と資料の変更の提案を返す（場所、何に迷ったか、重さ）。

## ループ

1. 変更前（66696b626）の資料で3人に書かせて採点する。
2. 失敗した問いと指摘から、資料の変更を選ぶ。基準: 2人以上が同じ問いを落としたか同じ点を挙げ、資料の空白や誤りに原因がある。構文や検査器の挙動の変更は、この計画では取り入れず、ユーザーの判断として記録する。
3. 変更後の資料で新しい3人に書かせて採点する。課題、参照、採点は変えない。

## 判定（結果を見る前に固定）

- `adopt`: 変更後の合計点が変更前より6点以上高く（135点中）、どの人物像も3点以上は下がらない。読めないモデルの数が増えない。
- `hold`: 差が ±5 点以内。
- `reject`: 合計点が6点以上下がる。
- 3人ずつの比較で、読み手のばらつきが大きい。課題ごとの失敗の中身を記録し、点の差だけで結論しない。

## 記録

- `evals/runs/0151-ideal-writing/before/` と `after/` に `models/<読み手>/<課題>.ideal`、`reviews/<読み手>.md`、`writing-grades.json`。上書きしない。
- 結果は `evals/iterations/0151-ideal-writing.md`。
