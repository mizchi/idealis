# 読み手 A のレビュー（TLA+ / Alloy の実務利用者）

読んだ資料: docs/ideal-tutorial.md、crates/idealis-model/CHEATSHEET.md（「読み方の規則」を中心に）、quiz/ と rules/ の `.ideal` と questions.md。docs/specification.md・docs/using-models.md・examples/model-patterns/README.md は「既定」「--checker」を grep で確認しただけ。

全体としては、「読み方の規則」節ができたので、前は推測に頼っていた結合の強さ、`update` の区切り、宣言違反の扱い、`steps` の効き方、weak と strong の違いを資料から根拠付きで答えられた。今回の 20 問で完全な推測になったのは、`--checker` を省いたときの検査器だけ（Q2・Q4 に影響）。残る問題は主に、検査器によって診断の有無が変わる点と、問題文や資料で既定が書かれていない点。

## わかりにくい点

### A-1 `--checker` を省いたときの既定の検査器が書かれていない（high）

- 場所: CHEATSHEET「目的からコマンドを選ぶ」の `idealis-check model.ideal --question 名前`、quiz/questions.md（検査器の指定なし）
- 読み方: `witness` は既定で参照評価器と明記されているが、通常の `--question` の既定は見つからなかった。Q4 の (b) と (c) は「explicit/SAT には `declaration_violation` が付かない」規則のせいで、既定の検査器しだいで答えが変わる。Q4 は参照評価器と**推測**して (c) と答えた。
- 推測: 既定は参照評価器（資料にない）。

### A-2 宣言違反の診断が検査器によって付いたり付かなかったりし、`--expect holds` が黙って通る（high）

- 場所: CHEATSHEET「宣言に反する更新」
- 読み方: 規則自体ははっきり書いてあり、R8 は (b) と答えられた。ただ、同じモデルで explicit と SAT は**何の印もなく** `holds` を返す。Alloy では多重度違反は fact 扱いで解から外れるので「そういうもの」と思えるが、TLA+ の利用者は TypeOK 違反をエラーとして期待する。CI で `--checker explicit --expect holds` を使うと、壊れた遷移を調べていない合格が残る。
- 推測: なし（資料どおりの読み）。危険なのは仕様のほうで、資料の書き方の問題ではない。

### A-3 「調べなかった1歩」は判定の語にも `coverage` にも出ない（medium）

- 場所: CHEATSHEET「判定の語」「宣言に反する更新」
- 読み方: `scope_exit` では `holds` が `unknown` に格下げされるのに、多重度違反では `holds` のまま。どちらも「その後は探索しない」のに扱いが違う理由が書かれていない。`coverage: complete` の `holds` は「到達できる状態をすべて」と読めるが、実際は違反した遷移とその先を除いている。
- 推測: complete と表示されると推測（資料に明記はない）。

### A-4 状態を変えない1歩が `transition` でどう扱われるかが公平性の節にしか書かれていない（medium）

- 場所: CHEATSHEET「公平性」の「状態を変えない1歩は……起きたとも有効だったとも数えない」
- 読み方: R6 では、`tag = I1 -> Red` のときの `mark` が tag を変えない1歩になる。この1歩を `transition ... on mark` で評価するのか（評価すれば `unchanged(tag)` は真）が書かれていない。どちらでも R6 は holds だが、`transition` の本体が偽になる no-op の場合は判定が変わる。評価すると推測した。
- 推測: `transition` は no-op の1歩も評価する。

### A-5 空白で区切った条件の境目が、目で見て分かりにくい（medium）

- 場所: CHEATSHEET「条件と代入の区切り」、outbox.ideal の `guard { not offline request in pending request not in sent }`
- 読み方: 規則（次の字句が演算子でないところで終わる、`not` は直後の条件1つにかかる）を読めば `not offline` / `request in pending` / `request not in sent` と分けられた。ただ、TLA+ の `/\` や Alloy の改行区切りに慣れた目には、1行に条件が3つ並ぶのが見えにくい。`not offline request in pending` を `not (offline request in pending)` と読みかけた。
- 推測: なし。

### A-6 型名を集合として使うことの説明が見つからない（low）

- 場所: semaphore.ideal の `Permit - Client.held`、`keys = Key`、`receipts = Request`
- 読み方: Alloy と同じく、型名が全個体の集合を表すと読んだ。CHEATSHEET の式の表には `none` はあるが、「型名は全個体の集合」という行がない。
- 推測: 型名 = 全個体の集合（Alloy からの類推）。

### A-7 `at(seq, i)` が空のときの `=` の真偽（low）

- 場所: semaphore.ideal の `Heavy = at(waiting, 0)`
- 読み方: 「範囲外なら `at` は空」とあるので、空の待ち行列では `Heavy = {}` が偽になると読んだ。集合の等値として読めば正しいが、TLA+ 的には未定義値との比較に見えるので一言あると安心できる。
- 推測: 偽になる。

### A-8 `with` に `restart` だけを書いたとき、`crash` が無限に起きる実行を許すかどうか（low）

- 場所: CHEATSHEET「公平性」の「`with` に挙げていない操作には仮定がない」
- 読み方: 「仮定がない」とは「起きなくてもよい」だけでなく「何度起きてもよい」も含む、と読んで Q6 を violated、Q8 を holds とした。「ほかの操作だけが繰り返し起きる実行も反例になり得る」とあるので読めるが、TLA+ の `[][Next]_vars /\ WF/SF` の形で示されていると即答できる。
- 推測: なし（資料の文から読める）。

### A-9 quiz の `scope steps` の値が参照評価器の問題では意味がない（low）

- 場所: retry.ideal `scope steps = 6`、outbox.ideal `scope steps = 9`、semaphore.ideal `steps = 12`
- 読み方: 規則（SAT だけが読む）に従って無視した。ただ、モデルの中に書いてあると、読み手は「この長さで切られる」と最初に読みがち。
- 推測: なし。

### A-10 `++` の右辺に同じキーが複数あるとき（low）

- 場所: CHEATSHEET「一つの操作内で更新値を選ぶ」の `loaded ++ tab -> version` の段落と、semaphore の `held ++ client -> permits`
- 読み方: 「右辺に同じキーの値が複数あればすべて残る」とあるので、`permits` が2要素の集合なら両方入ると読めた。ただし説明は「読み方の規則」節ではなく、後ろの例の段落にある。
- 推測: なし。

## 提案

### P-1 既定の検査器を明記する（A-1）

- 対象: CHEATSHEET「目的からコマンドを選ぶ」と「判定の語」、quiz/questions.md
- 種類: 資料
- 変更前: `idealis-check model.ideal --question 名前`
- 変更後: `idealis-check model.ideal --question 名前`（`--checker` を省くと参照評価器）。quiz の表に「検査器: 既定（参照評価器）」の列を足す
- 互換性: 影響なし

### P-2 宣言違反をどの検査器でも同じように知らせる（A-2）

- 対象: explicit / SAT の出力
- 種類: 診断
- 変更前: explicit・SAT の `holds` に診断なし
- 変更後: どの検査器でも `declaration_violation`（少なくとも「この検査器は宣言違反を検出しない」の注記 `declaration_unchecked`）を付ける
- 互換性: JSON の `diagnostics` が増えるだけで、判定と終了コードは変わらない

### P-3 `--expect holds` と一緒に `Declarations` を自動で検査するオプション（A-2, A-3）

- 対象: CLI
- 種類: 構文の追加（CLI フラグ）
- 変更前: `--question X --expect holds` と `--question Declarations --expect holds` を別に実行
- 変更後: `--question X --expect holds --strict-declarations` で、宣言違反があれば終了コード 1。将来は既定を strict にする候補
- 互換性: オプトインなので既存の CI は変わらない。既定を変えるなら破壊的変更

### P-4 宣言違反で除いた遷移を `coverage` に出す（A-3）

- 対象: 判定 JSON の `coverage`
- 種類: 診断
- 変更前: `coverage: complete`
- 変更後: `coverage: complete` と `excludedTransitions: N`（または `complete_except_declarations`）
- 互換性: フィールドの追加だけなら互換。値を変える場合は読み手側の更新が必要

### P-5 `transition` で状態を変えない1歩を評価するかを規則に書く（A-4）

- 対象: CHEATSHEET「宣言に反する更新」か「性質の選び方」
- 種類: 資料
- 変更後の例: 「`transition` は状態を変えない1歩も評価する（公平性の数え方とは別）」（実際の挙動に合わせて書く）
- 互換性: 影響なし

### P-6 1行に複数の条件を書くときはカンマを要求する lint（A-5）

- 対象: パーサーの警告
- 種類: 診断
- 変更前: `guard { not offline request in pending }` は黙って受理
- 変更後: 同じ行で空白だけで区切った条件に警告「カンマか改行で区切る」。`--fix` でカンマを入れる
- 互換性: 警告だけなら互換

### P-7 式の表に「型名 = 全個体の集合」を足す（A-6）

- 対象: CHEATSHEET「宣言と式」の「集合と関係の演算」の行
- 種類: 資料
- 変更後: `Lock` は `Lock` の全個体の集合（`keys = Key` は全キー）
- 互換性: 影響なし

### P-8 公平性の表に TLA+ の対応を一列足す（A-8）

- 対象: CHEATSHEET「公平性」
- 種類: 資料
- 変更後の例: `weak a(*)` = `\A args: WF_vars(a(args))`、`strong a` = `SF_vars(\E args: a(args))`、「なし」 = `Spec == Init /\ [][Next]_vars`
- 互換性: 影響なし（変換の実際の対応と食い違わないことを確認したうえで書く）

### P-9 quiz のモデルから意味のない `scope steps` を外すか、注記する（A-9）

- 対象: evals/experiments/ideal-clarity/quiz/*.ideal
- 種類: 資料
- 変更前: `scope steps = 6`
- 変更後: 削除するか、`// SAT のみが読む` のコメントを付ける
- 互換性: quiz の期待値を変えないことを確認する必要がある

### P-10 `++` の右辺に同じキーが複数あるときの規則を「読み方の規則」へ移す（A-10）

- 対象: CHEATSHEET「演算子の結合の強さ」直後の段落
- 種類: 資料
- 変更後: 「`r ++ k -> S` で `S` が複数要素なら、`k` の行を全部 `k -> S` に置き換える」
- 互換性: 影響なし
