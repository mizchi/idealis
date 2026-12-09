# 0157: 値の型、遷移の性質、部品の接続を、それぞれ別の課題で測る

[0156](../iterations/0156-ideal-payload-docs.md) までの結果では、代理読み手の点が動いたのは、資料に答えの例がない構文を使う課題（0155 の `payload`）だけだった。この計画は、まだ課題にしていない3つの型を、それぞれ独立した課題として `writing4` に加え、型ごとに資料の空白を探す（ユーザーの指示、2026-12-07）。

基準の資料は eval/ideal-findings の 490cd7d7e（0156 の後の資料の変更を含む）。

## 課題と採点（結果を見る前に固定）

- 課題は3つ（`writing4/tasks.md`、要件だけを示す）。1課題に1つの型を当てる:
  - V7 返金: `data` の値の型、`where` の制約、レコードの構築とフィールドの読み出し。別々の引数から組み立てたレコードが `where` に反すると、その値は除かれず `Declarations` の違反になる（参照モデルを作る途中で rprob と explicit で確かめた）。返金額の上限を guard に書かないと、ほかの問いが `unknown` になる。
  - V8 担当の引き継ぎ: `transition … on 操作` で、前状態で読んだ値（前の担当者）を後状態のキーに使う性質。`let previous = before(t.owner)` でも、`before(t.owner).after(load)` でも書ける。誤りを再現する操作 `sloppyHandover` に同じ性質を書かせ、`violated` になるかで中身のない性質を見分ける。
  - V9 受付と処理の部品: `.component.json`、ポートの読み書き、名前空間、同じ部品の二度の接続、`model.project.json`、接続後の名前（`left_done`）。部品の性質は接続先の状態で評価され、受付の取り下げで処理側の `@OnlyFromInbox` が破れる。資料の例は `examples/model-patterns/offline-merge/two-stores/` だけで、答えの形はこの例に近い。
- 参照モデルと隠した性質は `writing4/reference/`（V9 は `reference/intake/` のディレクトリ）。どの問いも rprob と explicit で同じ判定。参照は 40/40。対照（V7 の上限の guard の欠落と減額の下限の誤り、V8 の外し忘れと性質の誤り、V9 の受付箱を確かめない処理と記録も消す取り下げ）は 23/40（V7 3/14、V8 11/13、V9 9/13）。
- 採点は `grade_writing.py <checker> <run> writing4`。V9 は、読み手のディレクトリを一時領域に写し、`system.ideal` の末尾に隠した性質を足して `model.project.json` を rprob で検査する。この変更の前後で、0156 のモデルの採点結果は記録と一致した。
- 読み手は 0156 と同じ人物像 A・B・C の新しい subagent 3人。読んでよい資料はチートシート、チュートリアル、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/`、`writing4/tasks.md`。作業用の worktree から `writing*/reference` を外す。

## 判定

- 新しい課題の基準を作る回で、資料は変えない。型ごとに判定する。
- 課題ごとに、3人とも満点なら、その型では資料の空白が点に出なかったと記録する。
- 満点を外した課題は、落とした問いごとに原因（資料の空白・誤り、要件の読み違い、課題文の曖昧さ）を分類する。資料に原因があり2人以上に共通するものを、次の資料変更の候補にする。課題文の曖昧さが原因なら課題の欠陥として記録し、点から除いた値も示す。
- 指摘は課題ごとに集め、2人以上が挙げた点を次の資料変更の候補にする。
- 代理読み手3人の結果で、人の読みやすさは測らない。

## 記録

- `evals/runs/0157-ideal-three-patterns/` に `models/<読み手>/refund.ideal`・`handover.ideal`・`intake/`、`reviews/<読み手>.md`、`writing-grades.json`。上書きしない。
- 結果は `evals/iterations/0157-ideal-three-patterns.md`。
