# 代理読み手 C のレビュー（DDD でドメインモデルを書く設計者）

読んだ資料: `docs/ideal-tutorial.md`、`crates/idealis-model/CHEATSHEET.md`、`docs/specification.md`、`docs/using-models.md`、`examples/model-patterns/README.md` と `retry/`・`outbox/`・`semaphore/` の例、クイズのモデル。

全体の印象: 業務の状態と操作を書く部分（`var`・`behavior`・`guard`・`update`・`invariant`）は、チュートリアルの図書館の例だけで読めた。読み違えそうだと感じたのは「書いた更新が型や多重度に合わないときに何が起きるか」「検査の範囲（steps / scope）と判定の関係」「公平性を外したとき何が許されるか」の3つで、どれも答えの真偽を直接変える。

## わかりにくい点

### C-1 多重度に反する更新の扱いが書かれていない（high）

- 場所: CHEATSHEET「宣言と式」の多重度の行、「一つの操作内で更新値を選ぶ」の `loaded ++ tab -> version` の段落（「多重度は代入先で検査する」）
- 読み違え: `effects: Request -> lone Effect` に `effects + request -> Duplicate` を足して `First -> {Posted, Duplicate}` になったとき、(1) 遷移が起きて性質が破れるのか、(2) ガード不成立と同じく遷移が起きないのか、(3) 遷移は除外されて別の診断が出るのか、(4) 型検査で拒否されるのか、資料からは決められない。Q4 は、列の最大長超過が組み込み診断 `Scope` になる記述と、coverage の「無効な更新」という語から (3) と推測した。**資料に書かれていない。**
- 業務モデルを書く側からすると、「lone と宣言したから二重計上はない」と思い込んで invariant を書かない危険がある。もし (2) なら、二重計上のバグが黙って隠れることになる。

### C-2 `steps` の単位と、`steps` で打ち切った判定の意味が揺れる（high）

- 場所: チュートリアル「検査して、反例を読む」（`--sat-steps 2` は「2状態」）、CHEATSHEET「値を扱う」末尾（「省略時は既定の4状態」「従来の `scope steps = N` も SAT の設定として読める」）、クイズのモデルの `scope steps = 9` / `steps = 12`
- 読み違え:
  - `steps` が操作の回数なのか、初期状態を含む状態の数なのかが文脈で変わって見える（「トレース長」「2状態」「steps = 4」）。Q11 では4手の反例が `steps = 12` に収まるかを数えたが、12 が状態数なら11手と数え直す必要がある。
  - `scope steps` が SAT 専用なら、reference / explicit / rprob では無視されるのか、深さの上限として効くのか。**資料に書かれていない。** Q7 の `unreachable` が「完全な探索で到達しない」のか「9手以内では見つからない」（bounded）のかで、意味が変わる。
  - `leads_to` を rprob / TLA+ で検査するときに `steps` が効くのか（有限の steps で lasso を探すのか）も不明。

### C-3 条件と代入の区切りが空白・改行・カンマ・`and` の4通りある（high）

- 場所: CHEATSHEET「宣言と式」の Locking 例（`guard { a in l.authorized no l.holder }`）、Service 例（`update { waiting = waiting - c served = served + c }`）、`fact`/`init` の段落（「条件の境目はカンマでも表せる。次の条件が括弧で始まるとき、前の名前に続く呼び出しと区別できる」）、クイズの outbox（`guard { not offline request in pending request not in sent }`）
- 読み違え: `a in l.authorized no l.holder` は、慣れないと `l.authorized no l.holder` という一つの式に見える。`waiting = waiting - c served = served + c` は `c served` の位置で区切ると知らなければ読めない。同じファイルの中でも semaphore はカンマ、outbox は空白と揺れる。「括弧で始まるとき区別できる」は逆に、括弧で始まる条件を空白区切りで書くと前の名前の呼び出しとして読まれる、という落とし穴の説明に読めるが、どちらの意味か確信が持てない。
- 空白区切りが意味上は `and` と同じ（すべて成立）であることは `fact` の段落にあるが、`guard` と `update` についての記述は例だけ。

### C-4 公平性の意味と、公平性がないときに許される実行が説明不足（medium）

- 場所: CHEATSHEET「進行性と公平性」、チュートリアル「『貸出中なら、いずれ返却される』を書く」
- 読み違え:
  - `weak` は「実行可能な状態が続く操作に」、`strong` は「実行可能になる機会が繰り返しある操作に」と1文ずつしかない。「続く」が「ある時点以降ずっと」であることは TLA+ の知識で補った。
  - `weak send` と `weak send(*)` の違い（操作全体か、引数の組ごとか）は `strong acquire(*)` の1文だけ。`send` を `First` で実行しても `Second` の公平性は満たされない、という帰結は書かれていない。
  - 公平性を外したとき、検査器は「何もしないまま止まる（stuttering）」実行を許すのか、「他の操作だけを続ける」実行だけを考えるのか。**資料に書かれていない。** Q10 は前者を仮定した。
  - モデル直下の `fairness` と `with { ... }` の関係は「置き換える」とあるが、`with` に書かなかった操作の既定の公平性も消えるのかを確認したかった（「置き換える」なら消えると読んだ）。

### C-5 `+` / `-` と `->` の結合の強さが書かれていない（medium）

- 場所: チュートリアル（`borrower + (c -> m)` と括弧あり）、CHEATSHEET Locking 例（`holder + l -> a` と括弧なし）、クイズの retry（`effects + request -> Posted`）
- 読み違え: 括弧の有無が混在し、`->` が `+` より強く結合することを例から推測するしかない。`effects + request -> Posted` を `(effects + request) -> Posted` と読むと型エラーなのか別の意味なのか不安になる。`++`、`&`、`.`、`in`、`implies`、`iff` を含む優先順位表がない（`iff` が `implies` より弱いことだけは書かれている）。

### C-6 式としての `if` の範囲と `else if` の連鎖が明記されていない（medium）

- 場所: CHEATSHEET「値を選ぶ `if`」と「一つの操作内で更新値を選ぶ」、クイズの retry-duplicate・semaphore（`if { ... } then free else if { Left in free } then Left else Right`）
- 読み違え: `effects = if { c } then effects + request -> Duplicate else effects + request -> Posted` で `else` の後がどこまで続くか（行末か、次の代入までか）は、代入が空白区切りであること（C-3）と組み合わさって曖昧になる。次の行の `receipts = ...` が else の腕に吸い込まれないと言い切れる記述がない。`else if` の連鎖は例にだけ出てくる。CHEATSHEET の一つの例は `label = (if { ... } then B else A)` と括弧で囲んでいて、括弧が必要なのかどうかも迷う。

### C-7 判定の語彙と、どの判定がどの完全性を表すかの対応表がない（medium）

- 場所: チュートリアル「検査して、反例を読む」、CHEATSHEET「目的からコマンドを選ぶ」直後の段落（「`unknown` は未確定で、`bounded` は指定スコープ内の結果」）
- 読み違え: `holds` / `violated` / `reachable` / `unreachable` / `unknown` が `verdict` に、`bounded` / `complete` が `coverage` に出るらしいが、`verdict = holds` かつ `coverage = bounded` を「合格」と読んでよいのかがわからない。チュートリアルの「`unreachable` はその上限内での未発見」は SAT の文脈だけ。クイズで「holds」と答えたものの多くは、実際には有限の Request 2件・steps の範囲内の主張で、資料はその読み方を一箇所にまとめていない。

### C-8 `++` に集合の右辺を渡したときの意味が読み取りにくい（medium）

- 場所: CHEATSHEET「一つの操作内で更新値を選ぶ」（`loaded ++ tab -> version`）、クイズの semaphore（`held ++ client -> permits`、`permits` は空集合・1件・2件のどれにもなる）
- 読み違え: 「そのタブの行を置き換える」「右辺に現れないタブの行は維持する」とあるので、`client -> permits` の `permits` が空集合なら client の行は消えるのか、残るのか（右辺に client が「現れない」扱いになるのか）が決められない。Q11 では空集合の場合は起きず影響しなかったが、`if` の腕が空集合を返す書き方は業務モデルでもよくある。**資料に書かれていない。**

### C-9 型名を「その型の全個体の集合」として式に使える点と、逆向きの join が説明されていない（low）

- 場所: クイズの semaphore（`Permit - Client.held`、`lone held.p`）、チュートリアル（`keys(borrower)`）
- 読み違え: `Client.held` は「全クライアントが持つ許可の集合」、`held.p` は「許可 p を持つクライアントの集合」と Alloy の知識で読んだ。CHEATSHEET の join の説明は `l.holder` の向きだけで、型名を集合として使えることも、右から join できることも書かれていない。

### C-10 `#` に「要素数」と「名前参照」の二つの意味がある（low）

- 場所: CHEATSHEET「宣言と式」（`#A` 要素数）、`docs/specification.md`「名前で取り込む」（`var #inFlight`、「式で `#inFlight` と書くと集合の要素数になります」）
- 読み違え: 仕様側で `#inFlight` を名前として宣言し、式中では同じ `#inFlight` が要素数になる。モデルを読む人は、`#inFlight > 0` が名前参照か個数かを、宣言の書き方を見ないと判断できない。

## 提案

### P-1 多重度違反の扱いを明記し、診断の名前を固定する（対象: C-1、種類: 資料 / 診断）

- 変更前（CHEATSHEET）: 「右辺に同じキーの値が複数あればすべて残り、多重度は代入先で検査する。」
- 変更後（CHEATSHEET の多重度の行の直後に追加。実際の挙動に合わせて書く）:

  ```text
  更新後の値が var の多重度（lone / one / some）に反するとき、その遷移は〔起きない／起きて性質の評価に入る〕。
  検査器は組み込み診断 `Multiplicity`（`Scope` と同じく `witness model.model Multiplicity` で経路を取り出せる）を報告し、
  その診断が出ている間は性質の判定を合格として扱わない。
  ```

  あわせて、チュートリアルの `borrow` で `guard { no c.borrower }` を外したときに何が出るかを1段落の演習として載せる。
- 互換性: 資料だけなら影響なし。診断名を新設する場合、既存モデルで暗黙に除外されていた遷移が新たに報告され、CI の `--expect holds` が落ちる可能性がある（それ自体は望ましい）。

### P-2 `steps` の単位と、検査器ごとの効き方を一つの表にする（対象: C-2・C-7、種類: 資料）

- 変更前: チュートリアルの「2状態は初期状態と貸出後の状態です」、CHEATSHEET の「省略時は既定の4状態」「`scope steps = N` も SAT の設定として読める」に分散。
- 変更後（CHEATSHEET「性質の選び方」の直後に追加）:

  ```text
  | 検査器        | `scope steps = N` | 上限で打ち切ったときの判定                  |
  | reference     | 〔効く／無視〕     | verdict = unreachable, coverage = bounded |
  | sat           | 状態数 N（N-1 手） | 同上                                       |
  | rprob / TLA+  | 〔…〕             | 〔…〕                                      |
  ```

  `steps` を「状態の数」と統一するなら、`scope steps = 4  // 初期状態を含む4状態 = 最大3手` のようにコメント付きの例を一つ置く。
- 互換性: 資料のみ。将来 `scope depth = N`（手数）を別名で足すなら、`steps` は従来の意味のまま残せる。

### P-3 同じブロック内の区切りを改行かカンマに寄せ、1行の空白区切りに警告を出す（対象: C-3・C-6、種類: 診断 / 資料）

- 変更前:

  ```ideal
  guard { not offline request in pending request not in sent }
  update { waiting = waiting - c served = served + c }
  ```

- 変更後（推奨形。資料の例をすべてこちらに揃える）:

  ```ideal
  guard { not offline, request in pending, request not in sent }
  update {
    waiting = waiting - c
    served = served + c
  }
  ```

  `text-lint` か `idealis-check` に「1行に複数の条件・代入が空白だけで並んでいる」警告を足す。CHEATSHEET に「`guard` / `fact` / `init` の条件はすべて成立を要求し、改行・カンマ・空白のどれでも区切れる。`update` の代入は同時に反映され、改行か空白で区切る」と明記する。
- 互換性: 警告だけなら既存モデルはそのまま通る。構文として空白区切りを禁止すると examples と spec/models の多くを書き換える必要があるので、警告にとどめる。

### P-4 公平性の定義と、公平性なしで許される実行を明記する（対象: C-4、種類: 資料）

- 変更前: 「`fairness weak serve` は実行可能な状態が続く操作に、`fairness strong serve` は実行可能になる機会が繰り返しある操作に公平性を課す。」
- 変更後:

  ```text
  - weak A: ある時点から A がずっと実行可能なら、A はいずれ実行される。
  - strong A: A が無限回実行可能になるなら、A はいずれ実行される（途中で無効になってもよい）。
  - A と A(*) の違い: A は「どれかの引数の組」で実行されれば満たされ、A(*) は引数の組ごとに課す。
  - 公平性のない操作は、実行可能なまま永遠に実行されなくてよい。系全体が何もせず止まる実行も含む。
  - with { ... } はモデル直下の fairness をすべて置き換える。書かなかった操作の公平性は外れる。
  ```

  さらに outbox の `weak send(*)` と `strong send(*)` の差（crash/restart の繰り返しで weak だけが破れる）を対照例として載せる。
- 互換性: 資料のみ。

### P-5 演算子の優先順位表を CHEATSHEET に追加する（対象: C-5・C-6、種類: 資料）

- 変更前: `iff` と `implies` の関係だけ記述。
- 変更後:

  ```text
  強い  .  join / [] 添字
        ->
        &
        + - ++
        # (前置)
        in, not in, =, !=, <, <=, >, >=
        not / no / some / one / lone (前置)
        and
        or
        implies
  弱い  iff
  if { } then e1 else e2 は e2 をできるだけ長く取る（次の行の代入は含まない）。
  ```

  （中身は実装に合わせて書く。）資料の例の括弧の付け方も `holder + (l -> a)` か `holder + l -> a` のどちらかに統一する。
- 互換性: 資料のみ。

### P-6 `++` の右辺が空集合の場合と、集合の右辺の扱いを例で示す（対象: C-8、種類: 資料）

- 変更前: 「`loaded = loaded ++ tab -> version` は、そのタブの行を読み込んだ版で置き換える。」
- 変更後: 「`held ++ client -> permits` は、client の既存行をすべて取り除き `client -> p`（p ∈ permits）を加える。permits が空なら client の行は〔消える／残る〕。」と、1行ずつ before / after の具体値の表を置く。
- 互換性: 資料のみ。

### P-7 判定の読み方を一箇所にまとめる（対象: C-7、種類: 資料）

- 変更前: `verdict` と `coverage` の説明が CHEATSHEET の段落とチュートリアルに分散。
- 変更後（チュートリアル「検査して、反例を読む」の最後に表を追加）:

  ```text
  | verdict    | coverage | 読み方                                         |
  | holds      | complete | scope 内の全状態で成立                          |
  | holds      | bounded  | 打ち切った範囲で反例なし。合格扱いにしない       |
  | unreachable| bounded  | 打ち切った範囲で未発見                          |
  | unknown    | -        | 予算切れなどで未確定                            |
  ```

- 互換性: 資料のみ。

### P-8 型名の集合としての使い方と逆向きの join を CHEATSHEET に足す（対象: C-9、種類: 資料）

- 変更後（「集合と関係の演算」の行に追記）: 「型名 `Client` はその型の全個体の集合。`Client.held` は全員が持つ許可、`held.p` は p を持つクライアント（右から join）。」
- 互換性: 資料のみ。

### P-9 式中の要素数を `#` 以外でも書けるようにし、資料では `size(...)` を案内する（対象: C-10、種類: 構文の追加）

- 変更前: `#inFlight > 0`（名前参照と見分けにくい）
- 変更後: `size(inFlight) > 0`（`#` は従来どおり使える）
- 互換性: 追加なので既存モデルは壊れない。`text-lint` で、`#name` が宣言名と一致する場所に注意を出す程度にとどめる。
