# 0155: 課題の型を増やす（タグ付きの状態、固定の設定、取り合い）

0151 から 0154 の課題（`writing`・`writing2`）は、enum・集合・関係・列・整数と、引数のない操作の公平性を使う。読み手は満点に張り付き、0154 では課題の答えが資料の例とほぼ同じ形になっていた。この計画は、まだ課題で使っていない型の課題 `writing3` を加え、資料の空白を探す。

基準の資料は eval/ideal-findings の 59837cffc（0154 の資料の変更を含む）。

## 課題と採点（結果を見る前に固定）

- 課題は3つ（`writing3/tasks.md`、要件だけを示す）:
  - V4 文書の審査: `variant` のタグとペイロード、`is`、値の `if`、`Nat` の上限、`eventually` と公平性の判定。
  - V5 入館: `sig` の個体と `scope` の個体数、運用中に変わらない `rel`、`fact`、`fact` で到達できなくなる状態。
  - V6 充電器の取り合い: 引数付きの `leads_to`、`strong a(*)` と `strong a` と `weak a(*)` の違い、空きの数の条件。
- 参照モデルと隠した性質は `writing3/reference/`。どの問いも rprob と explicit で同じ判定。参照は 49/49。対照（V4 の承認者の取り違えと修正回数の上限の欠落、V5 の部屋の定員と `fact` の欠落、V6 の空きの条件の欠落と公平性の誤り）は 24/49。
- 参照モデルを作る途中で、`payload(status, InReview)` は guard に `some payload(…)` を置き `let` に束縛しても `expected one Reviewer` の型エラーになり、別のタグの値の材料にできなかった。参照の `approve()` は値の `if` で書いた。課題文では `approve()` を引数なしのままにし、読み手がこの点でどう書くかを見る。
- 読み手は 0154 と同じ人物像 A・B・C の新しい subagent 3人。読んでよい資料はチートシート、チュートリアル、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/`、`writing3/tasks.md`。作業用の worktree から `writing*/reference` を外す。
- 採点は `grade_writing.py <checker> <run> writing3`。

## 判定

- 新しい課題の基準を作る回で、資料は変えない。
- 3人の合計が 147 点中 141 点以上なら、この課題でも張り付くと記録する。
- 141 点未満なら、落とした問いごとに原因（資料の空白・誤り、要件の読み違い、課題文の曖昧さ）を分類し、資料に原因があり2人以上に共通する問いを次の資料変更の候補にする。課題文の曖昧さが原因なら課題の欠陥として記録し、点から除いた値も示す。
- 指摘は 0154 と同じく集め、2人以上が挙げた点を次の資料変更の候補にする。

## 記録

- `evals/runs/0155-ideal-patterns/` に `models/<読み手>/<課題>.ideal`、`reviews/<読み手>.md`、`writing-grades.json`。上書きしない。
- 結果は `evals/iterations/0155-ideal-patterns.md`。
